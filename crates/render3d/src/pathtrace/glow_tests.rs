use super::super::scene_gpu::{LENS_NITS, MAT_TRANS, apply_material_ext, build_gpu_scene, material_names};
use super::super::{Exposure, LinearStage, PathOptions, PathStatus, PathTracer, tracer};
use super::*;
use crate::camera::{Camera, Orbit};
use crate::lit_frame::Lighting;
use crate::types::MaterialDef;
use cadcraft_arch3d::MaterialExt;
use cadcraft_arch3d::light::{LightKind, SceneLight};
use cadcraft_geom::{Vec2, Vec3};

const PI: f64 = std::f64::consts::PI;

fn gpu_or_skip() -> Option<super::super::ComputeGpu> {
    let gpu = crate::gputest::shared_compute();
    if gpu.is_none() {
        eprintln!("SKIP: no compute device");
    }
    gpu
}

/// A box of `material` between two corners.
fn block(material: &str, id: u32, lo: [f64; 3], hi: [f64; 3]) -> Mesh {
    let mut m = Mesh::new(material, ArchId(id));
    let ring = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]].map(|[x, y]| Vec2::new(x, y));
    m.push_prism(&ring, lo[2], hi[2]);
    m
}

/// A level rectangle at height `z`, its corners' UVs those of the whole picture.
fn sheet(material: &str, id: u32, lo: [f32; 2], hi: [f32; 2], z: f32) -> Mesh {
    let mut m = Mesh::new(material, ArchId(id));
    m.positions = vec![[lo[0], lo[1], z], [hi[0], lo[1], z], [hi[0], hi[1], z], [lo[0], hi[1], z]].into();
    m.normals = vec![[0.0, 0.0, 1.0]; 4].into();
    m.uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].into();
    m.indices = vec![0, 1, 2, 0, 2, 3].into();
    m
}

fn black(emission: f32) -> MaterialDef {
    MaterialDef { base_color: [0.0, 0.0, 0.0, 1.0], roughness: 1.0, emission, ..Default::default() }
}

fn scene(meshes: Vec<Mesh>, materials: Vec<(&str, MaterialDef)>) -> Scene3d {
    let mut bounds = meshes[0].bounds();
    meshes.iter().skip(1).for_each(|m| bounds.extend(&m.bounds()));
    Scene3d { meshes, bounds, materials: materials.into_iter().map(|(n, d)| (n.to_string(), d)).collect(), ..Default::default() }
}

fn night() -> Lighting {
    Lighting { sun: None, ..Lighting::default() }
}

/// Lux at each `(point, normal)`.
fn lux(gpu: &super::super::ComputeGpu, scene: &Scene3d, probes: &[[[f64; 3]; 2]], spp: u32, bounces: u32) -> Vec<f64> {
    let opts = PathOptions { spp, bounces, ..Default::default() };
    let out = tracer::irradiance(gpu, scene, &night(), false, probes, &opts).expect("irradiance");
    out.iter().map(|e| f64::from(super::super::luminance(*e))).collect()
}

/// The radiance of a picture from straight above, as the mean and the spread of `spp` samples over its middle.
fn from_above(gpu: &super::super::ComputeGpu, scene: &Scene3d, spp: u32, bounces: u32) -> Vec<[f32; 3]> {
    from_above_at(gpu, scene, spp, bounces, 0.0)
}

/// [`from_above`], `x` metres off the origin.
fn from_above_at(gpu: &super::super::ComputeGpu, scene: &Scene3d, spp: u32, bounces: u32, x: f64) -> Vec<[f32; 3]> {
    let camera = Camera::Orbit(Orbit { target: Vec3::new(x, 0.0, 0.0), ..Orbit::at_origin(0.0, 89.9, 6.0, 40.0) });
    let opts =
        PathOptions { spp, bounces, denoise: false, exposure: Exposure::Fixed(1.0), keep_linear: Some(LinearStage::Radiance), ..Default::default() };
    let mut t = PathTracer::new(gpu, scene, &camera, &night(), false, (48, 48), &opts, None).expect("tracer");
    while matches!(t.step(gpu), PathStatus::Running { .. }) {}
    t.stats().linear.expect("the radiance")
}

fn mean(p: &[[f32; 3]]) -> f64 {
    p.iter().map(|c| f64::from(super::super::luminance(*c))).sum::<f64>() / p.len() as f64
}

/// Lux at the middle of a rectangle of `l` nits, `a` x `b` m and `h` m above, from the form factor of a corner.
fn under_a_sheet(l: f64, a: f64, b: f64, h: f64) -> f64 {
    let (x, y) = (a / 2.0 / h, b / 2.0 / h);
    let corner = |x: f64, y: f64| x / (1.0 + x * x).sqrt() * (y / (1.0 + x * x).sqrt()).atan();
    4.0 * l * 0.5 * (corner(x, y) + corner(y, x))
}

#[test]
fn a_glowing_sheet_lights_what_is_under_it() {
    let Some(gpu) = gpu_or_skip() else { return };
    let s = scene(vec![sheet("glow", 1, [-0.3, -0.2], [0.3, 0.2], 1.0)], vec![("glow", black(500.0))]);
    let want = under_a_sheet(500.0, 0.6, 0.4, 1.0);
    for bounces in [0, 3] {
        let e = lux(&gpu, &s, &[[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]], 4096, bounces)[0];
        assert!((e - want).abs() < 0.02 * want, "{e} lx for {want}, {bounces} bounces");
    }
}

#[test]
fn a_picture_says_where_a_sheet_glows() {
    let Some(gpu) = gpu_or_skip() else { return };
    // Dark for x below the middle, half as bright in green only above.
    let mut rgba = Vec::new();
    for _ in 0..16 {
        for x in 0..16 {
            rgba.extend(if x < 8 { [0, 0, 0, 255] } else { [0, 188, 0, 255] });
        }
    }
    let def = MaterialDef { emission_texture: Some("glow".into()), ..black(500.0) };
    let mut s = scene(vec![sheet("glow", 1, [-0.4, -0.4], [0.4, 0.4], 0.5)], vec![("glow", def.clone())]);
    s.textures.insert("glow".into(), ImageRgba::new(16, 16, rgba));
    let half = scene(vec![sheet("glow", 1, [0.0, -0.4], [0.4, 0.4], 0.5)], vec![("glow", black(500.0 * 0.5029 * 0.7152))]);
    let probe = [[[0.2, 0.0, 0.0], [0.0, 0.0, 1.0]]];
    let (e, want) = (lux(&gpu, &s, &probe, 4096, 0)[0], lux(&gpu, &half, &probe, 4096, 0)[0]);
    // A triangle gives off its mean evenly, so the light is spread a little wider than the picture.
    assert!(e > 0.6 * want && e < 1.1 * want, "{e} lx for {want}");
    // The camera sees the picture itself: 251 nits of green on half of the sheet, about 48 of the pixels.
    let seen = from_above(&gpu, &s, 8, 0);
    let lit: Vec<_> = seen.iter().filter(|p| p[1] > 125.0).collect();
    assert!((38..58).contains(&lit.len()), "{} pixels glow", lit.len());
    assert!(lit.iter().all(|p| p[0] < 1.0 && p[1] < 260.0) && lit.iter().any(|p| p[1] > 243.0), "{lit:?}");
}

/// Light found by paths and light sampled come to the same: against the same rectangle as an area light.
#[test]
fn a_glowing_sheet_and_an_area_light_of_its_size_light_a_room_alike() {
    let Some(gpu) = gpu_or_skip() else { return };
    let floor = |roughness: f32| MaterialDef { base_color: [0.7, 0.7, 0.7, 1.0], roughness, ..Default::default() };
    for roughness in [1.0, 0.25] {
        let room = || vec![block("floor", 1, [-2.0, -2.0, -0.1], [2.0, 2.0, 0.0]), block("floor", 2, [-2.0, 1.0, 0.0], [2.0, 1.1, 0.95])];
        let mut glowing = scene(room(), vec![("floor", floor(roughness)), ("glow", black(900.0))]);
        glowing.meshes.push(sheet("glow", 3, [-0.3, -0.3], [0.3, 0.3], 1.0));
        let mut lamp = scene(room(), vec![("floor", floor(roughness)), ("glow", black(0.0))]);
        lamp.meshes.push(sheet("glow", 3, [-0.3, -0.3], [0.3, 0.3], 1.001));
        lamp.lights.push(SceneLight {
            id: ArchId(9),
            kind: LightKind::Area,
            position: Vec3::new(0.0, 0.0, 1.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 900.0 * 0.36,
            color: [1.0; 3],
            size: [0.6, 0.6],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ..Default::default()
        });
        // Without the sheet itself, which is seen in one of the pictures only.
        let rest = |p: Vec<[f32; 3]>| -> Vec<[f32; 3]> {
            (0..48 * 48).filter(|i| !(16..32).contains(&(i % 48)) || !(16..32).contains(&(i / 48))).map(|i| p[i]).collect()
        };
        let (a, b) = (mean(&rest(from_above(&gpu, &glowing, 256, 2))), mean(&rest(from_above(&gpu, &lamp, 256, 2))));
        // The upper side of the sheet glows as well: nothing above it sends that back.
        assert!((a - b).abs() < 0.03 * b, "roughness {roughness}: {a} nits of the glow, {b} of the area light");
    }
}

/// A flame of two centimetres lights the floor evenly at a few samples a pixel.
#[test]
fn a_small_flame_gives_no_noise() {
    let Some(gpu) = gpu_or_skip() else { return };
    let floor = MaterialDef { base_color: [0.7, 0.7, 0.7, 1.0], roughness: 1.0, ..Default::default() };
    let meshes = vec![block("floor", 1, [-3.0, -3.0, -0.1], [3.0, 3.0, 0.0]), block("glow", 2, [-0.01, -0.01, 0.5], [0.01, 0.01, 0.54])];
    let s = scene(meshes, vec![("floor", floor), ("glow", black(50_000.0))]);
    let p = from_above(&gpu, &s, 16, 2);
    // Neighbours along a row far from the flame.
    let row: Vec<f64> = (4..44).map(|x| f64::from(super::super::luminance(p[6 * 48 + x]))).collect();
    let rough = row.windows(2).map(|w| (w[1] - w[0]).abs() / w[0].max(1e-9)).sum::<f64>() / 39.0;
    assert!(row.iter().all(|l| *l > 0.0) && rough < 0.25, "neighbours differ by {:.0} %", rough * 100.0);
}

fn lamp(owner: u32, at: [f64; 3], lumens: f64) -> SceneLight {
    SceneLight {
        id: ArchId(owner),
        kind: LightKind::Point,
        position: Vec3::new(at[0], at[1], at[2]),
        direction: Vec3::new(0.0, 0.0, -1.0),
        intensity: lumens / (4.0 * PI),
        color: [1.0; 3],
        cos_inner: -1.0,
        cos_outer: -1.0,
        owner: Some(ArchId(owner)),
        ..Default::default()
    }
}

/// The light of a lamp whose model is shut comes out of it; other models, and a shade that is open, stop it.
#[test]
fn a_lamp_shut_in_its_model_gives_light() {
    let Some(gpu) = gpu_or_skip() else { return };
    let probe = [[[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]];
    let at = [0.0, 0.0, 1.0];
    let free = {
        let mut s = scene(vec![block("wall", 1, [5.0, 5.0, 0.0], [5.1, 5.1, 0.1])], vec![]);
        s.lights = vec![lamp(7, at, 900.0)];
        lux(&gpu, &s, &probe, 16, 0)[0]
    };
    assert!((free - 900.0 / (4.0 * PI) / 2.0 / 2f64.sqrt()).abs() < 0.1, "{free}");
    let body = |material: &str, id: u32| block(material, id, [-0.1, -0.1, 0.9], [0.1, 0.1, 1.1]);
    let with = |meshes: Vec<Mesh>| {
        let mut s = scene(meshes, vec![("sym:lamp:0", black(0.0))]);
        s.lights = vec![lamp(7, at, 900.0)];
        lux(&gpu, &s, &probe, 16, 0)[0]
    };
    let own = with(vec![body("sym:lamp:0", 7)]);
    assert!((own - free).abs() < 0.01 * free, "{own} lx out of the shut lamp, {free} without it");
    assert!(with(vec![body("sym:lamp:0", 8)]) < 1e-6, "the model of another lamp is no way out");
    // A wall beside the lamp is not the lamp's, however near.
    assert!(with(vec![body("sym:lamp:0", 7), block("wall", 7, [0.12, -1.0, 0.0], [0.14, 1.0, 2.0])]) < 1e-6);
    // An open shade: a box without its lower face throws its shadow sideways.
    let mut open = body("sym:lamp:0", 7);
    let below = |g: &[u32]| g.iter().all(|i| open.positions[*i as usize][2] < 0.91);
    let kept: Vec<u32> = open.indices.chunks_exact(3).filter(|g| !below(g)).flatten().copied().collect();
    assert!(kept.len() < open.indices.len());
    open.indices = kept.into();
    assert!(with(vec![open]) < 1e-6, "past the edge of an open shade it is dark");
}

/// The bulb of a lamp is shut, its shade is not: only the bulb lets the light pass.
#[test]
fn shells_end_where_a_model_is_open() {
    let faces = |m: &Mesh| -> Vec<[[f64; 3]; 3]> {
        let at = |i: u32| m.positions[i as usize].map(f64::from);
        let less = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        m.indices.chunks_exact(3).map(|g| [at(g[0]), less(at(g[1]), at(g[0])), less(at(g[2]), at(g[0]))]).collect()
    };
    let bulb = faces(&block("b", 1, [-0.03; 3], [0.03; 3]));
    let shell = shell_of([0.0; 3], &bulb);
    assert!(shell > 0.04 && shell < 0.06, "{shell}");
    let mut shade = faces(&block("s", 1, [-0.2; 3], [0.2; 3]));
    shade.retain(|t| t[1][2] != 0.0 || t[2][2] != 0.0);
    assert_eq!(shell_of([0.0; 3], &shade), 0.0, "open above and below");
    let both: Vec<_> = bulb.iter().chain(&shade).copied().collect();
    assert_eq!(shell_of([0.0; 3], &both), shell);
    let globe = faces(&block("g", 1, [-0.2; 3], [0.2; 3]));
    let nested: Vec<_> = bulb.iter().chain(&globe).copied().collect();
    assert!(shell_of([0.0; 3], &nested) > 0.3, "a bulb in a globe");
    assert_eq!(shell_of([0.0; 3], &[]), 0.0);
}

#[test]
fn a_closed_body_is_told_from_a_sheet() {
    assert!(is_closed(&block("b", 1, [0.0; 3], [1.0; 3])));
    assert!(!is_closed(&sheet("s", 1, [0.0; 2], [1.0; 2], 0.0)));
    let mut inside_out = block("b", 1, [0.0; 3], [1.0; 3]);
    inside_out.indices.chunks_exact_mut(3).for_each(|g| g.swap(1, 2));
    assert!(!is_closed(&inside_out));
}

#[test]
fn the_glow_of_a_lamp_follows_its_switch() {
    let of = |lights: Vec<SceneLight>, off: Vec<ArchId>| {
        let mut s = scene(vec![block("sym:lamp:0", 7, [0.0; 3], [0.1; 3])], vec![("sym:lamp:0", black(300.0))]);
        (s.lights, s.lamps_off) = (lights, off);
        build_gpu_scene(&s, false, None)
    };
    // On: its light stands for what the glow gives off.
    let on = of(vec![lamp(7, [0.05, 0.05, 0.3], 500.0)], vec![]);
    assert_eq!((on.materials[0].emission, on.materials[0].flags), ([300.0; 3], MAT_EMIT_CAMERA_ONLY));
    assert_eq!(on.lights.len(), 1);
    let off = of(vec![], vec![ArchId(7)]);
    assert_eq!((off.materials[0].emission, off.lights.len()), ([0.0; 3], 0));
    // A model that has no light of its own lights the scene by its glow.
    let bare = of(vec![], vec![]);
    assert_eq!((bare.materials[0].flags, bare.lights.len(), bare.lights[0].kind), (MAT_GLOW, 1, LIGHT_GLOW));
    assert!((f64::from(bare.lights[0].length) - 300.0 * 0.06).abs() < 1e-3 && bare.has_lamps());
    assert_eq!(bare.lights[0].ies_h, 12);
    assert!(!on.has_lamps() && LENS_NITS > 0.0);
}

fn frosted() -> MaterialDef {
    MaterialDef {
        base_color: [1.0; 4],
        roughness: 0.8,
        see_through: true,
        ext: MaterialExt { transmission: 1.0, thin: true, ..Default::default() },
        ..Default::default()
    }
}

/// Close behind frosted glass a glowing surface shines through it as an area light of its size does, also in a
/// drawing far from the origin.
#[test]
fn what_glows_close_behind_frosted_glass_shines_through_it() {
    let Some(gpu) = gpu_or_skip() else { return };
    for x in [0.0f64, 150.0] {
        let at = x as f32;
        let glass = || sheet("sym:vase:0", 2, [at - 1.0, -1.0], [at + 1.0, 1.0], 0.5);
        let glowing = scene(
            vec![glass(), sheet("glow", 1, [at - 0.02, -0.02], [at + 0.02, 0.02], 0.4)],
            vec![("sym:vase:0", frosted()), ("glow", black(90_000.0))],
        );
        let mut lamp = scene(vec![glass()], vec![("sym:vase:0", frosted())]);
        lamp.lights.push(SceneLight {
            id: ArchId(9),
            kind: LightKind::Area,
            position: Vec3::new(x, 0.0, 0.4),
            direction: Vec3::new(0.0, 0.0, 1.0),
            intensity: 90_000.0 * 0.0016,
            color: [1.0; 3],
            size: [0.04, 0.04],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ..Default::default()
        });
        for bounces in [0, 3] {
            let [a, b] = [&glowing, &lamp].map(|s| mean(&from_above_at(&gpu, s, 256, bounces, x)));
            assert!(b > 1.0 && (a - b).abs() < 0.05 * b, "{x} m off, {bounces} bounces: {a} nits of the glow, {b} of the area light");
        }
    }
}

/// Metal lets no light through whatever share a material names, where its picture says it is metal too.
#[test]
fn metal_is_never_see_through() {
    let metal = |metallic: f32| {
        let mut s = scene(vec![sheet("sym:vase:0", 2, [-1.0, -1.0], [1.0, 1.0], 0.5)], vec![("sym:vase:0", MaterialDef { metallic, ..frosted() })]);
        s.materials.insert("sym:vase:1".into(), MaterialDef { roughness: 0.1, metallic, ..frosted() });
        s
    };
    for full in [false, true] {
        let of = |metallic: f32| {
            let mut s = metal(metallic);
            s.meshes.push(sheet("sym:vase:1", 2, [-1.0, -1.0], [1.0, 1.0], 0.7));
            let mut g = build_gpu_scene(&s, false, None);
            let names = material_names(&s, false);
            let opts = PathOptions { materials_full: full, ..Default::default() };
            apply_material_ext(&mut g, &s, &names, &opts);
            [0, 1].map(|i| (g.materials[i].transmission, g.materials[i].flags & (MAT_GLASS | MAT_FROSTED | MAT_TRANS)))
        };
        assert_eq!(of(1.0), [(0.0, 0); 2], "all metal, full materials {full}");
        let half = of(0.25);
        assert!(half.iter().all(|(share, flags)| (share - 0.75).abs() < 1e-6 && *flags != 0), "{half:?}");
    }
    let Some(gpu) = gpu_or_skip() else { return };
    // Metal where x is below the middle, glass above it, over a glowing sheet.
    for roughness in [0.0, 0.8] {
        let mut rgba = Vec::new();
        for _ in 0..16 {
            for x in 0..16 {
                rgba.extend(if x < 8 { [255, 255, 255, 255] } else { [255, 255, 0, 255] });
            }
        }
        let def = MaterialDef { metallic: 1.0, roughness, metallic_texture: Some("metal".into()), ..frosted() };
        let mut s = scene(
            vec![sheet("glow", 1, [-3.0, -3.0], [3.0, 3.0], 0.0), sheet("sym:vase:0", 2, [-3.0, -3.0], [3.0, 3.0], 0.5)],
            vec![("glow", black(1000.0)), ("sym:vase:0", def)],
        );
        s.textures.insert("metal".into(), ImageRgba::new(16, 16, rgba));
        let p = from_above(&gpu, &s, 64, 4);
        let side = |from: usize| mean(&(0..48 * 48).filter(|i| (from..from + 16).contains(&(i % 48))).map(|i| p[i]).collect::<Vec<_>>());
        let (one, other) = (side(2), side(30));
        let (metal, glass) = (one.min(other), one.max(other));
        assert!(glass > 500.0 && metal < 0.02 * glass, "roughness {roughness}: {metal} nits of the metal, {glass} of the glass");
    }
}

/// A lamp whose light stands above its frosted globe: the bulb in the globe shines through it as that of a lamp without a
/// light of its own does, and gives the room no light beside the lamp's.
#[test]
fn the_bulb_of_a_lit_lamp_shines_through_its_frosted_globe() {
    let Some(gpu) = gpu_or_skip() else { return };
    let lit = |bulb: f32, light: bool, off: bool| {
        let globe = block("sym:lamp:1", 7, [-0.5, -0.5, 0.0], [0.5, 0.5, 1.0]);
        let mut s = scene(
            vec![block("sym:lamp:0", 7, [-0.2, -0.2, 0.3], [0.2, 0.2, 0.7]), globe],
            vec![("sym:lamp:0", black(bulb)), ("sym:lamp:1", frosted())],
        );
        s.lights = if light { vec![lamp(7, [0.9, 0.0, 0.5], 60.0)] } else { vec![] };
        s.lamps_off = if off { vec![ArchId(7)] } else { vec![] };
        s
    };
    let middle = |s: &Scene3d| {
        let p = from_above(&gpu, s, 256, 6);
        mean(&(0..48 * 48).filter(|i| (21..27).contains(&(i % 48)) && (21..27).contains(&(i / 48))).map(|i| p[i]).collect::<Vec<_>>())
    };
    let (bare, off) = (middle(&lit(1000.0, false, false)), middle(&lit(1000.0, false, true)));
    let (on, dark_bulb) = (middle(&lit(1000.0, true, false)), middle(&lit(0.0, true, false)));
    assert!(bare > 50.0 && off < 1e-6, "{bare} nits of the globe, {off} switched off");
    assert!((on - dark_bulb - bare).abs() < 0.05 * bare, "{on} nits with a light of its own, {dark_bulb} of that light alone, {bare} of the bulb");
    let probe = [[[1.5, 0.3, 0.2], [0.0, 0.0, 1.0]]];
    let [a, b] = [1000.0, 0.0].map(|bulb| lux(&gpu, &lit(bulb, true, false), &probe, 2048, 4)[0]);
    assert!(b > 0.1 && (a - b).abs() < 0.03 * b, "{a} lx beside the lamp, {b} of its light alone");
}

/// The glass of a model lets its share of the light through, seen and as light.
#[test]
fn the_glass_of_a_model_is_seen_through() {
    let Some(gpu) = gpu_or_skip() else { return };
    let glass = |share: f32, roughness: f32, thin: bool| MaterialDef {
        base_color: [1.0; 4],
        roughness,
        see_through: true,
        ext: MaterialExt { transmission: share, thin, thickness: if thin { 0.0 } else { 0.1 }, ..Default::default() },
        ..Default::default()
    };
    let seen = |pane: Option<MaterialDef>| {
        let mut s = scene(vec![sheet("glow", 1, [-3.0, -3.0], [3.0, 3.0], 0.0)], vec![("glow", black(1000.0))]);
        if let Some(def) = pane {
            s.materials.insert("sym:vase:0".into(), def);
            s.meshes.push(sheet("sym:vase:0", 2, [-3.0, -3.0], [3.0, 3.0], 0.5));
        }
        mean(&from_above(&gpu, &s, 256, 4)) / 1000.0
    };
    assert!((seen(None) - 1.0).abs() < 1e-3);
    let clear = seen(Some(glass(1.0, 0.0, true)));
    // One sheet: about 4 % is mirrored, of which some comes back from below.
    assert!(clear > 0.94 && clear < 1.01, "{clear}");
    // What a half-clear sheet does not pass is white paint, lit from below only: nothing of it is seen but
    // what passes.
    let half = seen(Some(glass(0.5, 0.0, true)));
    assert!(half > 0.44 && half < 0.56, "{half}");
    let frosted = seen(Some(glass(0.8, 0.9, true)));
    assert!(frosted > 0.5 && frosted < 1.0, "{frosted}");
    // Light through it: a lamp above a clear pane.
    let under = |pane: Option<MaterialDef>| {
        let mut s = scene(vec![block("wall", 1, [5.0, 5.0, 0.0], [5.1, 5.1, 0.1])], vec![]);
        if let Some(def) = pane {
            s.materials.insert("sym:vase:0".into(), def);
            s.meshes.push(sheet("sym:vase:0", 2, [-1.0, -1.0], [1.0, 1.0], 0.5));
        }
        s.lights = vec![SceneLight { owner: None, ..lamp(3, [0.0, 0.0, 1.5], 900.0) }];
        lux(&gpu, &s, &[[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]], 16, 0)[0]
    };
    let share = under(Some(glass(0.55, 0.0, true))) / under(None);
    assert!((share - 0.53).abs() < 0.02, "{share}");
}
