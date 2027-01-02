//! The raster view's material images: detail past 256 pixels, the far mean, roughness, metalness
//! and occlusion images, normal map conventions, and holes in the picture and in both shadow maps.
#![allow(clippy::unwrap_used, clippy::panic)]

use crate::camera::{Camera, Orbit, view_proj};
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions};
use crate::texels::decode;
use crate::types::{ArchId, MaterialDef, Mesh, Scene3d};
use cadcraft_arch3d::light::{LightKind, SceneLight};
use cadcraft_doc::arch::ImageRgba;
use cadcraft_geom::Vec3;

const SIZE: u32 = 256;

fn image(n: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> ImageRgba {
    let mut rgba = Vec::new();
    for y in 0..n {
        for x in 0..n {
            rgba.extend_from_slice(&px(x, y));
        }
    }
    ImageRgba::new(n, n, rgba)
}

fn grey(v: u8) -> [u8; 4] {
    [v, v, v, 255]
}

/// A horizontal square of half side `half` at height `z`, UVs in metres from its corner.
fn plate(material: &str, object: u32, half: f32, z: f32) -> Mesh {
    let mut m = Mesh::new(material, ArchId(object));
    for p in [[-half, -half], [half, -half], [half, half], [-half, half]] {
        m.positions.push([p[0], p[1], z]);
        m.normals.push([0.0, 0.0, 1.0]);
        m.uvs.push([p[0] + half, p[1] + half]);
    }
    m.indices = vec![0, 1, 2, 0, 2, 3].into();
    m
}

fn scene(meshes: Vec<Mesh>, def: MaterialDef, images: Vec<(&str, ImageRgba)>) -> Scene3d {
    let mut s = Scene3d { meshes, ..Default::default() };
    s.bounds = crate::types::Bounds3::new([-3.0, -3.0, 0.0], [3.0, 3.0, 1.0]);
    s.materials.insert("mat".into(), def);
    s.textures.extend(images.into_iter().map(|(k, i)| (k.to_string(), i)));
    s
}

fn above(distance: f64) -> Camera {
    Camera::Orbit(Orbit::at_origin(0.0, 89.9, distance, 45.0))
}

fn renderer() -> Option<Offscreen> {
    let (device, queue) = crate::gputest::shared_device()?;
    Some(Offscreen::with_device(device, queue, (SIZE, SIZE)))
}

struct Shot {
    rgba: Vec<u8>,
    vp: [[f32; 4]; 4],
}

impl Shot {
    fn of(r: &mut Offscreen, scene: &Scene3d, key: u64, camera: Camera, light: &Light, opts: &RenderOptions) -> Shot {
        r.render_with(scene, key, &camera, light, opts);
        Shot { rgba: r.read_rgba().unwrap(), vp: view_proj(&camera, 1.0) }
    }

    /// The colour in linear light where world point `p` is drawn.
    fn at(&self, p: [f32; 3]) -> [f32; 3] {
        let clip: Vec<f32> = (0..4).map(|r| (0..3).map(|c| self.vp[c][r] * p[c]).sum::<f32>() + self.vp[3][r]).collect();
        let x = ((clip[0] / clip[3] * 0.5 + 0.5) * SIZE as f32) as u32;
        let y = ((0.5 - clip[1] / clip[3] * 0.5) * SIZE as f32) as u32;
        let i = ((y.min(SIZE - 1) * SIZE + x.min(SIZE - 1)) * 4) as usize;
        [0, 1, 2].map(|c| decode(self.rgba[i + c]))
    }
}

/// The sun overhead, or along `dir`.
fn sun(dir: [f32; 3]) -> Light {
    Light::new(dir, 0.25)
}

const UP: [f32; 3] = [0.0, 0.0, 1.0];

#[test]
fn a_photo_keeps_its_fine_detail() {
    let Some(mut r) = renderer() else { return };
    // Dark joints 3 pixels wide on a 1024 px image over 1 m: 256 px would wash them out.
    let tiles = image(1024, |x, y| if x % 256 < 3 || y % 256 < 3 { grey(10) } else { grey(230) });
    let def = MaterialDef { texture: Some("t".into()), ..Default::default() };
    let s = scene(vec![plate("mat", 1, 1.0, 0.0)], def, vec![("t", tiles)]);
    let shot = Shot::of(&mut r, &s, 1, above(0.3), &sun(UP), &RenderOptions::default());
    assert_eq!(r.gpu.texture_layers().edge(), 1024);
    // UV 1.0 is the world origin, where two joints cross; 1.5 mm in is the middle of a joint.
    let (joint, tile) = (shot.at([0.0015, 0.05, 0.0])[0], shot.at([0.05, 0.05, 0.0])[0]);
    assert!(tile > 20.0 * joint, "joint {joint}, tile {tile}");
}

#[test]
fn a_far_checker_is_its_mean() {
    let Some(mut r) = renderer() else { return };
    let checker = image(64, |x, y| if (x / 32 + y / 32) % 2 == 0 { grey(255) } else { grey(0) });
    let def = |texture: Option<String>, v: f32| MaterialDef { texture, base_color: [v, v, v, 1.0], tile: [0.01, 0.01], ..Default::default() };
    let light = Light::new([1.0, 0.0, 0.0], 0.9);
    let fine = scene(vec![plate("mat", 1, 1.0, 0.0)], def(Some("t".into()), 1.0), vec![("t", checker)]);
    let flat = scene(vec![plate("mat", 1, 1.0, 0.0)], def(None, 0.5), vec![]);
    let a = Shot::of(&mut r, &fine, 1, above(4.0), &light, &RenderOptions::default()).at([0.2, 0.3, 0.0]);
    let b = Shot::of(&mut r, &flat, 2, above(4.0), &light, &RenderOptions::default()).at([0.2, 0.3, 0.0]);
    assert!((a[1] - b[1]).abs() < 0.03 * b[1], "{a:?} against the mean {b:?}");
}

#[test]
fn surface_images_change_the_highlight_the_metal_and_the_shade() {
    let Some(mut r) = renderer() else { return };
    // Left half smooth, right half rough, all metal.
    let map = |occlusion: u8| image(64, move |x, _| [occlusion, if x < 32 { 60 } else { 255 }, 255, 255]);
    let def = MaterialDef {
        base_color: [0.6, 0.6, 0.6, 1.0],
        metallic: 1.0,
        roughness: 1.0,
        roughness_texture: Some("r".into()),
        metallic_texture: Some("r".into()),
        occlusion_texture: Some("r".into()),
        tile: [2.0, 2.0],
        ..Default::default()
    };
    let open = scene(vec![plate("mat", 1, 1.0, 0.0)], def.clone(), vec![("r", map(255))]);
    let shot = Shot::of(&mut r, &open, 1, above(4.0), &sun(UP), &RenderOptions::default());
    let (smooth, rough) = (shot.at([-0.1, 0.0, 0.0])[1], shot.at([0.1, 0.0, 0.0])[1]);
    assert!(smooth > 2.0 * rough, "highlight: smooth {smooth}, rough {rough}");
    // With the sun on the horizon only the ambient light is left, and occlusion takes half of it.
    let dark = scene(vec![plate("mat", 1, 1.0, 0.0)], def, vec![("r", map(128))]);
    let side = sun([1.0, 0.0, 0.0]);
    let a = Shot::of(&mut r, &open, 1, above(4.0), &side, &RenderOptions::default()).at([0.5, 0.5, 0.0])[1];
    // The same key names other pixels here: a fresh renderer uploads them.
    let mut r = renderer().unwrap();
    let b = Shot::of(&mut r, &dark, 2, above(4.0), &side, &RenderOptions::default()).at([0.5, 0.5, 0.0])[1];
    assert!((b / a - 0.5).abs() < 0.03, "ambient {a}, occluded {b}");
}

/// A 2 m lattice at 1 m, its stripes 0.25 m wide along y, over a 6 m floor.
fn lattice(cutout: bool) -> Scene3d {
    let stripes = image(64, |x, _| if x < 32 { grey(255) } else { [255, 255, 255, 0] });
    let def = MaterialDef { texture: Some("t".into()), tile: [0.5, 0.5], cutout, base_color: [1.0, 0.0, 0.0, 1.0], ..Default::default() };
    scene(vec![plate("floor", 2, 3.0, 0.0), plate("mat", 1, 1.0, 1.0)], def, vec![("t", stripes)])
}

/// The light on the floor along x in a row that the lattice does not hide, by 5 cm.
fn row(shot: &Shot, from: f32) -> Vec<f32> {
    (0..16).map(|i| shot.at([from + 0.05 * i as f32, 0.0, 0.0])[1]).collect()
}

/// How many of `row` are lit, taking the middle between its limits `dark` and `lit` as the border.
fn lit_share(row: &[f32], dark: f32, lit: f32) -> f32 {
    row.iter().filter(|v| **v > (dark + lit) * 0.5).count() as f32 / row.len() as f32
}

#[test]
fn holes_show_what_is_behind_and_let_the_sun_through() {
    let Some(mut r) = renderer() else { return };
    // The sun at 45 degrees from +x: the lattice's shadow lies a metre towards -x.
    let light = sun([std::f32::consts::FRAC_1_SQRT_2, 0.0, std::f32::consts::FRAC_1_SQRT_2]);
    let mut shots = Vec::new();
    for (key, cutout) in [(1, true), (2, false)] {
        let s = lattice(cutout);
        let map = r.build_shadow(&s, key, &light, false).expect("a sun map");
        let opts = RenderOptions { shadow: Some(&map), ..Default::default() };
        shots.push(Shot::of(&mut r, &s, key, above(9.0), &light, &opts));
    }
    let [open, solid] = &shots[..] else { panic!("two shots") };
    // Straight down: x = -0.9 is a stripe, x = -0.6 a hole over the floor.
    let red = |c: [f32; 3]| c[0] > 5.0 * c[1];
    assert!(red(open.at([-0.9, 0.0, 1.0])), "a stripe is red");
    assert!(!red(open.at([-0.6, 0.0, 1.0])), "a hole shows the floor");
    assert!(red(solid.at([-0.6, 0.0, 1.0])), "without the flag the texel is drawn");
    // On the floor beside it, from -1.95 m: half in the sun, against all of it in the shade.
    let (lit, dark) = (open.at([-2.5, 0.0, 0.0])[1], solid.at([-1.5, 0.0, 0.0])[1]);
    assert!(lit > 1.5 * dark, "sun {lit}, shade {dark}");
    let share = lit_share(&row(open, -1.95), dark, lit);
    assert!((0.3..=0.7).contains(&share), "{share} of the lattice's shadow is lit");
    assert_eq!(lit_share(&row(solid, -1.95), dark, lit), 0.0);
}

#[test]
fn a_lamp_shines_through_the_holes() {
    let Some(mut r) = renderer() else { return };
    let mut shares = Vec::new();
    for (key, cutout) in [(1, true), (2, false)] {
        let mut s = lattice(cutout);
        // A point light a metre over the lattice's right edge: its rays reach x = -1.9 through x = -0.5.
        let lamp = SceneLight { id: ArchId(9), kind: LightKind::Point, position: Vec3::new(0.9, 0.0, 2.0), intensity: 4000.0, ..Default::default() };
        s.lights.push(SceneLight { color: [1.0; 3], ..lamp });
        let lighting = Lighting { sun: None, ..Lighting::default() };
        let camera = above(9.0);
        let frame = r.lit_frame(&s, key, [0.0, 0.0, 9.0], &lighting, false).expect("a lit frame");
        let light = Light::new(UP, 0.25);
        let shot = Shot::of(&mut r, &s, key, camera, &light, &RenderOptions { lit: Some(&frame), ..Default::default() });
        let row = row(&shot, -2.0);
        let lit = shot.at([2.5, 0.0, 0.0])[1].min(shot.at([1.5, 1.5, 0.0])[1]);
        shares.push(lit_share(&row, 0.0, row.iter().fold(0.02f32, |m, v| m.max(*v))) * f32::from(u8::from(lit > 0.0)));
    }
    assert!((0.2..=0.8).contains(&shares[0]), "through the holes {}", shares[0]);
    assert!(shares[1] <= 0.2, "through a solid plate {}", shares[1]);
}

#[test]
fn a_normal_maps_green_points_where_it_says() {
    let Some(mut r) = renderer() else { return };
    // Leans along +v (world +y here), or against it with the green pointing up the image.
    let lean = image(8, |_, _| [128, 218, 218, 255]);
    let mut shot = |up: bool, key: u64| {
        let def = MaterialDef { normal_texture: Some("n:normal".into()), normal_up: up, ..Default::default() };
        let s = scene(vec![plate("mat", 1, 1.0, 0.0)], def, vec![("n:normal", lean.clone())]);
        let lighting = Lighting { sun: Some(sun([0.0, 0.6, 0.8])), sun_shadow: false, exposure: 1.0e-5, ..Lighting::default() };
        let camera = above(4.0);
        let frame = r.lit_frame(&s, key, [0.0, 0.0, 9.0], &lighting, false).expect("a lit frame");
        Shot::of(&mut r, &s, key, camera, &sun([0.0, 0.6, 0.8]), &RenderOptions { lit: Some(&frame), ..Default::default() }).at([0.0; 3])[1]
    };
    let (down, up) = (shot(false, 1), shot(true, 2));
    // As the path tracer draws it (`a_normal_map_leans_the_surface_and_its_green_has_a_direction`).
    assert!(down > 1.5 * up, "green down {down}, green up {up}");
}

/// A wall along x painted with a 2 x 2 m picture of four colours, a camera before its right face
/// (which looks along -y), and the colour at four points of it.
pub(crate) fn pictured_wall() -> (Scene3d, Camera, [([f32; 3], [f32; 3]); 4]) {
    use cadcraft_doc::arch::{ArchModel, MaterialRef, MaterialSpec, Paint, Wall};
    let (red, green, blue, white) = ([230, 10, 10, 255], [10, 230, 10, 255], [10, 10, 230, 255], [230, 230, 230, 255]);
    let mut m = ArchModel::default();
    m.images.insert("m".into(), image(64, |x, y| [[red, green], [blue, white]][usize::from(y >= 32)][usize::from(x >= 32)]));
    m.materials.insert("m".into(), MaterialSpec { texture: Some("m".into()), size: [2.0, 2.0], roughness: 1.0, ..Default::default() });
    let (start, end) = (cadcraft_geom::Vec2::new(0.0, 0.0), cadcraft_geom::Vec2::new(4.0, 0.0));
    m.walls.push(Wall { id: ArchId(0), start, end, thickness: 0.2, height: 2.0, ..Default::default() });
    m.paints.insert("wall/w0/right".into(), Paint { material: Some(MaterialRef::Item("m".into())), ..Default::default() });
    let camera = Camera::Full(cadcraft_arch3d::camera::FullCamera::new(Vec3::new(3.0, -4.0, 1.0), Vec3::new(3.0, 0.0, 1.0), 45.0));
    let linear = |c: [u8; 4]| [decode(c[0]), decode(c[1]), decode(c[2])];
    // The picture's left edge is at x = 2 and its foot at z = 0.
    let at = |x: f32, z: f32, c| ([x, -0.1, z], linear(c));
    (Scene3d::build(&m), camera, [at(2.5, 1.5, red), at(3.5, 1.5, green), at(2.5, 0.5, blue), at(3.5, 0.5, white)])
}

/// Whether `got` is the colour `want` in some light: the same channels are the bright ones.
pub(crate) fn same_hue(got: [f32; 3], want: [f32; 3]) -> bool {
    let most = got.iter().fold(1e-6f32, |a, b| a.max(*b));
    got.iter().zip(want).all(|(g, w)| (g / most > 0.4) == (w > 0.4))
}

#[test]
fn a_painted_wall_shows_its_picture_the_right_way_round() {
    let Some(mut r) = renderer() else { return };
    let (s, camera, points) = pictured_wall();
    let shot = Shot::of(&mut r, &s, 1, camera, &sun([0.0, -1.0, 0.2]), &RenderOptions::default());
    for (p, c) in points {
        assert!(same_hue(shot.at(p), c), "{p:?}: {:?}, not {c:?}", shot.at(p));
    }
}

#[test]
fn a_sheer_is_blended_by_its_alpha_and_a_leaf_is_cut() {
    let Some(mut r) = renderer() else { return };
    let mut key = 0;
    let mut middle = |alpha: &dyn Fn(u32) -> u8| {
        key += 1;
        let file = cadcraft_doc::arch::ImageFile::of(&image(64, |x, _| [0, 0, 0, alpha(x)])).unwrap();
        let def = MaterialDef { texture: Some("t".into()), blend: true, ..Default::default() };
        let mut s = scene(vec![plate("floor", 2, 3.0, 0.0), plate("mat", 1, 1.0, 1.0)], def, vec![]);
        s.image_files.insert("t".into(), file);
        let layers = crate::textures::SceneLayers::of(&s);
        let draw = crate::pipeline::material_draw(&s, &layers, "mat");
        let shot = Shot::of(&mut r, &s, key, above(9.0), &sun([0.0, 0.0, 1.0]), &RenderOptions::default());
        (shot.at([0.25, 0.25, 1.0])[1], draw.is_blended(), draw.cutout)
    };
    let (solid, light, half, clear) = (middle(&|_| 255), middle(&|_| 102), middle(&|_| 153), middle(&|_| 0));
    assert!(solid.0 < 0.5 * half.0 && half.0 < 0.9 * light.0 && light.0 < 0.9 * clear.0, "{solid:?} {half:?} {light:?} {clear:?}");
    assert!(light.1 && !light.2, "a sheer is blended");
    // All or nothing, but for a rim: cut, so that leaves hide each other whatever their order.
    let leaf = middle(&|x| {
        if x < 31 {
            0
        } else if x == 31 {
            100
        } else {
            255
        }
    });
    assert!(!leaf.1 && leaf.2);
}

/// A 20 m site whose ground shows a picture of four colours, 4 m a repeat, with a painted path over
/// part of it, a camera that sees the site's edge and the horizon plane behind it, and what is where.
pub(crate) fn pictured_ground() -> (Scene3d, Camera, Vec<([f32; 3], [f32; 3])>) {
    use cadcraft_doc::arch::{ArchModel, MaterialRef, MaterialSpec, ModifierKind, Paint, PathKind, Terrain, TerrainModifier};
    use cadcraft_geom::Vec2;
    let (red, green, blue, white) = ([230, 10, 10, 255], [10, 230, 10, 255], [10, 10, 230, 255], [230, 230, 230, 255]);
    let mut m = ArchModel::default();
    m.images.insert("m".into(), image(64, |x, y| [[red, green], [blue, white]][usize::from(y >= 32)][usize::from(x >= 32)]));
    m.materials.insert("m".into(), MaterialSpec { texture: Some("m".into()), size: [4.0, 4.0], roughness: 1.0, ..Default::default() });
    let ring = |a: f64, b: f64, c: f64, d: f64| vec![Vec2::new(a, b), Vec2::new(c, b), Vec2::new(c, d), Vec2::new(a, d)];
    let path = ModifierKind::Path { kind: PathKind::Road, polygon: ring(12.0, 0.0, 16.0, 20.0), thickness: 0.05, material: "gravel".into() };
    m.terrain = Some(Terrain { boundary: ring(0.0, 0.0, 20.0, 20.0), modifiers: vec![TerrainModifier { id: 0, kind: path }], ..Default::default() });
    for key in ["terrain/t0", "terrain/tm0"] {
        m.paints.insert(key.into(), Paint { material: Some(MaterialRef::Item("m".into())), ..Default::default() });
    }
    let camera = Camera::Full(cadcraft_arch3d::camera::FullCamera::new(Vec3::new(18.0, -10.0, 6.0), Vec3::new(18.0, 3.0, 0.0), 50.0));
    let linear = |c: [u8; 4]| [decode(c[0]), decode(c[1]), decode(c[2])];
    // Every fourth metre from the plan's origin the picture starts again; its top is to the north.
    let mut points = Vec::new();
    for x in [13.0, 17.0, 21.0] {
        for (dx, y, c) in [(0.0, 3.0, red), (2.0, 3.0, green), (0.0, 1.0, blue), (2.0, 1.0, white)] {
            points.push(([x + dx, y, 0.0], linear(c)));
        }
    }
    (Scene3d::build(&m), camera, points)
}

#[test]
fn painted_ground_shows_its_picture_across_the_site_a_path_and_the_horizon() {
    let Some(mut r) = renderer() else { return };
    let (s, camera, points) = pictured_ground();
    assert!(s.horizon.is_some());
    let shot = Shot::of(&mut r, &s, 1, camera, &sun([0.0, 0.0, 1.0]), &RenderOptions::default());
    for (p, c) in points {
        assert!(same_hue(shot.at(p), c), "{p:?}: {:?}, not {c:?}", shot.at(p));
    }
}

#[test]
fn a_fine_picture_on_far_ground_is_its_mean_and_does_not_flicker() {
    use cadcraft_doc::arch::{ArchModel, MaterialRef, MaterialSpec, Paint, Terrain};
    let Some(mut r) = renderer() else { return };
    let mut m = ArchModel::default();
    m.images.insert("m".into(), image(64, |x, y| if (x / 8 + y / 8) % 2 == 0 { [240, 240, 240, 255] } else { [5, 5, 5, 255] }));
    m.materials.insert("m".into(), MaterialSpec { texture: Some("m".into()), size: [0.5, 0.5], roughness: 1.0, ..Default::default() });
    let boundary = [[0.0, 0.0], [80.0, 0.0], [80.0, 80.0], [0.0, 80.0]].map(|[x, y]| cadcraft_geom::Vec2::new(x, y)).to_vec();
    m.terrain = Some(Terrain { boundary, ..Default::default() });
    m.paints.insert("terrain/t0".into(), Paint { material: Some(MaterialRef::Item("m".into())), ..Default::default() });
    let s = Scene3d::build(&m);
    let mut key = 0;
    let mut row = |shift: f64| {
        key += 1;
        let eye = Vec3::new(40.0 + shift, 1.0, 6.0);
        let camera = Camera::Full(cadcraft_arch3d::camera::FullCamera::new(eye, Vec3::new(40.0 + shift, 60.0, 0.0), 40.0));
        let shot = Shot::of(&mut r, &s, key, camera, &sun([0.0, 0.0, 1.0]), &RenderOptions::default());
        // The site's far end and the plane beyond it.
        [55.0, 65.0, 95.0].iter().flat_map(|y| (0..24).map(move |i| [34.0 + 0.5 * i as f32, *y, 0.0])).map(|p| shot.at(p)[0]).collect::<Vec<f32>>()
    };
    let (a, b) = (row(0.0), row(0.09));
    let mean = a.iter().sum::<f32>() / a.len() as f32;
    for (a, b) in a.iter().zip(&b) {
        assert!((a / mean - 1.0).abs() < 0.1 && (a - b).abs() / mean < 0.1, "{a} and {b} by a mean of {mean}");
    }
}

/// Seen from far, bumps too small to see make a surface rougher and not a mirror; a flat map changes nothing.
#[test]
fn bumps_too_far_to_see_roughen_the_surface() {
    let Some(mut r) = renderer() else { return };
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
    let mut key = 40;
    let mut seen = |normal: Option<&str>| {
        key += 1;
        let s = scene(vec![plate("mat", 1, 1.0, 0.0)], metal(normal), images());
        let lighting = Lighting { sun: Some(sun(UP)), sun_shadow: false, exposure: 1.0e-5, ..Lighting::default() };
        let frame = r.lit_frame(&s, key, [0.0, 0.0, 9.0], &lighting, false).expect("a lit frame");
        Shot::of(&mut r, &s, key, above(4.0), &sun(UP), &RenderOptions { lit: Some(&frame), ..Default::default() }).at([0.0; 3])[1]
    };
    let (none, flat, rough) = (seen(None), seen(Some("flat:normal")), seen(Some("bumps:normal")));
    assert!((flat / none - 1.0).abs() < 0.02, "a flat map: {flat} for {none}");
    assert!(rough < 0.5 * none, "bumps: {rough}, and {none} without them");
    assert!(rough > 0.0);
}

/// A window shows what is behind it, through a second window too, and mirrors the sky, most at a grazing angle.
#[test]
fn a_window_is_clear_and_mirrors_the_sky() {
    let Some(mut r) = renderer() else { return };
    let env = std::sync::Arc::new(crate::environment::Environment::uniform([2000.0; 3], 32, 16));
    let mut key = 60;
    let mut seen = |colour: [f32; 4], panes: usize, elevation: f64| {
        key += 1;
        let mut meshes = vec![plate("mat", 1, 3.0, 0.0)];
        meshes.extend((0..panes * 2).map(|i| plate("window-glass", 9, 3.0, 0.2 + 0.006 * i as f32)));
        let s = scene(meshes, MaterialDef { base_color: colour, roughness: 1.0, ..Default::default() }, vec![]);
        let lighting = Lighting { sun: None, environment: Some(env.clone()), exposure: 2.0e-4, ..Lighting::default() };
        let camera = Camera::Orbit(Orbit::at_origin(0.0, elevation, 4.0, 45.0));
        let frame = r.lit_frame(&s, key, [0.0, 0.0, 9.0], &lighting, false).expect("a lit frame");
        Shot::of(&mut r, &s, key, camera, &sun(UP), &RenderOptions { lit: Some(&frame), ..Default::default() }).at([0.0; 3])
    };
    let red = [0.8, 0.02, 0.02, 1.0];
    let (open, one, two) = (seen(red, 0, 89.0), seen(red, 1, 89.0), seen(red, 2, 89.0));
    assert!(one[0] > 0.75 * open[0] && two[0] > 0.6 * open[0], "red {} behind one pane {}, behind two {}", open[0], one[0], two[0]);
    assert!(one[1] < 0.3 * one[0] && two[1] < 0.5 * two[0], "and still red: {one:?} {two:?}");
    let black = [0.0, 0.0, 0.0, 1.0];
    let (straight, slanting) = (seen(black, 1, 89.0), seen(black, 1, 12.0));
    assert!(straight[1] > 0.01 && slanting[1] > 2.0 * straight[1], "the sky in the pane: {straight:?}, at a grazing angle {slanting:?}");
}

/// Under a ceiling the sky gives a little light almost without its colour; without one, all of it.
#[test]
fn a_room_is_not_lit_by_the_whole_sky() {
    let Some(mut r) = renderer() else { return };
    let env = std::sync::Arc::new(crate::environment::Environment::uniform([2000.0, 4000.0, 10_000.0], 32, 16));
    let mut key = 80;
    let mut floor = |roofed: bool| {
        key += 1;
        let mut meshes = vec![plate("mat", 1, 3.0, 0.0)];
        meshes.extend(roofed.then(|| plate("ceiling", 1, 3.0, 2.7)));
        let mut s = scene(meshes, MaterialDef { base_color: [0.5, 0.5, 0.5, 1.0], roughness: 1.0, ..Default::default() }, vec![]);
        let around = [[-3.0, -3.0], [3.0, -3.0], [3.0, 3.0], [-3.0, 3.0]].map(|[x, y]| cadcraft_geom::Vec2::new(x, y));
        s.spaces.extend(cadcraft_arch3d::spaces::Space::new(ArchId(1), &[&around], -0.1, [0.0, 0.0, 2.72]));
        // The probe grids are off: this test pins the flat `room_light` share, not the grids.
        let mut look = cadcraft_doc::arch::Look::default();
        look.bounce_light = false;
        let lighting = Lighting { sun: None, environment: Some(env.clone()), exposure: 1.0e-4, look, ..Lighting::default() };
        let frame = r.lit_frame(&s, key, [0.0, 0.0, 1.0], &lighting, false).expect("a lit frame");
        let camera = Camera::Orbit(Orbit::at_origin(0.0, 20.0, 2.0, 45.0));
        Shot::of(&mut r, &s, key, camera, &sun(UP), &RenderOptions { lit: Some(&frame), ..Default::default() }).at([0.0; 3])
    };
    let (open, room) = (floor(false), floor(true));
    assert!(open[2] > 3.0 * open[0], "outdoors is sky blue: {open:?}");
    assert!(room[2] < 2.0 * room[0] && room[0] > 0.002, "the room is not: {room:?}");
}

/// The technical style gives a material that has a picture, or one of the program's patterns, the one colour of its
/// picture seen from afar, times its own, and never white; what the picture leaves open stays open.
#[test]
fn the_technical_style_draws_a_picture_as_its_mean_colour() {
    let Some(mut r) = renderer() else { return };
    let technical = RenderOptions { style: crate::offscreen::Style::Technical, ..Default::default() };
    // Stripes of two colours, a colour of its own over them, and holes in every second one of a third.
    let stripes = image(64, |x, _| if x % 8 < 4 { [200, 60, 40, 255] } else { [90, 60, 40, 255] });
    let def = MaterialDef { base_color: [0.5, 1.0, 1.0, 1.0], texture: Some("stripes".into()), tile: [0.5, 0.5], ..Default::default() };
    let s = scene(vec![plate("mat", 1, 2.0, 0.5)], def, vec![("stripes", stripes)]);
    let shot = Shot::of(&mut r, &s, 1, above(8.0), &Light::DEFAULT, &technical);
    let mean = |a: u8, b: u8| (decode(a) + decode(b)) / 2.0;
    let want = [0.5 * mean(200, 90), decode(60), decode(40)];
    for p in [[0.0, 0.0, 0.5], [0.13, 0.4, 0.5], [-0.61, 0.8, 0.5]] {
        let got = shot.at(p);
        assert!((0..3).all(|k| (got[k] - want[k]).abs() < 0.02), "{got:?} at {p:?}, not {want:?}");
    }

    for (key, (material, finish)) in (10..).zip([("wall-brick", "brick"), ("roof-shingles", "shingles"), ("floor-wood", "wood")]) {
        let finish = cadcraft_doc::arch::Finish::parse(finish).unwrap();
        let want = cadcraft_arch3d::texture::mean_linear(&cadcraft_arch3d::texture::texture(finish));
        let mut s = scene(vec![plate(material, 1, 2.0, 0.5)], MaterialDef::default(), Vec::new());
        s.materials.clear();
        let got = Shot::of(&mut r, &s, key, above(8.0), &Light::DEFAULT, &technical).at([0.3, 0.2, 0.5]);
        assert!((0..3).all(|k| (got[k] - want[k]).abs() < 0.03), "{material}: {got:?}, not {want:?}");
    }

    let leaves = image(64, |x, _| if x < 32 { [40, 140, 40, 255] } else { [40, 140, 40, 0] });
    let def = MaterialDef { texture: Some("leaves".into()), tile: [2.0, 2.0], cutout: true, ..Default::default() };
    let below = plate("wall", 2, 2.0, 0.0);
    let s = scene(vec![plate("mat", 1, 2.0, 0.5), below], def, vec![("leaves", leaves)]);
    let shot = Shot::of(&mut r, &s, 3, above(8.0), &Light::DEFAULT, &technical);
    let (leaf, hole) = (shot.at([-1.5, 0.2, 0.5]), shot.at([-0.5, 0.2, 0.5]));
    assert!(leaf[1] > 2.0 * leaf[0] && leaf[1] > 0.2, "a leaf is green: {leaf:?}");
    assert!((hole[0] - hole[1]).abs() < 0.05, "the wall shows through the hole: {hole:?}");
}
