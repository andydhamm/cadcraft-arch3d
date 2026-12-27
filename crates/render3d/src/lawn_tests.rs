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
    let grass = Lawns::default().of(&all, &vec![true; all.len()], |_| [0.1, 0.2, 0.05]).grass;
    grass.into_iter().map(|g| g.is_some()).collect()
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
    draw_lit(off, scene, key, style, (eye, to), [-0.4, -0.6, 0.69])
}

/// The picture from an eye to a point, in the light from `dir`.
fn draw_lit(off: &mut Offscreen, scene: &Scene3d, key: u64, style: Style, (eye, to): (Vec3, Vec3), dir: [f32; 3]) -> Vec<u8> {
    let light = Light { dir, ..Light::DEFAULT };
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

// ---- Lawns of every kind ----

/// Rows of touching tiles of which each `size(k)` times as large as `grass` along x, y and z.
fn field(grass: Grass, nx: u32, ny: u32, size: impl Fn(u32) -> [f64; 3]) -> Vec<Mesh> {
    let one = |k: u32| stretched(grass, "turf", size(k), [f64::from(k % nx) * grass.side, f64::from(k / nx) * grass.side, 0.0]);
    (0..nx * ny).map(one).collect()
}

/// A tile of `grass`, `size` times as large along x, y and z, whose corner stands at `at`.
fn stretched(grass: Grass, symbol: &str, size: [f64; 3], at: [f64; 3]) -> Mesh {
    let mut m = tile(grass, symbol, [0.0; 3]);
    for p in &mut m.positions {
        *p = [0, 1, 2].map(|k| (f64::from(p[k]) * size[k] + at[k]) as f32);
    }
    let place = Place([[size[0], 0.0, 0.0, at[0]], [0.0, size[1], 0.0, at[1]], [0.0, 0.0, size[2], at[2]]]);
    m.copy_of = Some(CopyOf::new(Arc::new(Placed::new(symbol, place).in_category(grass.category)), 0));
    m
}

/// Grass a little higher than a lawn may be is lawn where it stands among lower grass, all of it or none.
#[test]
fn tiles_of_uneven_height_are_one_lawn() {
    let uneven = |k: u32| [1.0, 1.0, (0.085 + 0.03 * chance(k, 9)) / TURF.tall];
    assert!(all_lawn(&field(TURF, 7, 7, uneven)), "heights from 8.5 to 11.5 cm");
    assert!(no_lawn(&field(TURF, 7, 7, |_| [1.0, 1.0, 0.115 / TURF.tall])), "none of it is as low as a lawn");
    let meadow = |k: u32| [1.0, 1.0, if k % 7 < 4 { 1.0 } else { 3.0 }];
    let told = told(&field(TURF, 7, 7, meadow));
    assert!(told.iter().enumerate().all(|(k, l)| *l == (k % 7 < 4)), "a meadow beside a lawn stays one: {told:?}");
}

/// What a copy is does not depend on which copies came before it.
#[test]
fn the_order_of_the_copies_does_not_matter() {
    let big = || stretched(TURF, "turf", [21.0, 21.0, 1.0], [0.0, 0.0, 0.0]);
    let small = || tile(TURF, "turf", [30.0, 30.0, 0.0]);
    let (first, last) = (told(&[big(), small()]), told(&[small(), big()]));
    assert_eq!(first, [last[1], last[0]]);
    let dense = Grass { blades: 20_000, ..TURF };
    let (big, small) = (|| stretched(dense, "sod", [5.0, 5.0, 1.0], [0.0; 3]), || tile(dense, "sod", [30.0, 30.0, 0.0]));
    assert_eq!((told(&[big(), small()]), told(&[small(), big()])), (vec![true, false], vec![false, true]));
}

/// An item of the library that has changed since is looked at again.
#[test]
fn a_changed_symbol_is_judged_anew() {
    let mut lawns = Lawns::default();
    let mut lawn_again = |grass: Grass| {
        let scene = field(grass, 5, 5, |_| [1.0; 3]);
        let all: Vec<&Mesh> = scene.iter().collect();
        !lawns.of(&all, &[true; 25], |_| [0.1, 0.2, 0.05]).colours.is_empty()
    };
    assert_eq!([lawn_again(TURF), lawn_again(Grass { tall: 0.14, ..TURF }), lawn_again(TURF)], [true, false, true]);
}

/// The camera six metres over the lawn: 48 pixels to the metre, (0, -2.6) in the middle of the picture.
fn from_above(off: &mut Offscreen, scene: &Scene3d, key: u64, style: Style) -> Vec<u8> {
    draw_from(off, scene, key, style, Vec3::new(0.0, -2.6, 6.0), Vec3::new(0.0, -2.59, 0.0))
}

/// The pixel of [`from_above`] that shows the ground at (x, y).
fn above(x: f64, y: f64) -> (u32, u32) {
    let scale = 120.0 / (6.0 * 22.5f64.to_radians().tan());
    ((160.0 + x * scale) as u32, (120.0 - (y + 2.6) * scale) as u32)
}

fn rgb(px: &[u8], (x, y): (u32, u32)) -> [f64; 3] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [0, 1, 2].map(|k| f64::from(px[i + k]))
}

fn tone(c: [f64; 3]) -> f64 {
    c.iter().sum::<f64>() / 3.0
}

/// Seen from straight above thin turf is mostly earth, and still one calm area without islands.
#[test]
fn thin_turf_seen_from_above_is_one_area() {
    let Some(mut off) = renderer() else { return };
    let thin = Grass { blades: 900, ..TURF };
    assert!(all_lawn(&lawn(thin)));
    let wide = stretched(Grass { blades: 30_000, ..TURF }, "turf", [16.0, 8.0, 1.0], [-4.8, -4.8, 0.0]);
    assert!(all_lawn(std::slice::from_ref(&wide)));
    for (what, grass) in [("thin tiles", lawn(thin)), ("one wide tile", vec![wide])] {
        let scene = garden(grass);
        let plain = garden(vec![slab("plant-crown", 9, [-4.8, -4.8, 0.0], [4.8, 0.0, 0.05])]);
        for (style, more) in DRAWINGS.into_iter().zip([2.5, 0.2, 0.7, 0.5]) {
            let g = grain(&from_above(&mut off, &scene, 1 + u64::from(what.len() > 12), style), 50..190);
            let flat = grain(&from_above(&mut off, &plain, 3, style), 50..190);
            eprintln!("{what}, {style:?}: {g:.2}, a plain slab {flat:.2}");
            assert!(g < flat + more, "{what}, {style:?}: a grain of {g:.2}, a plain slab has {flat:.2}");
        }
    }
}

/// The light on a lawn is that of all one sees there: from above the earth between the blades is part of it.
#[test]
fn a_lawn_from_above_is_as_light_as_it_was() {
    let Some(mut off) = renderer() else { return };
    let thin = Grass { blades: 900, ..TURF };
    let mean = |px: &[u8]| {
        let t = tones(px, 50..190);
        t.iter().sum::<f64>() / t.len() as f64
    };
    let lawn_tone = mean(&from_above(&mut off, &garden(lawn(thin)), 1, Style::Duotone));
    let blade_by_blade = mean(&from_above(&mut off, &garden(lawn(Grass { category: "Rugs", ..thin })), 2, Style::Duotone));
    assert!((lawn_tone - blade_by_blade).abs() < 25.0, "{lawn_tone:.0}, blade by blade {blade_by_blade:.0}");
}

/// The shadow of a thin post lies on the lawn over its whole length.
#[test]
fn a_thin_post_throws_its_shadow_on_the_lawn() {
    let Some(mut off) = renderer() else { return };
    let mut more = lawn(TURF);
    more.push(slab("wall", 5, [-0.03, -3.43, 0.0], [0.03, -3.37, 2.0]));
    let scene = garden(more);
    for (style, least) in [(Style::Vector, 12.0), (Style::Watercolor, 8.0), (Style::Duotone, 25.0)] {
        let px = from_above(&mut off, &scene, 1, style);
        let lit = tone(rgb(&px, above(-1.5, -2.0)));
        // The light comes from (-0.4, -0.6, 0.69): the shadow is 2.1 m long.
        for k in 2..8 {
            let along = f64::from(k) * 0.2;
            let (x, y) = above(along * 0.4 / 0.69, -3.4 + along * 0.6 / 0.69);
            let darkest = (0..81).map(|i| tone(rgb(&px, (x + i % 9 - 4, y + i / 9 - 4)))).fold(255.0, f64::min);
            assert!(darkest < lit - least, "{style:?}, {along:.1} m up the post: {darkest:.0} on {lit:.0}");
        }
    }
}

/// `meshes` in another material.
fn of_material(mut meshes: Vec<Mesh>, material: &str) -> Vec<Mesh> {
    meshes.iter_mut().for_each(|m| material.clone_into(&mut m.material));
    meshes
}

fn coloured(base: [f32; 3]) -> cadcraft_arch3d::MaterialDef {
    cadcraft_arch3d::MaterialDef { base_color: [base[0], base[1], base[2], 1.0], ..Default::default() }
}

/// Grass of two colours is two lawns, side by side or apart, and shades of one green are one.
#[test]
fn every_lawn_keeps_its_own_colour() {
    let Some(mut off) = renderer() else { return };
    let mut more = of_material(tiles(TURF, "green", [-4.8, -4.8], 8, 8), "green");
    more.extend(of_material(tiles(TURF, "thyme", [0.0, -4.8], 8, 8), "thyme"));
    let mut scene = garden(more);
    scene.materials.insert("green".into(), coloured([0.12, 0.2, 0.05]));
    scene.materials.insert("thyme".into(), coloured([0.45, 0.12, 0.5]));
    for style in [Style::Vector, Style::Watercolor] {
        let px = from_above(&mut off, &scene, 1, style);
        let (left, right) = (rgb(&px, above(-1.5, -2.6)), rgb(&px, above(1.5, -2.6)));
        assert!(left[1] > left[0] + 5.0 && left[1] > left[2] + 15.0, "{style:?}: green is {left:?}");
        assert!(right[2] > right[1] + 15.0 && right[0] > right[1] + 10.0, "{style:?}: purple is {right:?}");
    }
    scene.materials.insert("thyme".into(), coloured([0.14, 0.22, 0.055]));
    let px = from_above(&mut off, &scene, 2, Style::Vector);
    assert_eq!(rgb(&px, above(-1.5, -2.6)), rgb(&px, above(1.5, -2.6)));
}

/// In a line drawing the rim is all that tells a bed from the lawn, however near their colours are.
#[test]
fn a_bed_of_nearly_the_same_colour_has_its_line() {
    let Some(mut off) = renderer() else { return };
    let mut scene = garden(of_material(tiles(TURF, "turf", [-4.8, -4.8], 16, 4), "green"));
    scene.meshes[0].material = "bed".into();
    scene.materials.insert("green".into(), coloured([0.12, 0.2, 0.05]));
    scene.materials.insert("bed".into(), coloured([0.13, 0.15, 0.11]));
    let px = from_above(&mut off, &scene, 1, Style::LineDrawing);
    let marked = (40..280u32).filter(|x| {
        let (_, y) = above(0.0, -2.4);
        (y.saturating_sub(5)..y + 5).any(|y| tone(rgb(&px, (*x, y))) < 170.0)
    });
    let n = marked.count();
    assert!(n > 215, "{n} of 240 columns show the edge of the bed");
}

/// A path some centimetres from the grass has an unbroken edge in a line drawing, though the earth between is
/// as green as the lawn.
#[test]
fn a_path_beside_the_grass_keeps_its_edge() {
    let Some(mut off) = renderer() else { return };
    for gap in [0.0, 0.03, 0.06, 0.1] {
        let mut scene = garden(of_material(tiles(TURF, "turf", [-4.8, -4.8], 16, 4), "green"));
        scene.meshes.push(slab("path", 8, [-9.0, -2.4 + gap, 0.0], [9.0, -1.2, 0.03]));
        scene.meshes[0].material = "green".into();
        scene.materials.insert("green".into(), coloured([0.12, 0.2, 0.05]));
        scene.materials.insert("path".into(), coloured([0.3, 0.2, 0.12]));
        let px = from_above(&mut off, &scene, 1 + (gap * 100.0) as u64, Style::LineDrawing);
        let (_, y) = above(0.0, -2.4 + gap);
        let n = (40..280u32).filter(|x| (y - 6..y + 7).any(|y| tone(rgb(&px, (*x, y))) < 190.0)).count();
        eprintln!("a gap of {gap}: {n} of 240 columns show the edge");
        assert!(n > 215, "a gap of {gap}: {n} of 240 columns show the edge of the path");
    }
}

/// What a pane tints is tinted: a lawn seen through glass is no brighter than the ground beside it.
#[test]
fn a_lawn_behind_glass_has_the_tint_of_the_pane() {
    let Some(mut off) = renderer() else { return };
    let pane = || slab("window-glass", 7, [-6.0, -6.0, 3.0], [6.0, 1.0, 3.02]);
    let mut behind = lawn(TURF);
    behind.push(pane());
    let plain = vec![slab("plant-crown", 9, [-4.8, -4.8, 0.0], [4.8, 0.0, 0.05]), pane()];
    let (lawn, plain) = (from_above(&mut off, &garden(behind), 1, Style::Vector), from_above(&mut off, &garden(plain), 2, Style::Vector));
    let (a, b) = (rgb(&lawn, above(1.0, -2.0)), rgb(&plain, above(1.0, -2.0)));
    assert!((0..3).all(|k| (a[k] - b[k]).abs() < 25.0), "a lawn {a:?}, a plain slab {b:?}");
}

/// Put `scene` into a room whose back wall stands at y = `back`.
fn in_a_room(scene: &mut Scene3d, back: f64) {
    let (a, b, room) = (-8.0, 8.0, ArchId(77));
    let ring = [Vec2::new(a, a), Vec2::new(b, a), Vec2::new(b, back), Vec2::new(a, back)];
    scene.meshes.push(slab("ceiling", room.0, [a, a, 8.0], [b, back, 8.1]));
    scene.spaces.extend(cadcraft_arch3d::spaces::Space::new(room, &[&ring], -0.5, [0.0, 0.0, 8.05]));
}

/// A lawn on the floor of a room is as calm as one outside.
#[test]
fn a_lawn_in_a_room_is_calm_too() {
    let Some(mut off) = renderer() else { return };
    let mut scene = garden(lawn(Grass { blades: 900, ..TURF }));
    in_a_room(&mut scene, 8.0);
    for (style, most) in DRAWINGS.into_iter().zip([6.0, 1.0, 3.5, 1.0]) {
        let g = grain(&draw(&mut off, &scene, 1, style), GRASS);
        eprintln!("{style:?}: {g:.2}");
        assert!(g < most, "{style:?}: a grain of {g:.2}");
    }
}

// ---- What stands on a lawn, lies in it or beside it ----

/// The pixel that shows `at` in a picture of [`draw_from`].
fn shows(eye: Vec3, to: Vec3, at: [f64; 3]) -> (u32, u32) {
    let unit = |v: [f64; 3]| {
        let l = v.iter().map(|c| c * c).sum::<f64>().sqrt();
        v.map(|c| c / l)
    };
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
    let ahead = unit([to.x - eye.x, to.y - eye.y, to.z - eye.z]);
    let right = unit([ahead[1], -ahead[0], 0.0]);
    let up = [right[1] * ahead[2], -right[0] * ahead[2], right[0] * ahead[1] - right[1] * ahead[0]];
    let d = [at[0] - eye.x, at[1] - eye.y, at[2] - eye.z];
    let scale = 120.0 / (22.5f64.to_radians().tan() * dot(d, ahead));
    ((160.0 + dot(d, right) * scale) as u32, (120.0 - dot(d, up) * scale) as u32)
}

fn unlike(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max)
}

/// A picket, a lamp stem or a stake is seen over its whole length, from as high and as far as one looks.
#[test]
fn thin_things_on_a_lawn_are_seen_down_to_the_grass() {
    let Some(mut off) = renderer() else { return };
    let mut more = lawn(TURF);
    let stakes = [-1.6, -0.8, 0.0, 0.8, 1.6];
    more.extend(stakes.map(|x| slab("wall", 5, [x - 0.025, -2.42, 0.0], [x + 0.025, -2.37, 0.6])));
    let scene = garden(more);
    for (n, (eye, to)) in
        [(Vec3::new(0.0, -8.4, 6.0), Vec3::new(0.0, -2.4, 0.3)), (Vec3::new(0.0, -5.4, 9.0), Vec3::new(0.0, -2.4, 0.3))].into_iter().enumerate()
    {
        for style in [Style::Vector, Style::Duotone] {
            let px = draw_from(&mut off, &scene, 1, style, eye, to);
            for x in stakes {
                for up in [0.15, 0.25, 0.35, 0.45, 0.55] {
                    let (a, b) = shows(eye, to, [x, -2.42, up]);
                    let grass = rgb(&px, (a - 12, b));
                    let far = (0..3).map(|k| unlike(rgb(&px, (a + k - 1, b)), grass)).fold(0.0, f64::max);
                    assert!(far > 12.0, "view {n}, {style:?}: the stake at {x} is {far:.0} from the grass {up} m up");
                }
            }
        }
    }
}

/// Grass on a terrace over a lawn is another piece of ground: its edge is drawn, from above and from the side.
#[test]
fn a_terrace_over_a_lawn_has_edges() {
    let Some(mut off) = renderer() else { return };
    for high in [0.6, 2.0] {
        let mut more = lawn(TURF);
        more.push(slab("wall", 6, [-1.2, -3.6, high - 0.1], [1.2, -1.2, high]));
        more.extend((0..16).map(|k| tile(TURF, "turf", [-1.2 + 0.6 * f64::from(k % 4), -3.6 + 0.6 * f64::from(k / 4), high])));
        let scene = garden(more);
        for (from, eye) in [("above", Vec3::new(0.0, -2.4, 9.0)), ("behind", Vec3::new(0.0, 3.0, 7.0))] {
            let to = Vec3::new(0.0, -2.39, high);
            let px = draw_from(&mut off, &scene, (high * 10.0) as u64, Style::LineDrawing, eye, to);
            // Every point of the four edges.
            let (mut seen, mut all) = (0, 0);
            for k in 0..60 {
                let t = -1.1 + 2.2 * f64::from(k) / 59.0;
                for at in [[t, -3.6], [t, -1.2], [-1.2, t - 2.4], [1.2, t - 2.4]] {
                    let (x, y) = shows(eye, to, [at[0], at[1], high]);
                    all += 1;
                    seen += u32::from((0..49).any(|i| tone(rgb(&px, (x + i % 7 - 3, y + i / 7 - 3))) < 200.0));
                }
            }
            eprintln!("{high} m up, from {from}: {seen} of {all}");
            assert!(seen * 100 > all * 85, "{high} m up, from {from}: {seen} of {all} points of the edges are drawn");
        }
    }
}

/// A pane over a part of a lawn tints that part as it tints the rest, and the lawn beside it not at all.
#[test]
fn a_pane_does_not_change_the_lawn_beside_it() {
    let Some(mut off) = renderer() else { return };
    let mut more = lawn(TURF);
    more.push(slab("window-glass", 7, [0.0, -6.0, 3.0], [6.0, 1.0, 3.02]));
    let (with, without) = (garden(more), garden(lawn(TURF)));
    for (style, tint) in [(Style::Vector, 25.0), (Style::Watercolor, 8.0), (Style::Duotone, -255.0)] {
        let (a, b) = (from_above(&mut off, &with, 1, style), from_above(&mut off, &without, 2, style));
        let clear = |px: &[u8]| rgb(px, above(-1.6, -2.0));
        // The spread of the tones of a duotone is that of the whole picture.
        let most = if style == Style::Duotone { 40.0 } else { 2.0 };
        assert!(unlike(clear(&a), clear(&b)) <= most, "{style:?}: {:?} beside the pane, {:?} without one", clear(&a), clear(&b));
        let tinted = rgb(&a, above(1.2, -2.0));
        assert!(tinted[2] >= clear(&a)[2] + tint, "{style:?}: {tinted:?} behind the pane, {:?} beside it", clear(&a));
    }
}

/// A thin path laid over the grass, whose blades stick out of it a little, is a path all over.
#[test]
fn a_path_with_blades_through_it_is_one_area() {
    let Some(mut off) = renderer() else { return };
    let mut more = lawn(TURF);
    more.push(slab("path", 6, [-4.8, -3.0, 0.0], [4.8, -1.8, 0.042]));
    let mut scene = garden(more);
    scene.materials.insert("path".into(), coloured([0.6, 0.57, 0.52]));
    let (eye, to) = (Vec3::new(0.0, -7.6, 2.4), Vec3::new(0.0, -2.4, 0.0));
    let px = draw_from(&mut off, &scene, 1, Style::Vector, eye, to);
    let row = |y: f64| shows(eye, to, [0.0, y, 0.05]).1;
    let grass = rgb(&px, (160, row(-3.8)));
    let path = {
        let mut all: Vec<[f64; 3]> = (row(-2.0)..row(-2.8)).flat_map(|y| (60..260).map(move |x| (x, y))).map(|p| rgb(&px, p)).collect();
        all.sort_by(|a, b| tone(*a).total_cmp(&tone(*b)));
        all
    };
    let same = path.iter().filter(|c| unlike(**c, path[path.len() * 3 / 4]) < 12.0).count();
    eprintln!("{same} of {}, path {:?}, grass {grass:?}", path.len(), path[path.len() * 3 / 4]);
    assert!(unlike(path[path.len() * 3 / 4], grass) > 40.0);
    assert!(same * 100 > path.len() * 95, "{same} of {} pixels of the path are its colour", path.len());
}

/// A stone a little lower than the grass around it ends where its edge is, seen from near by.
#[test]
fn a_stone_in_the_grass_ends_at_its_edge() {
    let Some(mut off) = renderer() else { return };
    let mut more = lawn(Grass { blades: 12_000, ..TURF });
    more.push(slab("path", 6, [-1.0, -3.0, 0.0], [1.0, -2.0, 0.035]));
    let mut scene = garden(more);
    scene.materials.insert("path".into(), coloured([0.6, 0.57, 0.52]));
    let (eye, to) = (Vec3::new(0.0, -4.4, 1.2), Vec3::new(0.0, -3.0, 0.06));
    let px = draw_from(&mut off, &scene, 1, Style::Vector, eye, to);
    let (_, edge) = shows(eye, to, [0.0, -3.0, 0.035]);
    let (stone, grass) = (rgb(&px, (160, edge - 30)), rgb(&px, (160, edge + 40)));
    assert!(unlike(stone, grass) > 40.0, "a stone {stone:?}, grass {grass:?}");
    // The first row from above that is grass.
    let ends = |x: u32| (edge - 30..edge + 40).find(|y| unlike(rgb(&px, (x, *y)), grass) < 6.0).unwrap_or(0);
    let rows: Vec<f64> = (60..260).map(|x| f64::from(ends(x)) - f64::from(edge)).collect();
    let mean = rows.iter().sum::<f64>() / rows.len() as f64;
    let far = rows.iter().filter(|r| (**r - mean).abs() > 3.0).count();
    eprintln!("the stone ends {mean:.1} pixels below its edge, {far} columns stray");
    assert!((-2.0..5.0).contains(&mean) && far < 20, "the stone ends {mean:.1} pixels below its edge, {far} columns stray");
}

/// Where a wall stands in the grass a line drawing has a line along its foot, in a room and outside.
#[test]
fn the_foot_of_a_wall_in_the_grass_is_drawn() {
    let Some(mut off) = renderer() else { return };
    for room in [true, false] {
        let mut scene = garden(lawn(Grass { blades: 8000, ..TURF }));
        scene.meshes.push(slab("wall", 6, [-8.0, -0.6, 0.0], [8.0, -0.5, 2.6]));
        if room {
            in_a_room(&mut scene, -0.55);
        }
        let (eye, to) = (Vec3::new(0.0, -5.2, 1.4), Vec3::new(0.0, -0.6, 1.5));
        let px = draw_from(&mut off, &scene, 1 + u64::from(room), Style::LineDrawing, eye, to);
        let (_, y) = shows(eye, to, [0.0, -0.6, 0.04]);
        let n = (40..280u32).filter(|x| (y - 5..y + 6).any(|y| tone(rgb(&px, (*x, y))) < 200.0)).count();
        eprintln!("in a room: {room}, {n} of 240 columns");
        assert!(n > 215, "in a room: {room}, {n} of 240 columns show the foot of the wall");
    }
}

/// Seen from above, a lawn on earth painted as grass goes on in that without a step; the shadows on it are seen.
#[test]
fn a_lawn_on_painted_grass_ends_gently() {
    let Some(mut off) = renderer() else { return };
    let mut more = of_material(tiles(TURF, "turf", [-4.8, -4.8], 8, 8), "blades");
    more.push(slab("wall", 5, [-1.65, -3.5, 0.0], [-1.55, -3.4, 1.6]));
    let mut scene = garden(more);
    scene.meshes[0].material = "painted".into();
    scene.materials.insert("blades".into(), coloured([0.15, 0.26, 0.06]));
    scene.materials.insert("painted".into(), coloured([0.05, 0.09, 0.02]));
    let mut steps = Vec::new();
    // By a high sun and by a low one.
    for (dir, long) in [([-0.4, -0.6, 0.69], 1.0), ([-0.5, -0.75, 0.42], 1.6)] {
        for (style, most) in [(Style::Vector, 6.0), (Style::Watercolor, 14.0), (Style::Duotone, 14.0)] {
            let px = draw_lit(&mut off, &scene, 1, style, (Vec3::new(0.0, -2.6, 6.0), Vec3::new(0.0, -2.59, 0.0)), dir);
            // The mean of a patch: a wash is uneven.
            let patch = |x: f64, y: f64| {
                let (a, b) = above(x, y);
                let mut sum = [0.0; 3];
                for i in 0..225 {
                    let c = rgb(&px, (a + i % 15 - 7, b + i / 15 - 7));
                    (0..3).for_each(|k| sum[k] += c[k] / 225.0);
                }
                sum
            };
            let (lawn, painted) = (patch(-0.4, -2.0), patch(0.4, -2.0));
            let (x, y) = above(-1.6 + 0.35 * long, -3.45 + 0.52 * long);
            let shadow = (0..49).map(|i| tone(rgb(&px, (x + i % 7 - 3, y + i / 7 - 3)))).fold(255.0, f64::min);
            // Between the two, from 10 cm in the lawn to 10 cm beside it.
            let ((left, y), (right, _)) = (above(-0.1, -4.0), above(0.1, -4.0));
            let marks = (y - 60..y).flat_map(|y| (left..right).map(move |x| (x, y)));
            let marks = marks.filter(|p| style != Style::Watercolor && unlike(rgb(&px, *p), lawn).min(unlike(rgb(&px, *p), painted)) > most).count();
            eprintln!("{style:?}: the lawn {lawn:.0?}, painted {painted:.0?}, a shadow {shadow:.0}, {marks} marks between them");
            assert!(marks < 12, "{style:?}: {marks} pixels between the two are like neither");
            steps.push((style, unlike(lawn, painted), most, (tone(lawn) - shadow) / tone(lawn)));
        }
    }
    for (style, step, most, shadow) in steps {
        assert!(step < most, "{style:?}: a step of {step:.0}");
        assert!(shadow > 0.12, "{style:?}: a shadow is only {shadow:.2} darker");
    }
}
