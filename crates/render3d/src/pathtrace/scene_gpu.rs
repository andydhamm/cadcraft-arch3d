//! The scene as the path tracer's GPU buffers (phase 11): a flattened BVH over every triangle
//! (fixture housings included, so lenses can be seen), one material per mesh, the lights and the
//! IES tables. The structs are the byte layouts of `shaders/pt/common.wgsl` (std430, 16-byte
//! aligned, sizes checked by the tests); change both together.
//!
//! The BVH: nodes in depth-first order. An inner node (`count == 0`) has its left child right
//! after it (`index + 1`) and its right child at `left_or_first`; a leaf (`count > 0`) covers
//! `tris[left_or_first .. left_or_first + count]`. Leaves hold at most [`MAX_LEAF_TRIS`]
//! triangles; the tree is a binned SAH split ([`SAH_BINS`] bins along the widest centroid axis).
//!
//! Copies: geometry several placed objects share ([`cadcraft_arch3d::copies`]) is held once, in its own
//! space, with a subtree of its own. In the scene's tree each copy is one leaf (`count` =
//! [`NODE_COPY`], `left_or_first` = its number from 1), and `copy_record` keeps its place in the last
//! nodes of the buffer. A scene without copies has the plain tree.
//!
//! Here: the layouts, [`luminance_rgb`], [`material_for`] and [`material_for_scene`] (phase 14: a
//! mesh's `MaterialDef`), [`build_gpu_scene`] (the triangles in
//! scene order, one material per mesh, the lights and their IES tables, the SAH tree) and
//! [`GpuScene::trace_cpu`], the CPU traversal the WGSL must agree with.

use super::Furnace;
use super::maps::{MapPlan, RECORD_FLOATS};
use crate::faults::{no_piece, thousands, too_big};
use crate::pipeline::material_pbr;
use crate::types::{Mesh, Scene3d};
use bytemuck::{Pod, Zeroable};
use cadcraft_arch3d::copies::{Copies, Place, off_by};
use cadcraft_arch3d::light::{LightKind, SceneLight};
use std::collections::BTreeMap;

/// Most triangles a leaf holds, and the bins of the SAH split.
pub const MAX_LEAF_TRIS: u32 = 4;
pub const SAH_BINS: usize = 16;
/// `GpuNode::count` of a leaf that is a copy (`pt/copies.wgsl` `COPY`).
pub const NODE_COPY: u32 = 1 << 31;
/// Nodes one copy's record takes.
const RECORD_NODES: usize = 4;
/// Most triangles the path tracer takes (a bigger scene is refused, not truncated).
pub const MAX_GPU_TRIANGLES: usize = 8_000_000;

/// `GpuMaterial::flags`.
pub const MAT_GLASS: u32 = 1;
/// Emits only toward the camera (a lit fixture lens: its light is the fixture's, not a second one).
pub const MAT_EMIT_CAMERA_ONLY: u32 = 2;
/// A fixture housing: never in a shadow ray's way (as in the raster maps and the CPU illuminance).
pub const MAT_NO_SHADOW: u32 = 4;
/// Thin-walled transmission: the surface is a shell, with no refraction offset [p22].
pub const MAT_THIN: u32 = 16;
/// The material has a coat, sheen or anisotropy lobe (`pt/bsdf_ext.wgsl`) [p22].
pub const MAT_EXT: u32 = 32;
/// Rough or thin transmission (`pt/bsdf_trans.wgsl`) [p22].
pub const MAT_TRANS: u32 = 64;

/// The material's base colour image has holes (`pt/maps.wgsl` `cut_out`).
pub const MAT_CUTOUT: u32 = 128;
/// The material gives off light and is in the table of [`LIGHT_GLOW`].
pub const MAT_GLOW: u32 = 256;
/// A lamp's own model, shut around its light: near the light its faces let that pass ([`super::glow`]).
pub const MAT_LAMP: u32 = 512;
/// [`MAT_TRANS`] of a model or a transparent material, which needs no [`PHOTO_MATERIALS`].
pub const MAT_FROSTED: u32 = 1024;
/// The [`MAT_GLASS`] of a window or door: a slab whose faces are parallel.
pub const MAT_PANE: u32 = 2048;

/// `GpuFrame::photo[0]` flags [p22]: which photographic features the kernel runs.
pub const PHOTO_PANINI: u32 = 1;
pub const PHOTO_DOF: u32 = 2;
pub const PHOTO_EDGES: u32 = 4;
pub const PHOTO_MATERIALS: u32 = 8;
pub const PHOTO_VARIATION: u32 = 16;
pub const PHOTO_SUN_DISC: u32 = 32;
pub const PHOTO_CLAMP: u32 = 64;
pub const PHOTO_ADAPTIVE: u32 = 128;
pub const PHOTO_SHIFT: u32 = 256;
/// A picture stands behind the scene: the accumulator has a part for the share of it that arrives.
pub const PHOTO_PICTURE: u32 = 1024;
/// The camera is in a room and sees the open air darker by `photo_f[3]`: the accumulator has a part for
/// what that takes, after the picture's.
pub const PHOTO_WINDOWS: u32 = 2048;
/// The triangle is single-sided (front-facing only; the normal points outward).
pub const TRI_SINGLE_SIDED: u32 = 8;

/// `GpuLight::kind`.
pub const LIGHT_POINT: u32 = 0;
pub const LIGHT_SPOT: u32 = 1;
pub const LIGHT_AREA: u32 = 2;
/// One straight segment of a strip light: `position` = start, `axis` = unit along, `length`,
/// `direction` = the emitting normal, `rgb` = candela per metre × colour / luminance.
pub const LIGHT_STRIP: u32 = 3;

/// Every glowing surface ([`super::glow`]): `length` = luminance times area of all, `ies_offset` and `ies_h`
/// = where their table begins in the aux buffer and its triangles. Always the last light.
pub const LIGHT_GLOW: u32 = 4;

/// `GpuFrame::flags`.
pub const FRAME_SUN: u32 = 1;
pub const FRAME_SKY: u32 = 2;
pub const FRAME_FURNACE: u32 = 4;
pub const FRAME_GROUND: u32 = 8;
/// The environment map light is present [p19-env-path].
pub const FRAME_ENV: u32 = 16;
/// The moon is a directional light [p19-sky].
pub const FRAME_MOON: u32 = 32;
/// The seeing-in clip box is active [p19-seeing-in-render].
pub const FRAME_CLIP: u32 = 64;
/// The sun casts no shadows [p19-sun].
pub const FRAME_SUN_NO_SHADOW: u32 = 128;
/// Normal maps are sampled [p19-normal-maps-render].
pub const FRAME_NORMAL_MAPS: u32 = 256;
/// Surfaces are treated as Lambertian [p19-exposure].
pub const FRAME_LAMBERT: u32 = 512;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuNode {
    pub min: [f32; 3],
    pub left_or_first: u32,
    pub max: [f32; 3],
    pub count: u32,
}

/// A triangle as `v0` and the edges `e1 = v1 − v0`, `e2 = v2 − v0`, with its geometric normal
/// `n` (unit, `e1 × e2`), its mesh's material and the mesh's object id.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuTri {
    pub v0: [f32; 3],
    pub material: u32,
    pub e1: [f32; 3],
    pub object: u32,
    pub e2: [f32; 3],
    pub flags: u32,
    pub n: [f32; 3],
    pub _pad: u32,
}

/// Linear albedo, metalness, roughness (perceptual, `α = roughness²`), emission (nits, RGB),
/// index of refraction and transmission (glass), [`MAT_GLASS`] / [`MAT_EMIT_CAMERA_ONLY`] /
/// [`MAT_NO_SHADOW`] flags.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuMaterial {
    pub albedo: [f32; 3],
    pub metallic: f32,
    pub emission: [f32; 3],
    pub roughness: f32,
    pub ior: f32,
    pub transmission: f32,
    pub flags: u32,
    pub _pad: u32,
    /// Clear coat strength and roughness, anisotropy and its rotation [p22].
    pub coat: f32,
    pub coat_roughness: f32,
    pub aniso: f32,
    pub aniso_rot: f32,
    /// Sheen colour and roughness [p22].
    pub sheen: [f32; 3],
    pub sheen_roughness: f32,
    /// Shell thickness (m), edge rounding radius (m), variation scale (m) and amount [p22].
    pub thickness: f32,
    pub edge_radius: f32,
    pub var_scale: f32,
    pub var_amount: f32,
}

/// A light: `rgb` is intensity (cd) × colour / luminance(colour) (luminance = candela); an area
/// light's `rgb` is its radiance (nits) × colour / luminance(colour), `axis` its width direction;
/// `ies_offset`, `ies_v`, `ies_h` locate its IES table in the `ies` buffer (`ies_v == 0`: none):
/// `ies_v` vertical angles, then `ies_h` horizontal angles, then `ies_h × ies_v` candela,
/// horizontal-major, already scaled to the fixture.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuLight {
    pub position: [f32; 3],
    pub kind: u32,
    pub direction: [f32; 3],
    pub cos_inner: f32,
    pub rgb: [f32; 3],
    pub cos_outer: f32,
    pub axis: [f32; 3],
    pub width: f32,
    pub length: f32,
    pub ies_offset: u32,
    pub ies_v: u32,
    pub ies_h: u32,
}

/// One frame's uniform (`frame` in the WGSL).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuFrame {
    /// Clip → world, column-major (pixel centres map through NDC).
    pub inv_view_proj: [[f32; 4]; 4],
    pub eye: [f32; 4],
    pub size: [u32; 2],
    /// Index of the first sample this pass adds (the sample count so far).
    pub sample_base: u32,
    pub seed: u32,
    pub bounces: u32,
    pub light_count: u32,
    /// Any combination of [`FRAME_SUN`], [`FRAME_SKY`], [`FRAME_FURNACE`],
    /// [`FRAME_GROUND`], [`FRAME_ENV`], [`FRAME_MOON`], [`FRAME_CLIP`],
    /// [`FRAME_SUN_NO_SHADOW`], [`FRAME_NORMAL_MAPS`] and [`FRAME_LAMBERT`].
    pub flags: u32,
    /// Samples per pixel this pass adds.
    pub spp_this_pass: u32,
    /// Toward the sun (unit, w unused), and its illuminance as RGB lux (w unused).
    pub sun_dir: [f32; 4],
    pub sun_rgb: [f32; 4],
    /// The sky's radiance overhead and at the horizon (nits, RGB).
    pub sky_zenith: [f32; 4],
    pub sky_horizon: [f32; 4],
    /// Furnace: albedo, emission, environment radiance, unused.
    pub furnace: [f32; 4],
    pub probe_count: u32,
    pub _pad: [u32; 3],
    /// Environment map in the aux (`ies`) buffer: texel offset, width, height and flags
    /// (1 present, 2 visible) [p19-env-path].
    pub env: [u32; 4],
    /// Marginal CDF offset and conditional CDF offset, two unused [p19-env-path].
    pub env_aux: [u32; 4],
    /// Environment parameters: x is the total weight [p19-env-path].
    pub env_params: [f32; 4],
    /// Toward the moon (unit, w unused) [p19-sky].
    pub moon_dir: [f32; 4],
    /// Moon illuminance in lux (RGB, w unused) [p19-sky].
    pub moon_rgb: [f32; 4],
    /// Seeing-in clip box, min corner [p19-seeing-in-render].
    pub clip_min: [f32; 4],
    /// Seeing-in clip box, max corner [p19-seeing-in-render].
    pub clip_max: [f32; 4],
    /// Camera forward (xyz, unit) and near-clip distance in metres (w) [p19-seeing-in-render].
    pub view: [f32; 4],
    /// Normal maps in the aux buffer: texel offset, map edge, map count; then the place of the
    /// materials' image records in the aux buffer + 1 (0 without images) [p19-normal-maps-render].
    pub tex: [u32; 4],
    /// Tone-curve code: x is 1 ACES (p19-exposure adds 2 Hable, 3 none).
    pub look: [u32; 4],
    /// [p22] x = `PHOTO_*` flags; y = the edge table's offset in the aux buffer; z = triangles in
    /// the edge table; w = the offset of the exits in the aux buffer (under [`PHOTO_WINDOWS`]).
    pub photo: [u32; 4],
    /// [p22] Panini compression, shift, aperture radius (m), focus distance (m).
    pub lens: [f32; 4],
    /// [p22] Tan half horizontal fov, tan half vertical fov, how far below the level line the sky goes on
    /// (the sine of the angle), 0.
    pub lens2: [f32; 4],
    /// [p22] The camera's right, up and forward unit vectors (w unused).
    pub cam_right: [f32; 4],
    pub cam_up: [f32; 4],
    pub cam_fwd: [f32; 4],
    /// [p22] Edge radius override or -1, sun disc cos half angle, clamp limit in nits, the share of
    /// the open air's radiance a camera in a room does not see.
    pub photo_f: [f32; 4],
}

/// One irradiance probe: a point and the unit normal of the surface it lies on.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuProbe {
    pub point: [f32; 3],
    pub _a: f32,
    pub normal: [f32; 3],
    pub _b: f32,
}

/// The scene as buffers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuScene {
    pub nodes: Vec<GpuNode>,
    pub tris: Vec<GpuTri>,
    pub materials: Vec<GpuMaterial>,
    pub lights: Vec<GpuLight>,
    /// The aux buffer: the IES tables, then the mapped triangles' UVs, then the finish normal maps'
    /// texels, then one image record per material ([`super::maps::MaterialMaps::record`]).
    pub ies: Vec<f32>,
    /// Where the normal maps are in `ies`, as `GpuFrame::tex`: texel offset, map edge, map count, and
    /// the place of the image records + 1. All zero without normal maps and images.
    pub tex: [u32; 4],
    /// The triangles of each shared geometry, after the scene's own.
    pub shared: Vec<std::ops::Range<usize>>,
    /// The copies in order of their numbers: the place in `shared` of their geometry and the rows of
    /// the map from its space to the scene.
    pub copies: Vec<(usize, [[f32; 4]; 3])>,
    /// The triangles held for each mesh of the scene, for the words of an error.
    pub kept: Vec<usize>,
}

/// `rgb / luminance(rgb)`, or white for a black or non-finite colour.
pub fn luminance_rgb(rgb: [f64; 3]) -> [f32; 3] {
    let y = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    if !y.is_finite() || y <= 1e-9 {
        return [1.0; 3];
    }
    [(rgb[0] / y) as f32, (rgb[1] / y) as f32, (rgb[2] / y) as f32]
}

/// The refractive index and the tint of each of the two faces of an opening's pane. The pane is one
/// solid that stands for clear double glazing: seen straight on it passes 0.80 of the light and
/// mirrors 0.14, as four faces of real glass do.
const GLAZING_IOR: f32 = 1.756;
const GLAZING_TINT: [f32; 3] = [0.961, 0.967, 0.963];
/// The tint of a face of a single sheet (index 1.5): 0.89 passes.
const SHEET_TINT: [f32; 3] = [0.98, 0.984, 0.981];

/// The material of an arch3d mesh material name: albedo, metalness and roughness from
/// `pipeline::material_pbr`; glass (`alpha < 1`) is clear and gets [`MAT_GLASS`], a face's tint as
/// its albedo and the index of double glazing in an opening, else of one sheet; `light-lens-lit` emits [`LENS_NITS`] with
/// [`MAT_EMIT_CAMERA_ONLY`] ([`lens_emission`] says what a fixture's own does); every `light-…` material gets [`MAT_NO_SHADOW`]; `mirror…` is
/// metallic 1, roughness 0.02, albedo 0.95. Everything else IOR 1.5, no emission.
pub fn material_for(material: &str) -> GpuMaterial {
    let name = material.to_ascii_lowercase();
    // An opening's meshes are `<window|door>-<part>` (arch3d openings.rs): each is its part's
    // material, so window glass lets the sun through.
    // Shutters and window boxes are read by their whole name: their part (`shutter-…`, `box`)
    // names no opening part, and a shutter would otherwise take the door's brown.
    let part = if name.contains("-shutter") || name.starts_with("window-box") {
        &name[..]
    } else {
        name.strip_prefix("window-").or_else(|| name.strip_prefix("door-")).filter(|p| !p.is_empty()).unwrap_or(&name)
    };
    let (mut albedo, metallic, roughness, alpha) = material_pbr(part);
    // The mean of the finish's texture; the kernel puts the texture in its place.
    if let Some(finish) = crate::textures::finish_of(part) {
        albedo = finish_mean_linear(finish);
    }
    let mut m = GpuMaterial { albedo, metallic, roughness, ior: 1.5, ..Default::default() };
    if alpha < 1.0 {
        // Double glazing in an opening, one sheet anywhere else.
        let (tint, ior) = if part.len() < name.len() { (GLAZING_TINT, GLAZING_IOR) } else { (SHEET_TINT, 1.5) };
        m = GpuMaterial { albedo: tint, transmission: 1.0, ior, flags: MAT_GLASS, ..m };
    }
    if name.starts_with("light-") {
        m.flags |= MAT_NO_SHADOW;
    }
    if name == "light-lens-lit" {
        m.flags |= MAT_EMIT_CAMERA_ONLY;
        m.emission = [LENS_NITS; 3];
    }
    if name.starts_with("mirror") {
        m.albedo = [0.95; 3];
        m.metallic = 1.0;
        m.roughness = 0.02;
    }
    m
}

/// The material of a mesh of `material` in `scene`. A key of [`Scene3d::materials`] is its
/// `MaterialDef`: base colour (which already carries a paint's tint), metalness and roughness times
/// the means of their images when it has valid ones, IOR 1.5, opaque, no flags. Every other name is
/// [`material_for`]. One that lets light through ([`MaterialDef::see_through`]) is glass of its colour.
/// The kernel puts the images themselves in place of the means where it holds
/// them ([`super::maps`]).
pub fn material_for_scene(scene: &Scene3d, material: &str) -> GpuMaterial {
    let Some(def) = scene.materials.get(material) else { return material_for(material) };
    let (mut albedo, mut metallic, mut roughness, _) = crate::pipeline::material_def_pbr(def);
    if let Some(mean) = def.texture.as_deref().and_then(|key| crate::textures::mean_of(scene, key)) {
        albedo = [albedo[0] * mean[0], albedo[1] * mean[1], albedo[2] * mean[2]];
    }
    if let Some(mean) = def.roughness_texture.as_deref().and_then(|key| crate::textures::mean_value(scene, key, 1)) {
        roughness *= mean;
    }
    if let Some(mean) = def.metallic_texture.as_deref().and_then(|key| crate::textures::mean_value(scene, key, 2)) {
        metallic *= mean;
    }
    let mut emission = super::glow::emission_of(def);
    if let Some(mean) = def.emission_texture.as_deref().and_then(|key| crate::textures::mean_of(scene, key)) {
        emission = [0, 1, 2].map(|c| emission[c] * mean[c]);
    }
    let mut m = GpuMaterial { albedo, metallic, roughness, emission, ior: 1.5, ..Default::default() };
    if def.see_through {
        see_through(&mut m, &def.ext);
    }
    m
}

/// Rougher than this what is behind a see-through surface is no longer told apart: light passes scattered.
const CLEAR_ROUGHNESS: f32 = 0.3;

/// The share below which a surface is opaque: less than a step of a picture's metalness.
const LEAST_CLEAR: f32 = 1.0 / 255.0;

/// Let the share `ext.transmission` of the light through what of `m` is no metal: smooth glass, or frosted.
fn see_through(m: &mut GpuMaterial, ext: &cadcraft_arch3d::MaterialExt) {
    let share = ext.transmission * (1.0 - m.metallic.clamp(0.0, 1.0));
    if !(share >= LEAST_CLEAR) {
        return;
    }
    m.transmission = share.min(1.0);
    m.ior = ext.ior;
    m.thickness = ext.thickness;
    m.flags |= if m.roughness <= CLEAR_ROUGHNESS { MAT_GLASS } else { MAT_TRANS | MAT_FROSTED };
    if ext.thin {
        m.flags |= MAT_THIN;
    }
}

/// The mean linear colour of a finish texture, computed once per finish: one finish at a
/// time, so the first material of a kind does not pay for every finish's texture.
fn finish_mean_linear(finish: cadcraft_doc::arch::Finish) -> [f32; 3] {
    use cadcraft_doc::arch::Finish;
    static MEANS: std::sync::OnceLock<std::sync::Mutex<Vec<Option<[f32; 3]>>>> = std::sync::OnceLock::new();
    let Some(i) = Finish::ALL.iter().position(|f| *f == finish) else { return [0.75; 3] };
    let mut means =
        MEANS.get_or_init(|| std::sync::Mutex::new(vec![None; Finish::ALL.len()])).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *means[i].get_or_insert_with(|| cadcraft_arch3d::texture::mean_linear(&cadcraft_arch3d::texture::texture(finish)))
}

/// Radiance of a lit lens (nits), seen directly, where no light of the scene is its own.
pub const LENS_NITS: f32 = 20_000.0;

/// The lumens `light` gives off.
fn lumens_of(light: &SceneLight) -> f64 {
    use std::f64::consts::PI;
    if let Some(profile) = &light.ies {
        // The table's candela over the sphere, in bands of one degree by ten.
        let band = |v: f64| {
            let round: f64 = (0..36).map(|h| cadcraft_arch::ies::candela_at(profile, v, f64::from(h) * 10.0)).sum();
            round / 36.0 * 2.0 * PI * v.to_radians().sin() * 1f64.to_radians()
        };
        return (0..180).map(|v| band(f64::from(v) + 0.5)).sum();
    }
    match light.kind {
        LightKind::Point => light.intensity * 4.0 * PI,
        LightKind::Spot => light.intensity * 2.0 * PI * (1.0 - light.cos_inner),
        LightKind::Area => light.intensity * PI,
        LightKind::Strip => light.strip.iter().flat_map(|s| s.iter()).map(|s| s.intensity * PI).sum(),
    }
}

/// The faces of `mesh` in square metres: what turns toward `aim`, or all of them without one.
fn lit_area(mesh: &Mesh, aim: Option<[f64; 3]>) -> f64 {
    let area = |g: &[u32]| {
        let at = |k: usize| g.get(k).and_then(|&i| corner(mesh.positions.get(i as usize)));
        let Some(t) = at(0).zip(at(1)).zip(at(2)).and_then(|((a, b), c)| gpu_tri([a, b, c], 0, 0, 0)) else { return 0.0 };
        let (a, b) = (t.e1.map(f64::from), t.e2.map(f64::from));
        let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let size = 0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        let turned = aim.map_or(1.0, |d| (0..3).map(|k| f64::from(t.n[k]) * d[k]).sum::<f64>().max(0.0));
        size * turned
    };
    mesh.indices.chunks_exact(3).map(area).sum()
}

/// What the lit lens of every fixture gives off (nits), by the fixture's id: its light's lumens spread evenly
/// over the faces it shines from, in its light's colour.
fn lens_emission(scene: &Scene3d) -> BTreeMap<u32, [f32; 3]> {
    let mut emission = BTreeMap::new();
    for light in scene.lights.iter().filter(|l| l.owner.is_none()) {
        let aim = match light.kind {
            LightKind::Point => None,
            _ => Some([light.direction.x, light.direction.y, light.direction.z]),
        };
        let lenses = || scene.meshes.iter().filter(|m| m.object == light.id && is_lit_lens(&m.material));
        let mut area: f64 = lenses().map(|m| lit_area(m, aim)).sum();
        if area <= 0.0 {
            area = lenses().map(|m| lit_area(m, None)).sum();
        }
        let nits = lumens_of(light) / (std::f64::consts::PI * area);
        if nits.is_finite() && nits >= 0.0 {
            emission.insert(light.id.0, luminance_rgb(light.color).map(|c| c * nits as f32));
        }
    }
    emission
}

/// Whether `material` is the glass of an opening.
fn is_glazing(material: &str) -> bool {
    let name = material.to_ascii_lowercase();
    name.starts_with("window-") || name.starts_with("door-")
}

fn is_lit_lens(material: &str) -> bool {
    material.eq_ignore_ascii_case("light-lens-lit")
}

/// Make every material in `scene` a pure Lambert (albedo `a`, metallic 0, roughness 1, ior 1,
/// no transmission), keeping emission only on light lenses (the [`MAT_EMIT_CAMERA_ONLY`] flag).
/// Called after [`build_gpu_scene`] when the `lambert` render parameter is set, so the path
/// tracer treats every surface as a diffuse reflector of the given albedo.
pub fn apply_lambert(scene: &mut GpuScene, albedo: f32) {
    scene.lights.retain(|l| l.kind != LIGHT_GLOW);
    for m in scene.materials.iter_mut() {
        m.albedo = [albedo, albedo, albedo];
        m.metallic = 0.0;
        m.roughness = 1.0;
        m.ior = 1.0;
        m.transmission = 0.0;
        m.flags &= !(MAT_THIN | MAT_EXT | MAT_TRANS | MAT_FROSTED | MAT_GLOW);
        m.coat = 0.0;
        m.coat_roughness = 0.0;
        m.aniso = 0.0;
        m.aniso_rot = 0.0;
        m.sheen = [0.0; 3];
        m.sheen_roughness = 0.0;
        m.thickness = 0.0;
        m.edge_radius = 0.0;
        m.var_scale = 0.0;
        m.var_amount = 0.0;
        if m.flags & MAT_EMIT_CAMERA_ONLY == 0 {
            m.emission = [0.0, 0.0, 0.0];
        }
    }
}

/// The material name of every entry of [`GpuScene::materials`] [`build_gpu_scene`] builds for
/// `scene` and `ground`: one per mesh, then `ground`, then the horizon's.
pub fn material_names(scene: &Scene3d, ground: bool) -> Vec<String> {
    let mut names: Vec<String> = scene.meshes.iter().map(|m| m.material.clone()).collect();
    if ground {
        names.push("ground".into());
    }
    if let Some(h) = &scene.horizon {
        names.push(h.material.clone());
    }
    names
}

/// Append `exits` to the aux buffer, for `leaves_at` in the kernel: how many there are, then a corner, the direction
/// out, and for each of the two sides from the corner the vector whose product with a place on the face is how far along
/// it lies, 0 to 1. Returns where they begin.
pub fn push_exits(gpu: &mut GpuScene, exits: &[cadcraft_arch3d::exits::Exit]) -> u32 {
    use cadcraft_geom::Vec3;
    let vec = |[x, y, z]: [f64; 3]| Vec3::new(x, y, z);
    let at = gpu.ies.len() as u32;
    gpu.ies.push(exits.len() as f32);
    for e in exits {
        let (along, up) = (vec(e.along), vec(e.up));
        let out = along.cross(up);
        let size = out.dot(out).max(f64::MIN_POSITIVE);
        for v in [vec(e.corner), out, up.cross(out) * (1.0 / size), out.cross(along) * (1.0 / size)] {
            gpu.ies.extend([v.x as f32, v.y as f32, v.z as f32]);
        }
    }
    at
}

/// Fill the extension fields of `gpu`'s materials (`names[i]` is material `i`'s name, see
/// [`material_names`]) from [`cadcraft_arch3d::material_ext::resolve`].
/// `edge_radius` is always set; the layered model only under
/// `opts.materials_full`; the variation only under `opts.variation`, and not for a definition with a
/// texture. Sets nothing for a furnace.
pub fn apply_material_ext(gpu: &mut GpuScene, scene: &Scene3d, names: &[String], opts: &super::PathOptions) {
    if opts.furnace.is_some() {
        return;
    }
    for (m, name) in gpu.materials.iter_mut().zip(names) {
        let e = cadcraft_arch3d::material_ext::resolve(scene, name);
        m.edge_radius = e.edge_radius.filter(|r| r.is_finite() && *r >= 0.0).unwrap_or(cadcraft_doc::arch::DEFAULT_EDGE_RADIUS as f32);
        if opts.materials_full {
            m.coat = e.clearcoat;
            m.coat_roughness = e.clearcoat_roughness;
            m.aniso = e.anisotropy;
            m.aniso_rot = e.anisotropy_rotation;
            m.sheen = e.sheen;
            m.sheen_roughness = e.sheen_roughness;
            m.thickness = e.thickness;
            m.ior = if m.flags & MAT_GLASS != 0 { m.ior } else { e.ior };
            if m.flags & MAT_GLASS != 0 {
                // Clear glass is what `material_for` says.
                continue;
            }
            if let Some(v) = e.metallic {
                m.metallic = v;
            }
            if let Some(v) = e.roughness {
                m.roughness = v;
            }
            // What a see-through definition lets pass is said by `see_through`.
            let layered = scene.materials.get(name.as_str()).is_none_or(|d| !d.see_through);
            if layered && (e.thin || (e.transmission > 0.0 && m.roughness > 0.02)) {
                m.transmission = e.transmission;
                m.flags |= MAT_TRANS;
            }
            if e.thin {
                m.flags |= MAT_THIN;
            }
            if e.clearcoat > 0.0 || e.anisotropy > 0.0 || e.sheen.iter().any(|c| *c > 0.0) {
                m.flags |= MAT_EXT;
            }
        }
        // A picture has its own variation.
        if opts.variation && scene.materials.get(name.as_str()).is_none_or(|d| d.texture.is_none()) {
            m.var_scale = e.variation_scale;
            m.var_amount = e.variation_amount;
        }
    }
}

/// The frame's `PHOTO_*` flags the material options need.
pub fn material_photo_flags(opts: &super::PathOptions) -> u32 {
    let mut f = 0;
    if opts.materials_full {
        f |= PHOTO_MATERIALS;
    }
    if opts.variation {
        f |= PHOTO_VARIATION;
    }
    f
}

/// The object id of the ground quad (`shadow::GROUND_OBJECT`).
const GROUND_OBJECT: u32 = u32::MAX;
/// Half the side of the ground square (m), centred on the origin.
const GROUND_HALF_SIDE: f32 = 100.0;
/// Deepest tree the traversal stack allows; a node at this depth is a leaf whatever it holds.
const MAX_BVH_DEPTH: u32 = 64;

/// Whether a device of `limits` takes the triangles of `scene`: `kept` says how many are held for each
/// mesh ([`Blocks::kept`]). An error in words when it does not.
fn fits(scene: &Scene3d, kept: &[usize], limits: &wgpu::Limits) -> Result<(), String> {
    let triangles = kept.iter().sum::<usize>() + scene.horizon.as_ref().map_or(0, Mesh::triangle_count);
    let piece = limits.max_buffer_size.min(u64::from(limits.max_storage_buffer_binding_size));
    let need = triangles as u64 * std::mem::size_of::<GpuTri>() as u64;
    let why = if triangles > MAX_GPU_TRIANGLES {
        format!("it has {} triangles and the path tracer takes at most {}", thousands(triangles), thousands(MAX_GPU_TRIANGLES))
    } else if need > piece {
        no_piece("triangles", need, piece)
    } else {
        return Ok(());
    };
    Err(too_big(scene, &why, |i, _| kept.get(i).copied().unwrap_or(0)))
}

impl GpuScene {
    /// Whether the kernel needs what `HAS_LAMPS` compiles in: a glowing surface, or a lamp shut in its model.
    pub fn has_lamps(&self) -> bool {
        self.lights.last().is_some_and(|l| l.kind == LIGHT_GLOW) || self.materials.iter().any(|m| m.flags & MAT_LAMP != 0)
    }

    /// Whether a device of `limits` takes the buffers as they are, built for `scene`; an error in words
    /// when it does not.
    pub fn fits(&self, scene: &Scene3d, limits: &wgpu::Limits) -> Result<(), String> {
        let piece = limits.max_buffer_size.min(u64::from(limits.max_storage_buffer_binding_size));
        let sizes = [
            ("tree", std::mem::size_of_val(&self.nodes[..])),
            ("triangles", std::mem::size_of_val(&self.tris[..])),
            ("materials", std::mem::size_of_val(&self.materials[..])),
            ("picture coordinates", std::mem::size_of_val(&self.ies[..])),
        ];
        match sizes.into_iter().find(|(_, bytes)| *bytes as u64 > piece) {
            Some((what, bytes)) => Err(too_big(scene, &no_piece(what, bytes as u64, piece), |i, _| self.kept.get(i).copied().unwrap_or(0))),
            None => Ok(()),
        }
    }
}

/// Build the buffers for `scene` (its meshes, lights and `ground`, a 200 m square at z = 0 with
/// the `ground` material when asked). Lights: every `scene.lights` entry ([`GpuLight`] as above,
/// IES tables packed in light order, a table shared by several lights once). `furnace`: every
/// material diffuse with its albedo and emission, no lights. Triangles with a non-finite corner,
/// an index out of range or a zero area are skipped. The tree is empty (no nodes) for a scene without
/// triangles.
pub fn build_gpu_scene(scene: &Scene3d, ground: bool, furnace: Option<Furnace>) -> GpuScene {
    build_with(scene, ground, furnace, &MapPlan::default(), &Copies::default())
}

/// [`build_fitting`] for a device without limits.
pub fn build_with(scene: &Scene3d, ground: bool, furnace: Option<Furnace>, plan: &MapPlan, copies: &Copies) -> GpuScene {
    // Without limits there is no scene that does not fit.
    build(scene, ground, furnace, plan, copies, None).unwrap_or_default()
}

/// [`build_gpu_scene`] with the geometry of `copies` held once, for a scene whose material images are the
/// layers of `plan`: their triangles carry UVs and each material a record of its layers. `tex[3]` is 0
/// when the UVs do not fit the aux buffer; the scene then has no images. An error in words for a scene a
/// device of `limits` does not take, before its triangles are made.
pub fn build_fitting(
    scene: &Scene3d,
    ground: bool,
    furnace: Option<Furnace>,
    plan: &MapPlan,
    copies: &Copies,
    limits: &wgpu::Limits,
) -> Result<GpuScene, String> {
    build(scene, ground, furnace, plan, copies, Some(limits))
}

fn build(
    scene: &Scene3d,
    ground: bool,
    furnace: Option<Furnace>,
    plan: &MapPlan,
    copies: &Copies,
    limits: Option<&wgpu::Limits>,
) -> Result<GpuScene, String> {
    // One look-up per material name (a texture's mean is not cheap); the result is the same.
    let mut by_name: BTreeMap<&str, GpuMaterial> = BTreeMap::new();
    let mut materials: Vec<GpuMaterial> =
        scene.meshes.iter().map(|m| *by_name.entry(m.material.as_str()).or_insert_with(|| material_for_scene(scene, &m.material))).collect();
    for (m, _) in materials.iter_mut().zip(&scene.meshes).filter(|(m, mesh)| m.flags & MAT_GLASS != 0 && is_glazing(&mesh.material)) {
        m.flags |= MAT_PANE;
    }
    let lenses = lens_emission(scene);
    for (m, mesh) in materials.iter_mut().zip(&scene.meshes).filter(|(_, mesh)| is_lit_lens(&mesh.material)) {
        m.emission = lenses.get(&mesh.object.0).copied().unwrap_or(m.emission);
    }
    if ground {
        materials.push(material_for_scene(scene, "ground"));
    }
    if let Some(h) = &scene.horizon {
        // The horizon plane has the site's ground material; it is after the ground quad.
        // It is single-sided: a ray from below misses it.
        let mut m = material_for_scene(scene, &h.material);
        m.flags |= TRI_SINGLE_SIDED;
        materials.push(m);
    }
    if let Some(f) = furnace {
        materials.iter_mut().for_each(|m| *m = furnace_material(f));
    }
    // The normal-mapped meshes: the map each takes (a layer of the maps below) and its UV tile. A
    // furnace is pure diffuse: no maps.
    let mut maps = NormalMaps::default();
    let mesh_maps: Vec<Option<[f32; 2]>> = drawn(scene, ground)
        .map(|(mi, mesh)| {
            let images = plan.material(&mesh.material);
            if images.is_some_and(|m| m.cutout || m.opacity.is_some()) {
                materials.get_mut(mi)?.flags |= MAT_CUTOUT;
            }
            if let Some(m) = images.filter(|m| m.normal != 0) {
                return Some(m.tile);
            }
            let own = if furnace.is_some() { None } else { mesh_normal_map(scene, &mesh.material) };
            let own = own.and_then(|(key, tile)| Some((maps.layer_of(scene, &key)?, tile)));
            if let Some((layer, _)) = own {
                materials.get_mut(mi)?._pad = layer + 1;
            }
            own.map(|(_, tile)| tile).or(images.map(|m| m.tile))
        })
        .collect();
    let (mut lights, mut ies) = if furnace.is_some() { (Vec::new(), Vec::new()) } else { pack_lights(&scene.lights) };
    if furnace.is_none() {
        super::glow::mark(scene, &mut materials);
        super::glow::open_shut_lamps(scene, &mut materials, &mut lights);
    }
    let mut uvs: Vec<f32> = Vec::new();
    let blocks = Blocks::of(copies, &materials, &mesh_maps);
    let kept = blocks.kept(scene, copies);
    if let Some(limits) = limits {
        fits(scene, &kept, limits)?;
    }
    let own = |i: usize| copies.of_mesh(i).is_none();
    let Some(mut tris) = collect_triangles(scene, ground, &materials, &mesh_maps, &mut uvs, own) else {
        return Err("the scene has too many parts".into());
    };
    let mut shared: Vec<Vec<GpuTri>> = blocks.list.iter().map(|b| b.triangles(copies, &mut uvs)).collect();
    // Append the UVs and the texels after the IES tables; a table that would not fit the 32-bit
    // offsets (or the cap) is left out, and the maps with it.
    let mut tex = [0u32; 4];
    let texel_words = maps.texels.len();
    let records: Vec<f32> = if plan.is_empty() { Vec::new() } else { image_records(scene, ground, materials.len(), plan) };
    let total = [uvs.len(), texel_words, records.len()].iter().try_fold(ies.len(), |n, k| n.checked_add(*k));
    match total {
        Some(total) if !(maps.texels.is_empty() && records.is_empty()) && total <= MAX_AUX_FLOATS => {
            let base = ies.len() as u32;
            for t in tris.iter_mut().chain(shared.iter_mut().flatten()).filter(|t| t._pad != 0) {
                t._pad += base;
            }
            let texel_offset = base + uvs.len() as u32;
            ies.extend_from_slice(&uvs);
            ies.extend(maps.texels.iter().map(|w| f32::from_bits(*w)));
            if maps.count > 0 {
                tex = [texel_offset, NORMAL_MAP_EDGE, maps.count, 0];
            }
            if !records.is_empty() {
                tex[3] = ies.len() as u32 + 1;
                ies.extend_from_slice(&records);
            }
        }
        _ => {
            for t in tris.iter_mut().chain(shared.iter_mut().flatten()) {
                t._pad = 0;
            }
            for m in materials.iter_mut() {
                m._pad = 0;
                m.flags &= !MAT_CUTOUT;
            }
        }
    }
    let placed = blocks.place(scene, copies);
    let Forest { nodes, tris, shared } = plant(&tris, &shared, &placed);
    let copies = placed.iter().map(|p| (p.block, p.place.rows())).collect();
    let mut gpu = GpuScene { nodes, tris, materials, lights, ies, tex, shared, copies, kept };
    if furnace.is_none() {
        super::glow::add_light(scene, &mut gpu);
    }
    Ok(gpu)
}

/// The meshes that carry a material of their own, each with its material's index: the scene's in
/// order, then the horizon plane, past the ground quad.
fn drawn(scene: &Scene3d, ground: bool) -> impl Iterator<Item = (usize, &Mesh)> {
    let horizon = scene.meshes.len() + usize::from(ground);
    scene.meshes.iter().enumerate().chain(scene.horizon.iter().map(move |h| (horizon, h)))
}

/// One image record per material, at the material's index; zeros for the ground.
fn image_records(scene: &Scene3d, ground: bool, materials: usize, plan: &MapPlan) -> Vec<f32> {
    let mut records = vec![0.0; materials * RECORD_FLOATS];
    for (at, mesh) in drawn(scene, ground) {
        let record = records.chunks_exact_mut(RECORD_FLOATS).nth(at);
        if let (Some(record), Some(m)) = (record, plan.material(&mesh.material)) {
            record.copy_from_slice(&m.record());
        }
    }
    records
}

/// Edge of every normal map in the aux buffer (texels), `GpuFrame::tex.y`.
pub const NORMAL_MAP_EDGE: u32 = cadcraft_arch3d::texture::TEXTURE_SIZE;
/// Most normal maps one still carries (each is 256 KiB in the aux buffer); a mesh past them is flat.
pub const MAX_PT_NORMAL_MAPS: u32 = 16;
/// Most floats the aux buffer takes (128 MiB, the default storage binding limit); past it the
/// scene's normal maps are dropped.
const MAX_AUX_FLOATS: usize = 1 << 25;

/// The normal map a mesh of `material` shows and its UV tile (metres per repeat for face-aligned
/// UVs, `[1, 1]` when the mesh's UVs are texture coordinates): a `MaterialDef`'s `normal_texture`
/// when it has an image (or is a built-in finish map), else the finish map of a finish with
/// relief. The key names the map (`finish:<name>:normal` or a scene texture key).
fn mesh_normal_map(scene: &Scene3d, material: &str) -> Option<(String, [f32; 2])> {
    if let Some(def) = scene.materials.get(material) {
        let key = def.normal_texture.as_deref()?;
        crate::textures::normal_layer_of_key(scene, key)?;
        let tile = [
            if def.tile[0].is_finite() && def.tile[0] > 0.0 { def.tile[0] } else { 1.0 },
            if def.tile[1].is_finite() && def.tile[1] > 0.0 { def.tile[1] } else { 1.0 },
        ];
        return Some((key.to_string(), tile));
    }
    let f = crate::textures::finish_of(material).filter(|f| crate::textures::has_relief(*f))?;
    Some((format!("finish:{}:normal", f.name()), [1.0, 1.0]))
}

/// The distinct normal maps of a scene, as the RGBA8 texels packed one per word (the aux buffer
/// bitcasts them), in the order their first mesh asks for them.
#[derive(Default)]
struct NormalMaps {
    keys: BTreeMap<String, u32>,
    texels: Vec<u32>,
    count: u32,
}

impl NormalMaps {
    /// The index of map `key`, adding its texels the first time; `None` past [`MAX_PT_NORMAL_MAPS`]
    /// or when the map has no image.
    fn layer_of(&mut self, scene: &Scene3d, key: &str) -> Option<u32> {
        if let Some(l) = self.keys.get(key) {
            return Some(*l);
        }
        if self.count >= MAX_PT_NORMAL_MAPS {
            return None;
        }
        let rgba = match key.strip_suffix(":normal").and_then(|s| s.strip_prefix("finish:")).and_then(cadcraft_doc::arch::Finish::parse) {
            Some(f) => cadcraft_arch3d::texture::normal_map(f).rgba,
            None => crate::textures::resample(scene.textures.get(key).filter(|i| i.is_valid())?),
        };
        let words = (NORMAL_MAP_EDGE * NORMAL_MAP_EDGE) as usize;
        if rgba.len() != words * 4 {
            return None;
        }
        self.texels.extend(rgba.as_chunks::<4>().0.iter().map(|px| u32::from_le_bytes(*px)));
        let layer = self.count;
        self.count += 1;
        self.keys.insert(key.to_string(), layer);
        Some(layer)
    }
}

/// The furnace's material: diffuse, `albedo`, emitting `emission` nits, nothing else.
fn furnace_material(f: Furnace) -> GpuMaterial {
    GpuMaterial { albedo: [f.albedo; 3], emission: [f.emission; 3], roughness: 1.0, ior: 1.0, ..Default::default() }
}

fn corner(p: Option<&[f32; 3]>) -> Option<[f32; 3]> {
    p.copied().filter(|c| c.iter().all(|v| v.is_finite()))
}

/// One triangle of `v0`, `v1`, `v2` for material index `material`; `None` when the edges are not
/// finite or the triangle has no area.
fn gpu_tri(v: [[f32; 3]; 3], material: u32, object: u32, flags: u32) -> Option<GpuTri> {
    let e1 = [v[1][0] - v[0][0], v[1][1] - v[0][1], v[1][2] - v[0][2]];
    let e2 = [v[2][0] - v[0][0], v[2][1] - v[0][1], v[2][2] - v[0][2]];
    let (a, b) = (e1.map(f64::from), e2.map(f64::from));
    let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let len = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return None;
    }
    let n = [(c[0] / len) as f32, (c[1] / len) as f32, (c[2] / len) as f32];
    Some(GpuTri { v0: v[0], material, e1, object, e2, flags, n, _pad: 0 })
}

/// Every valid triangle of the meshes `own` picks, in scene order, then the ground. `None` past 2^32 meshes.
///
/// `mesh_maps[i]` is the UV tile of mesh `i` of [`drawn`] when it takes an image: its triangles then get
/// their three corner UVs (divided by the tile) appended to `uvs`, and `_pad` = their float index
/// in `uvs` + 1 (0 = none; the caller adds the table's offset in the aux buffer).
fn collect_triangles(
    scene: &Scene3d,
    ground: bool,
    materials: &[GpuMaterial],
    mesh_maps: &[Option<[f32; 2]>],
    uvs: &mut Vec<f32>,
    own: impl Fn(usize) -> bool,
) -> Option<Vec<GpuTri>> {
    let mut tris: Vec<GpuTri> = Vec::new();
    for (mi, mesh) in scene.meshes.iter().enumerate().filter(|(i, _)| own(*i)) {
        let material = u32::try_from(mi).ok()?;
        let flags = materials.get(mi).map_or(0, |m| m.flags);
        let tile = mesh_maps.get(mi).copied().flatten();
        let look = Look { material, object: mesh.object.0, flags };
        push_mesh(&mut tris, (&mesh.positions, &mesh.uvs, &mesh.indices), look, tile.map(|t| (&mut *uvs, t)));
    }
    if ground {
        let material = u32::try_from(scene.meshes.len()).ok()?;
        let flags = materials.get(scene.meshes.len()).map_or(0, |m| m.flags);
        let h = GROUND_HALF_SIDE;
        let quad = [[-h, -h, 0.0], [h, -h, 0.0], [h, h, 0.0], [-h, h, 0.0]];
        for ids in [[0, 1, 2], [0, 2, 3]] {
            tris.extend(gpu_tri(ids.map(|i| quad[i]), material, GROUND_OBJECT, flags));
        }
    }
    if let Some(h) = &scene.horizon {
        let at = scene.meshes.len() + usize::from(ground);
        let material = u32::try_from(at).ok()?;
        let flags = materials.get(at).map_or(0, |m| m.flags);
        let tile = mesh_maps.last().copied().flatten();
        let look = Look { material, object: h.object.0, flags };
        push_mesh(&mut tris, (&h.positions, &h.uvs, &h.indices), look, tile.map(|t| (&mut *uvs, t)));
    }
    Some(tris)
}

/// What every triangle of a mesh carries.
#[derive(Clone, Copy)]
struct Look {
    material: u32,
    object: u32,
    flags: u32,
}

/// Append a mesh's (its corners, UVs and indices) valid triangles.
/// With `uv` (the table and the mesh's tile) each triangle whose corners all have finite UVs
/// appends them and records where in its `_pad`.
fn push_mesh(tris: &mut Vec<GpuTri>, mesh: (&[[f32; 3]], &[[f32; 2]], &[u32]), look: Look, mut uv: Option<(&mut Vec<f32>, [f32; 2])>) {
    let (positions, uvs, indices) = mesh;
    for g in indices.chunks_exact(3) {
        let at = |k: usize| g.get(k).and_then(|&i| corner(positions.get(i as usize)));
        let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) else { continue };
        let Some(mut tri) = gpu_tri([a, b, c], look.material, look.object, look.flags) else { continue };
        if let Some((table, tile)) = uv.as_mut() {
            let corner_uv = |k: usize| g.get(k).and_then(|&i| uvs.get(i as usize)).copied().filter(|t| t.iter().all(|v| v.is_finite()));
            // A triangle whose corners do not all carry a finite UV takes no UVs at all, and so does
            // one whose divided floats are still not finite (a hostile tile): the kernel would read a
            // NaN coordinate and perturb the normal with it.
            let mapped = match (corner_uv(0), corner_uv(1), corner_uv(2)) {
                (Some(p), Some(q), Some(r)) => {
                    let w = [p, q, r].iter().flat_map(|t| [t[0] / tile[0], t[1] / tile[1]]).collect::<Vec<f32>>();
                    w.iter().all(|v| v.is_finite()).then_some(w)
                }
                _ => None,
            };
            if let (Some(w), Ok(at)) = (mapped, u32::try_from(table.len() + 1)) {
                table.extend(w);
                tri._pad = at;
            }
        }
        tris.push(tri);
    }
}

/// The lights in order and the IES floats they index.
fn pack_lights(lights: &[SceneLight]) -> (Vec<GpuLight>, Vec<f32>) {
    let mut ies: Vec<f32> = Vec::new();
    // (profile address, offset) of the tables already packed: lights sharing a profile share it.
    let mut packed: Vec<(usize, u32)> = Vec::new();
    let mut out = Vec::with_capacity(lights.len());
    for light in lights {
        if light.kind == LightKind::Strip {
            out.extend(strip_gpu_lights(light));
            continue;
        }
        let mut g = gpu_light(light);
        if let Some(profile) = &light.ies {
            let key = std::sync::Arc::as_ptr(profile) as usize;
            let known = packed.iter().find(|(k, _)| *k == key).map(|&(_, off)| off);
            let offset = known.or_else(|| {
                let off = pack_ies(&profile.vertical, &profile.horizontal, &profile.candela, &mut ies)?;
                packed.push((key, off));
                Some(off)
            });
            if let Some(offset) = offset {
                g.ies_offset = offset;
                g.ies_v = profile.vertical.len() as u32;
                g.ies_h = profile.horizontal.len() as u32;
            }
        }
        out.push(g);
    }
    (out, ies)
}

/// Append a table's vertical angles, horizontal angles and candela (horizontal-major) to `ies`;
/// the offset it starts at. `None` (nothing appended) for an empty, mismatched or non-finite table.
fn pack_ies(vertical: &[f64], horizontal: &[f64], candela: &[f64], ies: &mut Vec<f32>) -> Option<u32> {
    let (v, h) = (vertical.len(), horizontal.len());
    let all = || vertical.iter().chain(horizontal).chain(candela);
    if v == 0 || h == 0 || candela.len() != v.checked_mul(h)? || !all().all(|x| x.is_finite()) {
        return None;
    }
    let offset = u32::try_from(ies.len()).ok()?;
    u32::try_from(ies.len() + v + h + candela.len()).ok()?;
    ies.extend(all().map(|&x| x as f32));
    Some(offset)
}

/// The lights of a strip, one [`LIGHT_STRIP`] per straight segment ([`crate::lights::strip_runs`]);
/// empty for a strip without samples. `rgb` is the segment's candela per metre × colour /
/// luminance(colour), so `li = rgb × length × cos / d²` is lux on a surface facing the piece.
fn strip_gpu_lights(l: &SceneLight) -> Vec<GpuLight> {
    let colour = luminance_rgb(l.color);
    let f = |v: cadcraft_geom::Vec3| [v.x as f32, v.y as f32, v.z as f32];
    crate::lights::strip_runs(l)
        .iter()
        .filter_map(|r| {
            let along = r.end - r.start;
            let length = along.len();
            if !length.is_finite() || length <= 0.0 {
                return None;
            }
            let normal = r.normal;
            let clear = if normal.len() > 1e-6 { normal * (1.0 / normal.len()) * 0.007 } else { normal };
            // The 6 mm deep strip housing leaves a 6 mm half-width; moving the sampled line 7 mm
            // clear of the centreline keeps the 2 mm shader offset outside the housing.
            let (position, direction, axis) = (f(r.start + clear), f(normal), f(along * (1.0 / length)));
            // A run whose sample carries a non-finite coordinate, normal or intensity would reach
            // the kernel as NaN or infinity and poison every pixel it lights, so it is left out.
            if !(position.iter().chain(direction.iter()).chain(axis.iter()).all(|v| v.is_finite()) && r.cd_per_metre.is_finite()) {
                return None;
            }
            Some(GpuLight {
                position,
                kind: LIGHT_STRIP,
                direction,
                rgb: colour.map(|c| (r.cd_per_metre * f64::from(c)) as f32),
                axis,
                length: length as f32,
                ..Default::default()
            })
        })
        .collect()
}

/// One light without its IES table. A point or spot light's `rgb` is `intensity` × colour /
/// luminance(colour) (cd); an area light's is its radiance, `intensity / (width × length)` nits.
fn gpu_light(l: &SceneLight) -> GpuLight {
    let kind = match l.kind {
        LightKind::Point => LIGHT_POINT,
        LightKind::Spot => LIGHT_SPOT,
        LightKind::Area => LIGHT_AREA,
        // A strip becomes one light per segment (`strip_gpu_lights`); this arm is not reached.
        LightKind::Strip => LIGHT_STRIP,
    };
    let scale = if kind == LIGHT_AREA {
        let area = l.size[0] * l.size[1];
        if area > 0.0 && area.is_finite() { l.intensity / area } else { 0.0 }
    } else {
        l.intensity
    };
    let colour = luminance_rgb(l.color);
    let f = |v: cadcraft_geom::Vec3| [v.x as f32, v.y as f32, v.z as f32];
    GpuLight {
        position: f(l.position),
        kind,
        direction: f(l.direction),
        cos_inner: l.cos_inner as f32,
        rgb: colour.map(|c| (scale * f64::from(c)) as f32),
        cos_outer: l.cos_outer as f32,
        axis: f(l.axis),
        width: l.size[0] as f32,
        length: l.size[1] as f32,
        ..Default::default()
    }
}

/// A triangle's box and centroid, for the tree builder.
#[derive(Clone, Copy)]
struct Prim {
    min: [f32; 3],
    max: [f32; 3],
    centre: [f32; 3],
}

/// The corners of a triangle as the traversal computes them.
fn tri_corners(t: &GpuTri) -> [[f32; 3]; 3] {
    [t.v0, [t.v0[0] + t.e1[0], t.v0[1] + t.e1[1], t.v0[2] + t.e1[2]], [t.v0[0] + t.e2[0], t.v0[1] + t.e2[1], t.v0[2] + t.e2[2]]]
}

const EMPTY_BOX: ([f32; 3], [f32; 3]) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);

fn grow(b: &mut ([f32; 3], [f32; 3]), min: [f32; 3], max: [f32; 3]) {
    for k in 0..3 {
        b.0[k] = b.0[k].min(min[k]);
        b.1[k] = b.1[k].max(max[k]);
    }
}

/// Surface area of a box (0 for an empty one).
fn box_area(b: &([f32; 3], [f32; 3])) -> f32 {
    let d = [b.1[0] - b.0[0], b.1[1] - b.0[1], b.1[2] - b.0[2]];
    if d.iter().any(|v| *v < 0.0) {
        return 0.0;
    }
    2.0 * (d[0] * d[1] + d[1] * d[2] + d[2] * d[0])
}

fn prim(min: [f32; 3], max: [f32; 3]) -> Prim {
    Prim { min, max, centre: [0, 1, 2].map(|k| (min[k] + max[k]) * 0.5) }
}

fn tri_prim(t: &GpuTri) -> Prim {
    let mut b = EMPTY_BOX;
    for c in tri_corners(t) {
        grow(&mut b, c, c);
    }
    prim(b.0, b.1)
}

/// A geometry that is held once: a source of [`Copies`], for the copies whose triangles carry the same
/// flags and UV tiles. (Every copy has materials of its own; what a triangle repeats of its material
/// must be equal.)
struct Block {
    source: usize,
    /// The flags and UV tile of each part.
    parts: Vec<(u32, Option<[f32; 2]>)>,
    /// An object id no other triangle has.
    object: u32,
}

/// The blocks of a scene and the block of every copy.
struct Blocks {
    list: Vec<Block>,
    of_copy: Vec<usize>,
}

/// A copy in the scene's tree.
struct PlacedCopy {
    block: usize,
    place: Place,
    /// The first of its materials, one for each part.
    material: u32,
    bounds: Prim,
}

impl Blocks {
    fn of(copies: &Copies, materials: &[GpuMaterial], tiles: &[Option<[f32; 2]>]) -> Blocks {
        let mut list: Vec<Block> = Vec::new();
        let mut of_copy = Vec::with_capacity(copies.copies.len());
        for copy in &copies.copies {
            let part = |i: usize| (materials.get(i).map_or(0, |m| m.flags), tiles.get(i).copied().flatten());
            let parts: Vec<_> = copy.meshes.clone().map(part).collect();
            let known = list.iter().position(|b| b.source == copy.source && b.parts == parts);
            of_copy.push(known.unwrap_or_else(|| {
                // Counted down from the ground's id, past any object of a drawing.
                let object = GROUND_OBJECT - 1 - list.len() as u32;
                list.push(Block { source: copy.source, parts, object });
                list.len() - 1
            }));
        }
        Blocks { list, of_copy }
    }

    /// The triangles held for each mesh of the scene: none for a copy but the first of its block.
    fn kept(&self, scene: &Scene3d, copies: &Copies) -> Vec<usize> {
        let mut seen = vec![false; self.list.len()];
        let mut first = |block: &usize| seen.get_mut(*block).is_none_or(|s| !std::mem::replace(s, true));
        let firsts: Vec<bool> = self.of_copy.iter().map(&mut first).collect();
        let held = |i: usize| copies.of_mesh(i).is_none_or(|(copy, _)| firsts.get(copy).copied().unwrap_or(true));
        scene.meshes.iter().enumerate().map(|(i, m)| if held(i) { m.triangle_count() } else { 0 }).collect()
    }

    fn place(&self, scene: &Scene3d, copies: &Copies) -> Vec<PlacedCopy> {
        let placed = |(copy, block): (&cadcraft_arch3d::copies::Copy, &usize)| {
            let mut b = EMPTY_BOX;
            for p in scene.meshes.get(copy.meshes.clone()).unwrap_or(&[]).iter().flat_map(|m| &m.positions) {
                grow(&mut b, *p, *p);
            }
            // The source stands within this of the scene's own corners; the ray is rounded too.
            let reach = b.0.iter().chain(&b.1).fold(0.0f32, |m, v| m.max(v.abs()));
            let pad = 2.0 * off_by(f64::from(reach)) as f32;
            let bounds = prim(b.0.map(|v| v - pad), b.1.map(|v| v + pad));
            PlacedCopy { block: *block, place: copy.place, material: copy.meshes.start as u32, bounds }
        };
        copies.copies.iter().zip(&self.of_copy).map(placed).collect()
    }
}

impl Block {
    /// Its triangles in its own space, their materials counted from the first part's; their UVs go to
    /// `uvs` as in [`collect_triangles`].
    fn triangles(&self, copies: &Copies, uvs: &mut Vec<f32>) -> Vec<GpuTri> {
        let mut tris = Vec::new();
        let shapes = copies.sources.get(self.source).map_or(&[][..], |s| &s.parts);
        for (material, (shape, (flags, tile))) in (0u32..).zip(shapes.iter().zip(&self.parts)) {
            let look = Look { material, object: self.object, flags: *flags };
            push_mesh(&mut tris, (&shape.positions, &shape.uvs, &shape.indices), look, tile.map(|t| (&mut *uvs, t)));
        }
        tris
    }
}

/// The nodes and triangles of a scene in the order the kernel walks them.
struct Forest {
    nodes: Vec<GpuNode>,
    tris: Vec<GpuTri>,
    /// The triangles of each block in `tris`.
    shared: Vec<std::ops::Range<usize>>,
}

/// Nodes the kernel's stack holds (`STACK_SIZE` in `pt/common.wgsl`).
const KERNEL_STACK: u32 = 64;

/// The tree over the scene's `own` triangles and its `copies`, then a tree for each block of `shared`,
/// then the records of the copies.
fn plant(own: &[GpuTri], shared: &[Vec<GpuTri>], copies: &[PlacedCopy]) -> Forest {
    if copies.is_empty() {
        return grow_forest(own, &[], &[], u32::MAX).0;
    }
    // A walk stands in the scene's tree and in a block's at once: trees too deep for the stack are
    // grown again, halved by count from a lesser depth on.
    let mut from = 24;
    loop {
        let (forest, deepest) = grow_forest(own, shared, copies, from);
        if deepest + 2 <= KERNEL_STACK || from == 0 {
            return forest;
        }
        from /= 2;
    }
}

/// [`plant`] with ranges below depth `halved_from` split in halves; also the deepest walk.
fn grow_forest(own: &[GpuTri], shared: &[Vec<GpuTri>], copies: &[PlacedCopy], halved_from: u32) -> (Forest, u32) {
    let mut prims: Vec<Prim> = own.iter().map(tri_prim).collect();
    prims.extend(copies.iter().map(|c| c.bounds));
    let mut tris: Vec<GpuTri> = Vec::with_capacity(own.len() + shared.iter().map(Vec::len).sum::<usize>());
    let mut nodes = Vec::with_capacity(prims.len() / 2 + 1);
    let top = grow_tree(&prims, own.len(), 0, halved_from, &mut nodes, |i| tris.extend(own.get(i as usize)));
    let mut deepest = 0;
    let mut roots = Vec::with_capacity(shared.len());
    let mut ranges = Vec::with_capacity(shared.len());
    for block in shared {
        let prims: Vec<Prim> = block.iter().map(tri_prim).collect();
        let first = tris.len();
        roots.push(nodes.len() as u32);
        deepest = grow_tree(&prims, prims.len(), first as u32, halved_from, &mut nodes, |i| tris.extend(block.get(i as usize))).max(deepest);
        ranges.push(first..tris.len());
    }
    // The first copy's record is the last: the kernel counts back from the end of the buffer.
    for c in copies.iter().rev() {
        let (root, first) = (roots.get(c.block).copied().unwrap_or(0), ranges.get(c.block).map_or(0, |r| r.start));
        nodes.extend(copy_record(&c.place, first as u32, root, c.material));
    }
    (Forest { nodes, tris, shared: ranges }, top + deepest)
}

/// The record of a copy at `place` (`pt/copies.wgsl`): the map to its geometry's space and back, the
/// geometry's first triangle and the root of its subtree, and what its triangles' materials count from.
fn copy_record(place: &Place, first: u32, root: u32, material: u32) -> [GpuNode; RECORD_NODES] {
    let back = place.inverse().unwrap_or(Place::IDENTITY).rows();
    let to = place.rows();
    let pair =
        |a: [f32; 4], b: [f32; 4]| GpuNode { min: [a[0], a[1], a[2]], left_or_first: a[3].to_bits(), max: [b[0], b[1], b[2]], count: b[3].to_bits() };
    // Below MAX_GPU_TRIANGLES a triangle's number is exact as a float.
    let last = GpuNode { min: [first as f32, 0.0, 0.0], left_or_first: root, max: [0.0; 3], count: material };
    [pair(back[0], back[1]), pair(back[2], to[0]), pair(to[1], to[2]), last]
}

/// Append the tree over `prims` to `nodes`: the first `tris` of them are triangles, the rest copies. Every
/// triangle is given to `keep` when a leaf takes it, and the leaves count them from `first`. The
/// deepest node's depth. Nothing for no prims.
fn grow_tree(prims: &[Prim], tris: usize, first: u32, halved_from: u32, nodes: &mut Vec<GpuNode>, keep: impl FnMut(u32)) -> u32 {
    let mut order: Vec<u32> = (0..prims.len() as u32).collect();
    let mut tree = Tree { prims, tris: tris as u32, halved_from, nodes, taken: first, keep, deepest: 0 };
    if !order.is_empty() {
        tree.range(&mut order, 0);
    }
    tree.deepest
}

/// A tree being built ([`grow_tree`]).
struct Tree<'a, K> {
    prims: &'a [Prim],
    tris: u32,
    halved_from: u32,
    nodes: &'a mut Vec<GpuNode>,
    /// The place of the next triangle a leaf takes.
    taken: u32,
    keep: K,
    deepest: u32,
}

impl<K: FnMut(u32)> Tree<'_, K> {
    /// Append the subtree over `order`.
    fn range(&mut self, order: &mut [u32], depth: u32) {
        let (mut bounds, mut centres) = (EMPTY_BOX, EMPTY_BOX);
        for p in order.iter().filter_map(|&i| self.prims.get(i as usize)) {
            grow(&mut bounds, p.min, p.max);
            grow(&mut centres, p.centre, p.centre);
        }
        self.deepest = self.deepest.max(depth);
        let index = self.nodes.len();
        let n = order.len();
        self.nodes.push(GpuNode { min: bounds.0, max: bounds.1, ..Default::default() });
        let copies = self.prims.len() > self.tris as usize && order.iter().any(|&i| i >= self.tris);
        let leaf = match order {
            [i] if copies => Some((*i - self.tris + 1, NODE_COPY)),
            _ if !copies && (n <= MAX_LEAF_TRIS as usize || depth >= MAX_BVH_DEPTH) => {
                let first = self.taken;
                self.taken += n as u32;
                order.iter().for_each(|&i| (self.keep)(i));
                Some((first, n as u32))
            }
            _ => None,
        };
        if let Some((left_or_first, count)) = leaf {
            if let Some(node) = self.nodes.get_mut(index) {
                (node.left_or_first, node.count) = (left_or_first, count);
            }
            return;
        }
        let area = if depth >= self.halved_from { None } else { Some(box_area(&bounds)) };
        let mid = split_point(self.prims, order, area, &centres);
        let (left, right) = order.split_at_mut(mid);
        self.range(left, depth + 1);
        let right_index = self.nodes.len() as u32;
        if let Some(node) = self.nodes.get_mut(index) {
            node.left_or_first = right_index;
        }
        self.range(right, depth + 1);
    }
}

/// Reorder `order` so `[..mid]` is the left child and return `mid` (always `1..len`): the best
/// binned SAH split on the widest centroid axis when it beats a leaf, else the median (a leaf
/// never holds more than [`MAX_LEAF_TRIS`] unless the depth cap forces it). Always the median without a
/// `node_area`.
fn split_point(prims: &[Prim], order: &mut [u32], node_area: Option<f32>, centres: &([f32; 3], [f32; 3])) -> usize {
    let extent = [centres.1[0] - centres.0[0], centres.1[1] - centres.0[1], centres.1[2] - centres.0[2]];
    let axis = (0..3).fold(0, |best, k| if extent[k] > extent[best] { k } else { best });
    if let Some(bin) = node_area.and_then(|area| best_sah_bin(prims, order, axis, centres.0[axis], extent[axis], area)) {
        let bin_of = |i: &u32| prims.get(*i as usize).map_or(0, |p| bin_index(p.centre[axis], centres.0[axis], extent[axis]));
        let mid = partition(order, |i| bin_of(i) <= bin);
        if mid > 0 && mid < order.len() {
            return mid;
        }
    }
    let mid = order.len() / 2;
    order.select_nth_unstable_by(mid, |a, b| {
        let c = |i: &u32| prims.get(*i as usize).map_or(0.0, |p| p.centre[axis]);
        c(a).total_cmp(&c(b))
    });
    mid
}

fn bin_index(c: f32, lo: f32, extent: f32) -> usize {
    (((c - lo) * (SAH_BINS as f32 / extent)) as usize).min(SAH_BINS - 1)
}

/// In-place partition: the elements satisfying `pred` first; how many there are.
fn partition(order: &mut [u32], pred: impl Fn(&u32) -> bool) -> usize {
    let mut i = 0;
    for j in 0..order.len() {
        if order.get(j).is_some_and(&pred) {
            order.swap(i, j);
            i += 1;
        }
    }
    i
}

/// The bin whose boundary (items in bins `..=bin` go left) gives the cheapest split, if its cost
/// `area(left) · n_left + area(right) · n_right` is below the leaf's `area(node) · n`.
fn best_sah_bin(prims: &[Prim], order: &[u32], axis: usize, lo: f32, extent: f32, node_area: f32) -> Option<usize> {
    if !(extent > 0.0) || !(SAH_BINS as f32 / extent).is_finite() {
        return None;
    }
    let mut bins: [(u32, ([f32; 3], [f32; 3])); SAH_BINS] = [(0, EMPTY_BOX); SAH_BINS];
    for p in order.iter().filter_map(|&i| prims.get(i as usize)) {
        if let Some((count, b)) = bins.get_mut(bin_index(p.centre[axis], lo, extent)) {
            *count += 1;
            grow(b, p.min, p.max);
        }
    }
    // Cost of everything in bins `..=i` going left, from a forward sweep, and of the rest going
    // right, from a backward one.
    let mut left_cost = [f32::INFINITY; SAH_BINS];
    let (mut acc, mut n) = (EMPTY_BOX, 0u32);
    for (i, (count, b)) in bins.iter().enumerate() {
        grow(&mut acc, b.0, b.1);
        n += count;
        left_cost[i] = if n > 0 { box_area(&acc) * n as f32 } else { f32::INFINITY };
    }
    let (mut acc, mut n) = (EMPTY_BOX, 0u32);
    let mut best: Option<(f32, usize)> = None;
    for i in (1..SAH_BINS).rev() {
        let (count, b) = bins[i];
        grow(&mut acc, b.0, b.1);
        n += count;
        let cost = left_cost[i - 1] + if n > 0 { box_area(&acc) * n as f32 } else { f32::INFINITY };
        if cost.is_finite() && best.is_none_or(|(c, _)| cost <= c) {
            best = Some((cost, i - 1));
        }
    }
    best.filter(|(c, _)| *c < node_area * order.len() as f32).map(|(_, i)| i)
}

/// A CPU hit: the distance along the (unit) ray, the triangle's index in `tris` and the number of the
/// copy it was hit in (0: the scene's own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CpuHit {
    pub t: f32,
    pub tri: u32,
    pub copy: u32,
}

/// A ray in the space of the triangles it is tested against.
#[derive(Clone, Copy)]
struct CpuRay {
    origin: [f32; 3],
    dir: [f32; 3],
    inv: [f32; 3],
    /// The copy whose geometry's space it is in, 0 for the scene's.
    copy: u32,
}

impl CpuRay {
    fn new(origin: [f32; 3], dir: [f32; 3], copy: u32) -> Self {
        CpuRay { origin, dir, inv: dir.map(|d| 1.0 / d), copy }
    }

    fn enters(&self, node: &GpuNode, t_far: f32) -> Option<f32> {
        box_entry(node, self.origin, self.dir, self.inv, t_far)
    }
}

/// Hits nearer than this along a ray are the surface the ray starts on.
const TRACE_EPS: f32 = 1e-4;
/// Slack on the barycentric bounds of a hit, so a ray through the seam between two triangles of
/// a closed mesh hits one of them (single-precision rounding would let it through).
const UV_EPS: f32 = 1e-6;
/// The slab test's far distance is scaled up by this, the usual guard against a ray grazing a
/// box face being rounded out of it.
const BOX_SLACK: f32 = 1.000_000_4;
const STACK_SIZE: usize = 128;

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Möller–Trumbore: the distance along `origin + t·dir` to `tri`, if it hits.
/// For single-sided triangles ([`TRI_SINGLE_SIDED`]), only the front face (the side the
/// normal points toward) is hit.
fn tri_distance(tri: &GpuTri, origin: [f32; 3], dir: [f32; 3]) -> Option<f32> {
    if tri.flags & TRI_SINGLE_SIDED != 0 && dot(dir, tri.n) > 0.0 {
        return None;
    }
    let p = cross(dir, tri.e2);
    let det = dot(tri.e1, p);
    if !(det.abs() > 1e-12) {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(origin, tri.v0);
    let u = dot(s, p) * inv;
    if !(-UV_EPS..=1.0 + UV_EPS).contains(&u) {
        return None;
    }
    let q = cross(s, tri.e1);
    let v = dot(dir, q) * inv;
    if !(v >= -UV_EPS) || u + v > 1.0 + UV_EPS {
        return None;
    }
    let t = dot(tri.e2, q) * inv;
    t.is_finite().then_some(t)
}

/// Where the ray enters the node's box (0 when it starts inside) if it meets it before `t_far`.
/// A zero direction component is `±inf` in the reciprocal: the ray is inside that slab or misses.
fn box_entry(node: &GpuNode, origin: [f32; 3], dir: [f32; 3], inv: [f32; 3], t_far: f32) -> Option<f32> {
    let (mut near, mut far) = (0.0f32, t_far);
    for k in 0..3 {
        if dir[k] == 0.0 {
            if origin[k] < node.min[k] || origin[k] > node.max[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((node.min[k] - origin[k]) * inv[k], (node.max[k] - origin[k]) * inv[k]);
        near = near.max(a.min(b));
        far = far.min(a.max(b) * BOX_SLACK);
    }
    (near <= far).then_some(near)
}

impl GpuScene {
    /// The nearest triangle the ray `origin + t·dir` (unit `dir`) hits with `1e-4 < t < t_max`,
    /// walking the BVH exactly as `pt/traverse.wgsl` does (the reference its GPU test compares
    /// with): a stack, the nearer child (by its box's entry distance) first, a slab test with the
    /// reciprocal direction and double-sided Möller–Trumbore. Ties break by the lower triangle
    /// index. A leaf that is a copy is walked with the ray in its geometry's space. `None` for a miss, an empty scene or a hostile ray.
    pub fn trace_cpu(&self, origin: [f32; 3], dir: [f32; 3], t_max: f32) -> Option<CpuHit> {
        let finite = origin.iter().chain(&dir).all(|v| v.is_finite());
        if self.nodes.is_empty() || !finite || !(t_max > TRACE_EPS) || dir.iter().all(|v| *v == 0.0) {
            return None;
        }
        let scene_ray = CpuRay::new(origin, dir, 0);
        let mut ray = scene_ray;
        // The height of the stack at which the copy being walked is done.
        let mut floor = 0;
        let mut best: Option<CpuHit> = None;
        let mut best_t = t_max;
        let mut stack = [(0u32, 0.0f32); STACK_SIZE];
        let root = self.nodes.first().and_then(|n| ray.enters(n, best_t))?;
        stack[0] = (0, root);
        let mut top = 1;
        while top > 0 {
            if ray.copy != 0 && top == floor {
                ray = scene_ray;
            }
            top -= 1;
            let (index, entry) = stack[top];
            let Some(node) = self.nodes.get(index as usize) else { continue };
            if entry > best_t {
                continue;
            }
            if node.count == NODE_COPY {
                let Some((root, inside)) = self.copy_ray(node.left_or_first, origin, dir) else { continue };
                (ray, floor) = (inside, top);
                if let Some(entry) = self.nodes.get(root as usize).and_then(|n| ray.enters(n, best_t)) {
                    stack[top] = (root, entry);
                    top += 1;
                }
                continue;
            }
            if node.count > 0 {
                self.leaf_hit(node, &ray, &mut best, &mut best_t);
                continue;
            }
            let child = |i: u32| self.nodes.get(i as usize).and_then(|n| ray.enters(n, best_t)).map(|e| (i, e));
            let (left, right) = (child(index + 1), child(node.left_or_first));
            // Far child first onto the stack, so the near one pops first.
            let pair = match (left, right) {
                (Some(l), Some(r)) if l.1 <= r.1 => [Some(r), Some(l)],
                (Some(l), Some(r)) => [Some(l), Some(r)],
                (l, r) => [l.or(r), None],
            };
            for entry in pair.into_iter().flatten() {
                if let Some(slot) = stack.get_mut(top) {
                    *slot = entry;
                    top += 1;
                }
            }
        }
        best
    }

    /// The root of copy `k`'s subtree and the ray in its geometry's space, from the copy's record.
    fn copy_ray(&self, k: u32, origin: [f32; 3], dir: [f32; 3]) -> Option<(u32, CpuRay)> {
        let at = self.nodes.len().checked_sub(RECORD_NODES.checked_mul(k as usize)?)?;
        let [a, b, .., last] = self.nodes.get(at..at + RECORD_NODES)? else { return None };
        let rows = [(a.min, a.left_or_first), (a.max, a.count), (b.min, b.left_or_first)];
        let map = |v: [f32; 3], w: f32| rows.map(|(r, o)| r[0] * v[0] + r[1] * v[1] + r[2] * v[2] + f32::from_bits(o) * w);
        Some((last.left_or_first, CpuRay::new(map(origin, 1.0), map(dir, 0.0), k)))
    }

    /// Test a leaf's triangles, keeping the nearest hit in `best` / `best_t`.
    fn leaf_hit(&self, node: &GpuNode, ray: &CpuRay, best: &mut Option<CpuHit>, best_t: &mut f32) {
        let first = node.left_or_first as usize;
        let end = first.saturating_add(node.count as usize).min(self.tris.len());
        for index in first..end {
            let Some(tri) = self.tris.get(index) else { continue };
            let Some(t) = tri_distance(tri, ray.origin, ray.dir) else { continue };
            let tied = t == *best_t && best.is_some_and(|b| (index as u32) < b.tri);
            if t > TRACE_EPS && (t < *best_t || tied) {
                *best_t = t;
                *best = Some(CpuHit { t, tri: index as u32, copy: ray.copy });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_match_the_wgsl() {
        assert_eq!(std::mem::size_of::<GpuNode>(), 32);
        assert_eq!(std::mem::size_of::<GpuTri>(), 64);
        assert_eq!(std::mem::size_of::<GpuMaterial>(), 96);
        assert_eq!(std::mem::size_of::<GpuLight>(), 80);
        assert_eq!(std::mem::size_of::<GpuFrame>(), 480);
        assert_eq!(std::mem::size_of::<GpuProbe>(), 32);
    }

    #[test]
    fn gpu_frame_and_material_sizes_match_wgsl() {
        // The Frame and Material structs of common.wgsl, field by field (vec4 = 16 bytes).
        assert_eq!(std::mem::size_of::<GpuFrame>(), 480);
        assert_eq!(std::mem::offset_of!(GpuFrame, photo), 368);
        assert_eq!(std::mem::offset_of!(GpuFrame, lens), 384);
        assert_eq!(std::mem::offset_of!(GpuFrame, lens2), 400);
        assert_eq!(std::mem::offset_of!(GpuFrame, cam_right), 416);
        assert_eq!(std::mem::offset_of!(GpuFrame, cam_up), 432);
        assert_eq!(std::mem::offset_of!(GpuFrame, cam_fwd), 448);
        assert_eq!(std::mem::offset_of!(GpuFrame, photo_f), 464);
        assert_eq!(std::mem::size_of::<GpuMaterial>(), 96);
        assert_eq!(std::mem::offset_of!(GpuMaterial, coat), 48);
        assert_eq!(std::mem::offset_of!(GpuMaterial, sheen), 64);
        assert_eq!(std::mem::offset_of!(GpuMaterial, sheen_roughness), 76);
        assert_eq!(std::mem::offset_of!(GpuMaterial, thickness), 80);
        assert_eq!(std::mem::offset_of!(GpuMaterial, var_amount), 92);
        // The WGSL declares the same fields in the same order, and the same constants.
        let common = super::super::shaders::COMMON_WGSL;
        let tail = [
            "look: vec4<u32>",
            "photo: vec4<u32>",
            "lens: vec4<f32>",
            "lens2: vec4<f32>",
            "cam_right: vec4<f32>",
            "cam_up: vec4<f32>",
            "cam_fwd: vec4<f32>",
            "photo_f: vec4<f32>",
        ];
        let mut at = 0;
        for f in tail {
            let i = common[at..].find(f);
            assert!(i.is_some(), "{f} missing or out of order in Frame");
            at += i.unwrap_or(0) + f.len();
        }
        let mat = [
            "_pad: u32",
            "coat: f32",
            "coat_roughness: f32",
            "aniso: f32",
            "aniso_rot: f32",
            "sheen: vec3<f32>",
            "sheen_roughness: f32",
            "thickness: f32",
            "edge_radius: f32",
            "var_scale: f32",
            "var_amount: f32",
        ];
        let mut at = common.find("struct Material").unwrap_or(0);
        for f in mat {
            let i = common[at..].find(f);
            assert!(i.is_some(), "{f} missing or out of order in Material");
            at += i.unwrap_or(0) + f.len();
        }
        let flags = [
            ("PHOTO_PANINI", PHOTO_PANINI),
            ("PHOTO_DOF", PHOTO_DOF),
            ("PHOTO_EDGES", PHOTO_EDGES),
            ("PHOTO_MATERIALS", PHOTO_MATERIALS),
            ("PHOTO_VARIATION", PHOTO_VARIATION),
            ("PHOTO_SUN_DISC", PHOTO_SUN_DISC),
            ("PHOTO_CLAMP", PHOTO_CLAMP),
            ("PHOTO_ADAPTIVE", PHOTO_ADAPTIVE),
            ("PHOTO_SHIFT", PHOTO_SHIFT),
            ("PHOTO_PICTURE", PHOTO_PICTURE),
            ("PHOTO_WINDOWS", PHOTO_WINDOWS),
            ("MAT_THIN", MAT_THIN),
            ("MAT_EXT", MAT_EXT),
            ("MAT_TRANS", MAT_TRANS),
        ];
        for (name, v) in flags {
            assert!(common.contains(&format!("const {name}: u32 = {v}u;")), "{name} differs in common.wgsl");
        }
        let (a, b) = (GpuFrame::default(), GpuMaterial::default());
        assert_eq!((a.photo, b.flags & (MAT_THIN | MAT_EXT | MAT_TRANS)), ([0; 4], 0));
    }

    #[test]
    fn gpu_frame_layout_matches_wgsl() {
        // Field offsets, in the order the WGSL `Frame` declares them.
        let offsets = [
            ("inv_view_proj", std::mem::offset_of!(GpuFrame, inv_view_proj), 0),
            ("eye", std::mem::offset_of!(GpuFrame, eye), 64),
            ("size", std::mem::offset_of!(GpuFrame, size), 80),
            ("sample_base", std::mem::offset_of!(GpuFrame, sample_base), 88),
            ("seed", std::mem::offset_of!(GpuFrame, seed), 92),
            ("bounces", std::mem::offset_of!(GpuFrame, bounces), 96),
            ("light_count", std::mem::offset_of!(GpuFrame, light_count), 100),
            ("flags", std::mem::offset_of!(GpuFrame, flags), 104),
            ("spp_this_pass", std::mem::offset_of!(GpuFrame, spp_this_pass), 108),
            ("sun_dir", std::mem::offset_of!(GpuFrame, sun_dir), 112),
            ("sun_rgb", std::mem::offset_of!(GpuFrame, sun_rgb), 128),
            ("sky_zenith", std::mem::offset_of!(GpuFrame, sky_zenith), 144),
            ("sky_horizon", std::mem::offset_of!(GpuFrame, sky_horizon), 160),
            ("furnace", std::mem::offset_of!(GpuFrame, furnace), 176),
            ("probe_count", std::mem::offset_of!(GpuFrame, probe_count), 192),
            ("env", std::mem::offset_of!(GpuFrame, env), 208),
            ("env_aux", std::mem::offset_of!(GpuFrame, env_aux), 224),
            ("env_params", std::mem::offset_of!(GpuFrame, env_params), 240),
            ("moon_dir", std::mem::offset_of!(GpuFrame, moon_dir), 256),
            ("moon_rgb", std::mem::offset_of!(GpuFrame, moon_rgb), 272),
            ("clip_min", std::mem::offset_of!(GpuFrame, clip_min), 288),
            ("clip_max", std::mem::offset_of!(GpuFrame, clip_max), 304),
            ("view", std::mem::offset_of!(GpuFrame, view), 320),
            ("tex", std::mem::offset_of!(GpuFrame, tex), 336),
            ("look", std::mem::offset_of!(GpuFrame, look), 352),
            ("photo", std::mem::offset_of!(GpuFrame, photo), 368),
        ];
        for (field, at, want) in offsets {
            assert_eq!(at, want, "offset of {field}");
        }
        assert_eq!(std::mem::size_of::<GpuFrame>(), 480);
    }

    #[test]
    fn gpu_frame_flags_are_distinct_bits() {
        // The six new flag bits have their reserved values and all ten bits are distinct.
        assert_eq!((FRAME_ENV, FRAME_MOON, FRAME_CLIP, FRAME_SUN_NO_SHADOW, FRAME_NORMAL_MAPS, FRAME_LAMBERT), (16, 32, 64, 128, 256, 512));
        let bits = [
            FRAME_SUN,
            FRAME_SKY,
            FRAME_FURNACE,
            FRAME_GROUND,
            FRAME_ENV,
            FRAME_MOON,
            FRAME_CLIP,
            FRAME_SUN_NO_SHADOW,
            FRAME_NORMAL_MAPS,
            FRAME_LAMBERT,
        ];
        for a in 0..bits.len() {
            for b in a + 1..bits.len() {
                assert_eq!(bits[a] & bits[b], 0, "frame flags overlap");
                assert_ne!(bits[a], bits[b], "frame flags equal");
            }
        }
    }

    #[test]
    fn wgsl_frame_declares_the_same_fields_and_flags() {
        let wgsl = include_str!("../shaders/pt/common.wgsl");
        // The ten new fields, in the same order as the WGSL `Frame`.
        let fields = [
            "env: vec4<u32>",
            "env_aux: vec4<u32>",
            "env_params: vec4<f32>",
            "moon_dir: vec4<f32>",
            "moon_rgb: vec4<f32>",
            "clip_min: vec4<f32>",
            "clip_max: vec4<f32>",
            "view: vec4<f32>",
            "tex: vec4<u32>",
            "look: vec4<u32>",
        ];
        let mut at = 0usize;
        for f in fields {
            let i = wgsl.find(f).unwrap_or_else(|| panic!("wgsl missing field {f}"));
            assert!(i > at, "wgsl field {f} out of order");
            at = i + f.len();
        }
        for (name, value) in [
            ("FRAME_ENV", 16u32),
            ("FRAME_MOON", 32u32),
            ("FRAME_CLIP", 64u32),
            ("FRAME_SUN_NO_SHADOW", 128u32),
            ("FRAME_NORMAL_MAPS", 256u32),
            ("FRAME_LAMBERT", 512u32),
        ] {
            assert!(wgsl.contains(&format!("const {name}: u32 = {value}u;")), "wgsl missing `const {name}: u32 = {value}u;`",);
        }
        assert!(wgsl.contains("fn hit_clipped(p: vec3<f32>) -> bool"));
        assert!(wgsl.contains("fn camera_t_min(d: vec3<f32>) -> f32"));
    }

    #[test]
    fn path_tracer_uses_the_texture_mean() {
        use cadcraft_arch3d::texture::{mean_linear, texture};
        use cadcraft_doc::arch::Finish;
        for f in Finish::ALL {
            let mean = mean_linear(&texture(f));
            for prefix in ["wall", "roof", "floor"] {
                assert_eq!(material_for(&format!("{prefix}-{}", f.name())).albedo, mean, "{prefix}-{}", f.name());
            }
        }
        // Unfinished materials keep their flat albedo.
        assert_eq!(material_for("wall").albedo, crate::pipeline::material_albedo("wall"));
        assert_eq!(material_for("roof").albedo, crate::pipeline::material_albedo("roof"));
    }

    #[test]
    fn path_tracer_uses_material_means() {
        use crate::types::MaterialDef;
        use cadcraft_doc::arch::ImageRgba;
        let mut red_blue = ImageRgba { width: 2, height: 1, ..Default::default() };
        red_blue.rgba = vec![255, 0, 0, 255, 0, 0, 255, 255];
        let mut scene = Scene3d::default();
        scene.textures.insert("sym:k:t0".into(), red_blue);
        scene.textures.insert("sym:k:t1".into(), ImageRgba { width: 3, height: 3, ..Default::default() });
        let textured =
            MaterialDef { base_color: [0.5, 1.0, 0.8, 1.0], metallic: 0.25, roughness: 0.6, texture: Some("sym:k:t0".into()), ..Default::default() };
        scene.materials.insert("sym:k:0".into(), textured);
        // A tint is already in the base colour; an untextured definition is its base colour.
        let painted = MaterialDef { base_color: [0.2, 0.4, 0.6, 1.0], tint: Some([51, 102, 153]), ..Default::default() };
        scene.materials.insert("paint:room/r0/floor".into(), painted);
        // A missing or invalid image leaves the base colour alone.
        scene.materials.insert("sym:k:1".into(), MaterialDef { base_color: [0.3; 4], texture: Some("sym:gone:t0".into()), ..Default::default() });
        scene.materials.insert("sym:k:2".into(), MaterialDef { base_color: [0.3; 4], texture: Some("sym:k:t1".into()), ..Default::default() });

        // Red and blue average to (0.5, 0, 0.5) in linear light, times the base colour.
        let m = material_for_scene(&scene, "sym:k:0");
        for (got, want) in m.albedo.iter().zip([0.25f32, 0.0, 0.4]) {
            assert!((got - want).abs() < 1e-6, "{:?}", m.albedo);
        }
        assert_eq!((m.metallic, m.roughness, m.ior, m.transmission, m.emission, m.flags), (0.25, 0.6, 1.5, 0.0, [0.0; 3], 0));
        assert_eq!(material_for_scene(&scene, "paint:room/r0/floor").albedo, [0.2, 0.4, 0.6]);
        assert_eq!(material_for_scene(&scene, "sym:k:1").albedo, [0.3; 3]);
        assert_eq!(material_for_scene(&scene, "sym:k:2").albedo, [0.3; 3]);
        assert_eq!(material_for_scene(&scene, "paint:room/r0/floor").roughness, MaterialDef::default().roughness);
        // Every other name is its phase-1..13 material.
        for name in ["wall", "wall-brick", "glass", "window-glass", "light-lens-lit", "mirror-x", "sym:other:0", "SYM:K:0"] {
            assert_eq!(material_for_scene(&scene, name), material_for(name), "{name}");
        }
        // The built scene takes one per mesh.
        scene.meshes = vec![
            prism("sym:k:0", 1, [0.0; 3], [1.0; 3]),
            prism("wall-brick", 2, [2.0, 0.0, 0.0], [3.0, 1.0, 1.0]),
            prism("sym:k:0", 1, [4.0, 0.0, 0.0], [5.0, 1.0, 1.0]),
        ];
        let gpu = build_gpu_scene(&scene, false, None);
        // (`_pad` is the normal-map layer + 1: brick has a map.)
        let bare: Vec<GpuMaterial> = gpu.materials.iter().map(|g| GpuMaterial { _pad: 0, ..*g }).collect();
        assert_eq!(bare, vec![m, material_for("wall-brick"), m]);
    }

    #[test]
    fn luminance_rgb_keeps_luminance_one() {
        let c = luminance_rgb([1.0, 0.8, 0.6]);
        let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!((y - 1.0).abs() < 1e-5);
        assert_eq!(luminance_rgb([0.0; 3]), [1.0; 3]);
    }

    use crate::types::{ArchId, MaterialDef};
    use cadcraft_doc::arch::ImageRgba;
    use cadcraft_geom::Vec3;
    use std::sync::Arc;

    /// A deterministic stream of floats in `0..1`.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 40) as f32) / (1u64 << 24) as f32
        }
        fn between(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * self.next()
        }
    }

    /// An axis-aligned prism as 12 triangles.
    fn prism(material: &str, object: u32, min: [f32; 3], max: [f32; 3]) -> Mesh {
        let mut m = Mesh::new(material, ArchId(object));
        for k in 0..8 {
            m.positions.push([
                if k & 1 == 0 { min[0] } else { max[0] },
                if k & 2 == 0 { min[1] } else { max[1] },
                if k & 4 == 0 { min[2] } else { max[2] },
            ]);
        }
        let quads: [[u32; 4]; 6] = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
        for q in quads {
            m.indices.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
        }
        m
    }

    fn random_prisms(rng: &mut Rng, count: usize) -> Scene3d {
        let mut scene = Scene3d::default();
        for i in 0..count {
            let c = [rng.between(-10.0, 10.0), rng.between(-10.0, 10.0), rng.between(-10.0, 10.0)];
            let h = [rng.between(0.25, 2.0), rng.between(0.25, 2.0), rng.between(0.25, 2.0)];
            let material = ["wall", "floor", "glass", "light-lens-lit"][i % 4];
            scene.meshes.push(prism(material, i as u32 + 1, [c[0] - h[0], c[1] - h[1], c[2] - h[2]], [c[0] + h[0], c[1] + h[1], c[2] + h[2]]));
        }
        scene
    }

    fn corners(t: &GpuTri) -> [[f32; 3]; 3] {
        tri_corners(t)
    }

    #[test]
    fn gpu_scene_holds_every_triangle_once() {
        let mut scene = random_prisms(&mut Rng(7), 6);
        // A mesh with one good triangle among a non-finite corner, an index out of range and a
        // zero-area triangle: only the good one is kept.
        let mut bad = Mesh::new("wall", ArchId(99));
        bad.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [f32::NAN, 0.0, 0.0], [2.0, 0.0, 0.0]].into();
        bad.indices = vec![0, 1, 2, 0, 1, 3, 0, 1, 9, 0, 1, 4, 0, 0, 1].into();
        scene.meshes.push(bad);
        let gpu = build_gpu_scene(&scene, false, None);
        assert_eq!(gpu.tris.len(), 6 * 12 + 1);
        assert_eq!(gpu.materials.len(), 7);
        // Each source triangle appears exactly once (compared by its corners), in scene order
        // within its mesh's material.
        let mut want: Vec<([u32; 9], u32)> = Vec::new();
        let bits = |c: [[f32; 3]; 3]| {
            let mut out = [0u32; 9];
            for (k, v) in c.iter().flatten().enumerate() {
                out[k] = v.to_bits();
            }
            out
        };
        for (mi, mesh) in scene.meshes.iter().enumerate() {
            for g in mesh.indices.chunks_exact(3) {
                let at = |k: usize| mesh.positions.get(g[k] as usize).copied();
                if let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) {
                    let t = GpuTri { v0: a, e1: sub(b, a), e2: sub(c, a), ..Default::default() };
                    if a.iter().chain(&b).chain(&c).all(|v| v.is_finite()) && gpu_tri([a, b, c], 0, 0, 0).is_some() {
                        want.push((
                            bits([a, [a[0] + t.e1[0], a[1] + t.e1[1], a[2] + t.e1[2]], [a[0] + t.e2[0], a[1] + t.e2[1], a[2] + t.e2[2]]]),
                            mi as u32,
                        ));
                    }
                }
            }
        }
        let mut have: Vec<([u32; 9], u32)> = gpu.tris.iter().map(|t| (bits(corners(t)), t.material)).collect();
        want.sort();
        have.sort();
        assert_eq!(have, want);
        for t in &gpu.tris {
            let mesh = &scene.meshes[t.material as usize];
            assert_eq!(t.object, mesh.object.0);
            assert_eq!(t.flags, gpu.materials[t.material as usize].flags);
            let len = (t.n[0] * t.n[0] + t.n[1] * t.n[1] + t.n[2] * t.n[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-5);
            let c = cross(t.e1, t.e2);
            assert!(dot(c, t.n) > 0.0, "n follows e1 x e2");
        }
        // Glass and lens flags reach the triangles.
        assert!(gpu.tris.iter().any(|t| t.flags & MAT_GLASS != 0));
        assert!(gpu.tris.iter().any(|t| t.flags & MAT_NO_SHADOW != 0));
        // No scene, no nodes, and a mesh-less scene still answers a trace.
        let empty = build_gpu_scene(&Scene3d::default(), false, None);
        assert!(empty.nodes.is_empty() && empty.tris.is_empty());
        assert_eq!(empty.trace_cpu([0.0; 3], [0.0, 0.0, 1.0], 100.0), None);
    }

    fn check_tree(gpu: &GpuScene) {
        let mut seen = vec![0u32; gpu.tris.len()];
        let mut visit = vec![0usize];
        let mut nodes_seen = 0;
        while let Some(i) = visit.pop() {
            nodes_seen += 1;
            let node = gpu.nodes[i];
            if node.count == 0 {
                let (l, r) = (i + 1, node.left_or_first as usize);
                assert!(l < gpu.nodes.len() && r > l && r < gpu.nodes.len(), "child links of node {i}");
                for c in [l, r] {
                    let child = gpu.nodes[c];
                    for k in 0..3 {
                        assert!(child.min[k] >= node.min[k] && child.max[k] <= node.max[k], "node {c} inside its parent {i}");
                    }
                    visit.push(c);
                }
                continue;
            }
            assert!(node.count <= MAX_LEAF_TRIS, "leaf {i} holds {}", node.count);
            let first = node.left_or_first as usize;
            for t in first..first + node.count as usize {
                seen[t] += 1;
                for c in corners(&gpu.tris[t]) {
                    for k in 0..3 {
                        assert!(c[k] >= node.min[k] && c[k] <= node.max[k], "triangle {t} inside leaf {i}");
                    }
                }
            }
        }
        assert_eq!(nodes_seen, gpu.nodes.len(), "every node is reachable");
        assert!(seen.iter().all(|&n| n == 1), "every triangle is in exactly one leaf");
    }

    #[test]
    fn bvh_leaves_hold_at_most_four_and_bound_their_triangles() {
        let scene = random_prisms(&mut Rng(11), 40);
        let gpu = build_gpu_scene(&scene, true, None);
        assert_eq!(gpu.tris.len(), 40 * 12 + 2);
        assert!(gpu.nodes.len() > 1);
        check_tree(&gpu);
        // Triangles that cannot be told apart (one centroid, one box) are still split to leaves of four.
        let mut stack = Mesh::new("wall", ArchId(1));
        stack.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        for _ in 0..23 {
            stack.indices.extend([0, 1, 2]);
        }
        let same = build_gpu_scene(&Scene3d { meshes: vec![stack], ..Default::default() }, false, None);
        assert_eq!(same.tris.len(), 23);
        check_tree(&same);
    }

    #[test]
    fn trace_cpu_matches_the_pick_bvh() {
        let mut rng = Rng(42);
        let scene = random_prisms(&mut rng, 40);
        let gpu = build_gpu_scene(&scene, false, None);
        let pick = cadcraft_arch3d::pick::Bvh::build(&scene);
        let (mut hits, mut misses) = (0, 0);
        for n in 0..500 {
            let origin = [rng.between(-14.0, 14.0), rng.between(-14.0, 14.0), rng.between(-14.0, 14.0)];
            // Aimed at a random point of the prisms' volume, so a good share of the rays hit.
            let target = [rng.between(-10.0, 10.0), rng.between(-10.0, 10.0), rng.between(-10.0, 10.0)];
            let mut dir = sub(target, origin);
            if n % 25 == 0 {
                // Axis-aligned rays hit the zero-component branches of the slab test.
                dir = [0.0, 0.0, 1.0];
                dir.rotate_left((n / 25) % 3);
            }
            let len = dot(dir, dir).sqrt();
            let dir = dir.map(|v| v / len);
            let want = pick.ray(
                Vec3::new(origin[0] as f64, origin[1] as f64, origin[2] as f64),
                Vec3::new(dir[0] as f64, dir[1] as f64, dir[2] as f64),
                1e30,
            );
            let got = gpu.trace_cpu(origin, dir, 1e30);
            match (want, got) {
                (None, None) => misses += 1,
                (Some(w), Some(g)) => {
                    hits += 1;
                    assert!((w.distance - f64::from(g.t)).abs() < 1e-3, "ray {n}: pick {} vs gpu {}", w.distance, g.t);
                    assert_eq!(gpu.tris[g.tri as usize].object, w.object.0, "ray {n}");
                }
                (w, g) => panic!("ray {n}: pick {w:?} vs gpu {g:?}"),
            }
        }
        assert!(hits > 150 && misses > 20, "{hits} hits, {misses} misses");
        // t_max clips, a hostile ray misses.
        let o = [-30.0, 0.0, 0.0];
        let d = [1.0, 0.0, 0.0];
        if let Some(h) = gpu.trace_cpu(o, d, 1e30) {
            assert_eq!(gpu.trace_cpu(o, d, h.t * 0.5), None);
        }
        assert_eq!(gpu.trace_cpu([f32::NAN, 0.0, 0.0], d, 1e30), None);
        assert_eq!(gpu.trace_cpu(o, [0.0; 3], 1e30), None);
        assert_eq!(gpu.trace_cpu(o, d, f32::NAN), None);
    }

    #[test]
    fn an_opening_part_is_its_part_material() {
        // arch3d names an opening's meshes `<window|door>-<part>` (openings.rs).
        for name in ["window-glass", "door-glass", "Window-Glass"] {
            let m = material_for(name);
            assert_eq!(m.flags & MAT_GLASS, MAT_GLASS, "{name} lets light through");
            assert_eq!(m.transmission, material_for("glass").transmission, "{name}");
        }
        for (name, part) in [("window-frame", "frame"), ("window-sill", "sill"), ("door-leaf", "leaf"), ("door-casing", "casing")] {
            let m = material_for(name);
            assert_eq!(m.flags & MAT_GLASS, 0, "{name} is opaque");
            assert_eq!((m.albedo, m.roughness), (material_for(part).albedo, material_for(part).roughness), "{name}");
        }
    }

    #[test]
    fn materials_follow_material_pbr() {
        let (albedo, metallic, roughness, _) = material_pbr("wall");
        let wall = material_for("wall");
        assert_eq!((wall.albedo, wall.metallic, wall.roughness, wall.flags), (albedo, metallic, roughness, 0));
        assert_eq!((wall.ior, wall.emission, wall.transmission), (1.5, [0.0; 3], 0.0));
        let glass = material_for("glass");
        assert_eq!(glass.flags, MAT_GLASS);
        assert_eq!(glass.ior, 1.5);
        assert_eq!((glass.transmission, glass.albedo), (1.0, SHEET_TINT));
        let pane = material_for("window-glass");
        assert_eq!((pane.flags, pane.ior, pane.transmission, pane.albedo), (MAT_GLASS, GLAZING_IOR, 1.0, GLAZING_TINT));
        assert_eq!(glass.roughness, material_pbr("glass").2);
        let lens = material_for("light-lens-lit");
        assert_eq!(lens.flags, MAT_EMIT_CAMERA_ONLY | MAT_NO_SHADOW);
        assert_eq!(lens.emission, [LENS_NITS; 3]);
        let housing = material_for("light-housing");
        assert_eq!((housing.flags, housing.emission), (MAT_NO_SHADOW, [0.0; 3]));
        let mirror = material_for("mirror-x");
        assert_eq!((mirror.albedo, mirror.metallic, mirror.roughness, mirror.flags), ([0.95; 3], 1.0, 0.02, 0));
        assert_eq!(mirror.ior, 1.5);
    }

    /// A run whose sample carries a non-finite normal, intensity or coordinate packs no light at
    /// all: the kernel would read a NaN and light nothing but noise. A good strip still packs.
    #[test]
    fn strip_runs_with_a_non_finite_normal_or_intensity_pack_no_light() {
        use cadcraft_arch3d::light::StripSample;
        let strip = |normal: Vec3, intensity: f64| SceneLight {
            kind: LightKind::Strip,
            position: Vec3::new(0.5, 0.0, 2.4),
            direction: normal,
            color: [1.0; 3],
            strip: Some(Arc::new(vec![
                StripSample { position: Vec3::new(0.0, 0.0, 2.4), normal, intensity, ..Default::default() },
                StripSample { position: Vec3::new(1.0, 0.0, 2.4), normal, intensity, ..Default::default() },
            ])),
            ..Default::default()
        };
        let hostile = Scene3d {
            lights: vec![
                strip(Vec3::new(f64::NAN, 0.0, -1.0), 1.0),
                strip(Vec3::new(0.0, 0.0, -1.0), f64::NAN),
                strip(Vec3::new(0.0, 0.0, -1.0), f64::INFINITY),
                strip(Vec3::new(0.0, 0.0, -1.0), 1.0),
            ],
            ..Default::default()
        };
        let gpu = build_gpu_scene(&hostile, false, None);
        for l in &gpu.lights {
            assert!(l.position.iter().chain(&l.direction).chain(&l.axis).chain(&l.rgb).all(|v| v.is_finite()), "{l:?}");
            assert!(l.length.is_finite() && l.length > 0.0, "{l:?}");
            assert_eq!(l.kind, LIGHT_STRIP);
        }
        assert!(gpu.lights.len() <= 1, "only the good strip packs: {:?}", gpu.lights);
    }

    /// A strip whose samples are not finite never reaches the packed lights: NaN in a `GpuLight` is a
    /// NaN in every pixel it lights, so the run is left out instead. Every field a run carries is
    /// poisoned on both of its samples, so no run of a hostile fixture survives either the merge
    /// (a non-finite step cannot join a run) or the finite check on the packed words.
    #[test]
    fn strip_samples_that_are_not_finite_never_reach_the_packed_lights() {
        use cadcraft_arch3d::light::StripSample;
        let down = Vec3::new(0.0, 0.0, -1.0);
        /// One fixture: two samples, with the given positions, emitting normal and intensity.
        let fixture = |p0: Vec3, p1: Vec3, normal: Vec3, intensity: f64| SceneLight {
            kind: LightKind::Strip,
            position: Vec3::new(0.5, 0.0, 2.4),
            direction: normal,
            color: [1.0; 3],
            strip: Some(Arc::new(vec![
                StripSample { position: p0, normal, intensity, ..Default::default() },
                StripSample { position: p1, normal, intensity, ..Default::default() },
            ])),
            ..Default::default()
        };
        let hostile = vec![
            // A corner that is not finite: every run of the fixture starts at it.
            fixture(Vec3::new(f64::NAN, 0.0, 2.4), Vec3::new(f64::INFINITY, 0.0, 2.4), down, 1.0),
            fixture(Vec3::new(0.0, f64::NAN, 2.4), Vec3::new(1.0, f64::NAN, 2.4), down, 1.0),
            // A normal that is not finite: so is every run's emitting direction.
            fixture(Vec3::new(0.0, 0.0, 2.4), Vec3::new(1.0, 0.0, 2.4), Vec3::new(f64::NAN, 0.0, -1.0), 1.0),
            // An intensity that is not finite: so is every run's candela per metre.
            fixture(Vec3::new(0.0, 0.0, 2.4), Vec3::new(1.0, 0.0, 2.4), down, f64::NAN),
            fixture(Vec3::new(0.0, 0.0, 2.4), Vec3::new(1.0, 0.0, 2.4), down, f64::INFINITY),
            // A corner past f32's range: finite in f64, infinite once packed.
            fixture(Vec3::new(1.0e300, 0.0, 2.4), Vec3::new(1.0e300, 0.0, 2.4), down, 1.0),
            // The one clean fixture: its run must still pack.
            fixture(Vec3::new(0.0, 0.0, 2.4), Vec3::new(1.0, 0.0, 2.4), down, 1.0),
        ];
        // Every fixture makes at least one run, so there is something to filter (a non-finite sample
        // cannot join a run, so a hostile fixture makes one or two).
        let runs: usize = hostile.iter().map(|l| crate::lights::strip_runs(l).len()).sum();
        assert!(runs >= hostile.len(), "{runs} runs for {} fixtures", hostile.len());
        let gpu = build_gpu_scene(&Scene3d { lights: hostile, ..Default::default() }, false, None);
        for l in &gpu.lights {
            assert!(l.position.iter().chain(&l.direction).chain(&l.axis).chain(&l.rgb).all(|v| v.is_finite()), "{l:?}");
            assert!(l.length.is_finite() && l.length > 0.0, "{l:?}");
            assert_eq!(l.kind, LIGHT_STRIP);
        }
        // Only the clean fixture packs: the five hostile runs leave no light behind.
        assert_eq!(gpu.lights.len(), 1, "{:?}", gpu.lights);
    }

    #[test]
    fn strip_lens_camera_only_emissive() {
        // The lens lights nothing by bounce.
        let lens = material_for("light-lens-lit");
        assert_eq!(lens.flags & MAT_EMIT_CAMERA_ONLY, MAT_EMIT_CAMERA_ONLY);
        assert_eq!(lens.emission, [LENS_NITS; 3]);
        // The light itself is the emissive strip: one LIGHT_STRIP per straight run, camera rays
        // never see it as geometry.
        let mut strip = SceneLight { kind: LightKind::Strip, color: [1.0; 3], direction: Vec3::new(0.0, 0.0, -1.0), ..Default::default() };
        let pieces: Vec<cadcraft_arch3d::light::StripSample> = (0..10)
            .map(|k| cadcraft_arch3d::light::StripSample {
                position: Vec3::new(0.1 * k as f64 + 0.05, 0.0, 2.4),
                normal: Vec3::new(0.0, 0.0, -1.0),
                intensity: 0.1 * 500.0 / std::f64::consts::PI,
                ..Default::default()
            })
            .collect();
        strip.strip = Some(Arc::new(pieces));
        let scene = Scene3d { lights: vec![strip], ..Default::default() };
        let gpu = build_gpu_scene(&scene, false, None);
        assert_eq!(gpu.lights.len(), 1);
        let l = gpu.lights[0];
        assert_eq!((l.kind, l.direction), (LIGHT_STRIP, [0.0, 0.0, -1.0]));
        assert!((l.length - 1.0).abs() < 1e-5 && l.position[0].abs() < 1e-6 && (l.axis[0] - 1.0).abs() < 1e-6, "{l:?}");
        assert!((luminance_of(l.rgb) - 500.0 / std::f64::consts::PI).abs() < 1e-2, "cd per metre {:?}", l.rgb);
    }

    /// A lit lens is as bright as its light's lumens make its face, and of its colour.
    #[test]
    fn a_lit_lens_follows_its_light() {
        let down = Vec3::new(0.0, 0.0, -1.0);
        // A lens of 0.2 x 0.1 x 0.05 m.
        let lens = |id: u32| {
            let mut m = Mesh::new("light-lens-lit", ArchId(id));
            m.push_prism(&[[0.0, 0.0], [0.2, 0.0], [0.2, 0.1], [0.0, 0.1]].map(|[x, y]| cadcraft_geom::Vec2::new(x, y)), 1.0, 1.05);
            m
        };
        let light =
            |id: u32, kind, intensity: f64, color| SceneLight { id: ArchId(id), kind, direction: down, intensity, color, ..Default::default() };
        let pi = std::f64::consts::PI;
        let (warm, cold) = ([1.0, 0.3, 0.02], [0.8, 0.85, 1.0]);
        let mut spot = light(3, LightKind::Spot, 600.0 / pi, cold);
        spot.cos_inner = 0.5;
        // A table of 100 cd in every direction downwards: 200 pi lumens.
        let table =
            cadcraft_doc::arch::IesProfile { vertical: vec![0.0, 90.0], horizontal: vec![0.0], candela: vec![100.0; 2], ..Default::default() };
        let mut measured = light(4, LightKind::Point, 100.0, cold);
        measured.ies = Some(Arc::new(table));
        let lights = vec![light(1, LightKind::Point, 300.0 / (4.0 * pi), warm), light(2, LightKind::Area, 600.0 / pi, cold), spot, measured];
        let scene = Scene3d { meshes: (1..=5).map(lens).collect(), lights, ..Default::default() };
        let gpu = build_gpu_scene(&scene, false, None);
        // The whole surface of the lens, or its lower face.
        let (whole, below) = (2.0 * (0.02 + 0.01 + 0.005), 0.02);
        for (i, lumens, area, colour) in [(0, 300.0, whole, warm), (1, 600.0, below, cold), (2, 600.0, below, cold), (3, 200.0 * pi, whole, cold)] {
            let e = gpu.materials[i].emission;
            let want = lumens / (pi * area);
            assert!((luminance_of(e) - want).abs() < 0.01 * want, "light {}: {e:?} for {want} nits", i + 1);
            assert!((f64::from(e[0]) / f64::from(e[1]) - colour[0] / colour[1]).abs() < 1e-3, "light {}: {e:?}", i + 1);
        }
        assert_eq!(gpu.materials[4].emission, [LENS_NITS; 3], "a lens without a light of its own");
    }

    fn luminance_of(rgb: [f32; 3]) -> f64 {
        0.2126 * f64::from(rgb[0]) + 0.7152 * f64::from(rgb[1]) + 0.0722 * f64::from(rgb[2])
    }

    #[test]
    fn lights_pack_luminance_rgb_and_ies_tables() {
        let spot = SceneLight {
            kind: LightKind::Spot,
            position: Vec3::new(1.0, 2.0, 3.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 950.36,
            color: [1.0, 0.8, 0.6],
            cos_inner: 0.9,
            cos_outer: 0.8,
            axis: Vec3::new(1.0, 0.0, 0.0),
            ..Default::default()
        };
        // 5 vertical angles, 1 horizontal angle, 5 candela (rotationally symmetric).
        let mut with_ies = SceneLight {
            id: ArchId(2),
            kind: LightKind::Point,
            intensity: 500.0,
            color: [1.0; 3],
            ies: Some(Arc::new(Default::default())),
            ..Default::default()
        };
        if let Some(p) = with_ies.ies.as_mut().and_then(Arc::get_mut) {
            p.vertical = vec![0.0, 45.0, 90.0, 135.0, 180.0];
            p.horizontal = vec![0.0];
            p.candela = vec![1000.0, 800.0, 400.0, 100.0, 0.0];
            p.lumens = -1.0;
        }
        let area = SceneLight {
            id: ArchId(3),
            kind: LightKind::Area,
            intensity: 3600.0 / std::f64::consts::PI,
            color: [1.0, 0.9, 0.8],
            size: [0.6, 0.6],
            direction: Vec3::new(0.0, 0.0, -1.0),
            axis: Vec3::new(0.0, 1.0, 0.0),
            cos_inner: 1.0,
            ..Default::default()
        };
        let sharing = SceneLight { id: ArchId(4), ..with_ies.clone() };
        let scene = Scene3d { lights: vec![spot, with_ies.clone(), area, sharing], ..Default::default() };
        let gpu = build_gpu_scene(&scene, false, None);
        assert_eq!(gpu.lights.len(), 4);

        let s = gpu.lights[0];
        assert_eq!(
            (s.kind, s.position, s.direction, s.cos_inner, s.cos_outer, s.axis),
            (LIGHT_SPOT, [1.0, 2.0, 3.0], [0.0, 0.0, -1.0], 0.9, 0.8, [1.0, 0.0, 0.0])
        );
        assert!((luminance_of(s.rgb) - 950.36).abs() < 1e-2, "{}", luminance_of(s.rgb));
        // The colour's ratios survive: blue/red = 0.6/1.
        assert!((s.rgb[2] / s.rgb[0] - 0.6).abs() < 1e-5);
        assert_eq!((s.ies_v, s.ies_h, s.width, s.length), (0, 0, 0.0, 0.0));

        let p = gpu.lights[1];
        assert_eq!(p.kind, LIGHT_POINT);
        assert_eq!((p.ies_offset, p.ies_v, p.ies_h), (0, 5, 1));
        assert_eq!(gpu.ies.len(), 5 + 1 + 5);
        assert_eq!(gpu.ies, vec![0.0, 45.0, 90.0, 135.0, 180.0, 0.0, 1000.0, 800.0, 400.0, 100.0, 0.0]);
        assert!((luminance_of(p.rgb) - 500.0).abs() < 1e-2);

        // An area light's rgb is its radiance: intensity over its area.
        let a = gpu.lights[2];
        assert_eq!((a.kind, a.width, a.length, a.axis), (LIGHT_AREA, 0.6, 0.6, [0.0, 1.0, 0.0]));
        let nits = 3600.0 / std::f64::consts::PI / 0.36;
        assert!((luminance_of(a.rgb) - nits).abs() < nits * 1e-5, "{} vs {nits}", luminance_of(a.rgb));

        // A second light on the same profile points at the same table.
        assert_eq!((gpu.lights[3].ies_offset, gpu.lights[3].ies_v, gpu.lights[3].ies_h), (0, 5, 1));

        // A table of the wrong size is left out, not packed.
        let mut bad = SceneLight { ies: with_ies.ies.as_ref().map(|p| Arc::new((**p).clone())), ..Default::default() };
        if let Some(p) = bad.ies.as_mut().and_then(Arc::get_mut) {
            p.candela.pop();
        }
        let gpu = build_gpu_scene(&Scene3d { lights: vec![bad], ..Default::default() }, false, None);
        assert!(gpu.ies.is_empty());
        assert_eq!(gpu.lights[0].ies_v, 0);
    }

    #[test]
    fn furnace_scene_is_diffuse_with_emission_and_no_lights() {
        let mut scene = random_prisms(&mut Rng(3), 5);
        scene.lights.push(SceneLight { intensity: 100.0, color: [1.0; 3], ..Default::default() });
        let gpu = build_gpu_scene(&scene, true, Some(Furnace { albedo: 0.5, emission: 2.0, ..Default::default() }));
        assert!(gpu.lights.is_empty() && gpu.ies.is_empty());
        assert_eq!(gpu.materials.len(), 6, "one per mesh and the ground");
        for m in &gpu.materials {
            assert_eq!(*m, GpuMaterial { albedo: [0.5; 3], emission: [2.0; 3], roughness: 1.0, ior: 1.0, ..Default::default() });
        }
        assert!(gpu.tris.iter().all(|t| t.flags == 0), "no glass, no lens flags");
        let normal = build_gpu_scene(&scene, true, None);
        assert_eq!(normal.lights.len(), 1);
        assert_eq!(gpu.tris.len(), normal.tris.len());
    }

    /// A 4 x 2 m quad on the plane y = 0 with UVs in metres, as two triangles.
    fn uv_quad(material: &str, object: u32) -> Mesh {
        let mut m = Mesh::new(material, ArchId(object));
        for (p, uv) in [([0.0, 0.0, 0.0], [0.0, 0.0]), ([4.0, 0.0, 0.0], [4.0, 0.0]), ([4.0, 0.0, 2.0], [4.0, 2.0]), ([0.0, 0.0, 2.0], [0.0, 2.0])] {
            m.positions.push(p);
            m.normals.push([0.0, -1.0, 0.0]);
            m.uvs.push(uv);
        }
        m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        m
    }

    #[test]
    fn uv_table_matches_mesh_uvs() {
        let mut scene = Scene3d { meshes: vec![uv_quad("bricky", 1), uv_quad("plain", 2), uv_quad("wall-brick", 3)], ..Default::default() };
        scene.materials.insert(
            "bricky".to_string(),
            crate::types::MaterialDef { normal_texture: Some("finish:brick:normal".to_string()), tile: [2.0, 0.5], ..Default::default() },
        );
        let gpu = build_gpu_scene(&scene, false, None);
        // One map (bricky and the plain finish share the brick map), 256 texels a side.
        assert_eq!((gpu.tex[1], gpu.tex[2]), (NORMAL_MAP_EDGE, 1));
        let texels = gpu.tex[0] as usize;
        assert_eq!(gpu.ies.len(), texels + 256 * 256, "the texels are the last thing in the aux buffer");
        let brick = cadcraft_arch3d::texture::normal_map(cadcraft_doc::arch::Finish::Brick).rgba;
        let word = |i: usize| gpu.ies.get(texels + i).map_or(0, |f| f.to_bits());
        for i in [0usize, 1, 777, 65535] {
            let want = brick.get(i * 4..i * 4 + 4).map(|px| u32::from_le_bytes([px[0], px[1], px[2], px[3]]));
            assert_eq!(Some(word(i)), want, "texel {i}");
        }
        assert_eq!((gpu.materials[0]._pad, gpu.materials[1]._pad, gpu.materials[2]._pad), (1, 0, 1));
        // Every triangle of a mapped mesh points at its three UVs divided by the tile.
        let tiles = [[2.0f32, 0.5], [1.0, 1.0], [1.0, 1.0]];
        let mut seen = [0usize; 3];
        for t in &gpu.tris {
            let m = t.material as usize;
            if m == 1 {
                assert_eq!(t._pad, 0, "an unmapped mesh has no UVs");
                continue;
            }
            assert_ne!(t._pad, 0);
            seen[m] += 1;
            let at = (t._pad - 1) as usize;
            let mesh = &scene.meshes[m];
            for (k, c) in corners(t).iter().enumerate() {
                let src = mesh.positions.iter().position(|p| p == c).expect("a corner of the quad");
                let uv = mesh.uvs[src];
                let want = [uv[0] / tiles[m][0], uv[1] / tiles[m][1]];
                assert_eq!(gpu.ies.get(at + 2 * k..at + 2 * k + 2), Some(&want[..]), "mesh {m} corner {k}");
            }
        }
        assert_eq!(seen, [2, 0, 2]);
        // No maps: nothing appended, nothing marked.
        let plain = build_gpu_scene(&Scene3d { meshes: vec![uv_quad("plain", 1)], ..Default::default() }, false, None);
        assert!(plain.ies.is_empty() && plain.tex == [0; 4] && plain.tris.iter().all(|t| t._pad == 0));
        // A furnace is diffuse: no maps either.
        let furnace = build_gpu_scene(&scene, false, Some(Furnace { albedo: 0.5, ..Default::default() }));
        assert!(furnace.ies.is_empty() && furnace.tex == [0; 4]);
    }

    #[test]
    fn gpu_scene_horizon_is_single_sided() {
        let mut scene = Scene3d::default();
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[-9500.0, -9500.0, -0.5], [9500.0, -9500.0, -0.5], [9500.0, 9500.0, -0.5], [-9500.0, 9500.0, -0.5]].into();
        horizon.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(horizon);
        let gpu = build_gpu_scene(&scene, false, None);
        // The horizon material should have the single-sided flag.
        let horizon_mat_idx = scene.meshes.len();
        let m = &gpu.materials[horizon_mat_idx];
        assert!(m.flags & TRI_SINGLE_SIDED != 0, "horizon material should be single-sided");
        // Ray from above hits.
        let hit = gpu.trace_cpu([0.0, 0.0, 10.0], [0.0, 0.0, -1.0], 100.0);
        assert!(hit.is_some(), "ray from above should hit horizon");
        // Ray from below misses (single-sided).
        let miss = gpu.trace_cpu([0.0, 0.0, -10.0], [0.0, 0.0, 1.0], 100.0);
        assert!(miss.is_none(), "ray from below should miss single-sided horizon");
        // Ray parallel to the horizon misses.
        let parallel = gpu.trace_cpu([0.0, 0.0, 10.0], [1.0, 0.0, 0.0], 100.0);
        assert!(parallel.is_none(), "parallel ray should miss horizon");
    }

    #[test]
    fn gpu_scene_horizon_material_flags() {
        let mut scene = Scene3d::default();
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[-9500.0, -9500.0, -0.5], [9500.0, -9500.0, -0.5], [9500.0, 9500.0, -0.5], [-9500.0, 9500.0, -0.5]].into();
        horizon.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(horizon);
        let gpu = build_gpu_scene(&scene, false, None);
        // The horizon material is the last one (no meshes, no ground).
        let m = &gpu.materials[0];
        assert!(m.flags & TRI_SINGLE_SIDED != 0, "horizon should be single-sided");
        // Other material flags are preserved.
        let terrain_mat = material_for_scene(&scene, "terrain");
        assert_eq!(m.albedo, terrain_mat.albedo, "horizon should use terrain material");
    }

    #[test]
    fn gpu_scene_includes_horizon() {
        let mut scene = random_prisms(&mut Rng(5), 3);
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[-9500.0, -9500.0, -0.5], [9500.0, -9500.0, -0.5], [9500.0, 9500.0, -0.5], [-9500.0, 9500.0, -0.5]].into();
        horizon.indices = vec![0, 1, 2, 0, 2, 3].into();
        let without = build_gpu_scene(&scene, true, None);
        scene.horizon = Some(horizon);
        let with = build_gpu_scene(&scene, true, None);
        assert_eq!(with.tris.len(), without.tris.len() + 2);
        // After the meshes and the ground quad, with the terrain material (single-sided).
        assert_eq!(with.materials.len(), without.materials.len() + 1);
        let mut expected = material_for("terrain");
        expected.flags |= TRI_SINGLE_SIDED;
        assert_eq!(with.materials[4], expected);
        assert_eq!(with.tris.iter().filter(|t| t.material == 4).count(), 2);
        // Without the ground quad the horizon takes the next material index.
        let bare = build_gpu_scene(&scene, false, None);
        assert_eq!(bare.tris.iter().filter(|t| t.material == 3).count(), 2);
        let mut expected_bare = material_for("terrain");
        expected_bare.flags |= TRI_SINGLE_SIDED;
        assert_eq!(bare.materials[3], expected_bare);
    }

    #[test]
    fn gpu_scene_horizon_traces_correctly() {
        let mut scene = Scene3d::default();
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[-9500.0, -9500.0, -0.5], [9500.0, -9500.0, -0.5], [9500.0, 9500.0, -0.5], [-9500.0, 9500.0, -0.5]].into();
        horizon.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(horizon);
        let gpu = build_gpu_scene(&scene, false, None);
        // Ray from above should hit the horizon
        let hit = gpu.trace_cpu([500.0, 500.0, 10.0], [0.0, 0.0, -1.0], 100.0);
        assert!(hit.is_some(), "ray should hit horizon");
        assert!((hit.unwrap().t - 10.5).abs() < 1e-4, "hit distance should be 10.5");
        // Ray from below should miss
        let miss = gpu.trace_cpu([500.0, 500.0, -1.0], [0.0, 0.0, 1.0], 100.0);
        assert!(miss.is_none(), "ray from below should miss horizon");
    }

    #[test]
    fn gpu_scene_horizon_with_furnace() {
        let mut scene = Scene3d::default();
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[-9500.0, -9500.0, -0.5], [9500.0, -9500.0, -0.5], [9500.0, 9500.0, -0.5], [-9500.0, 9500.0, -0.5]].into();
        horizon.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(horizon);
        let gpu = build_gpu_scene(&scene, false, Some(Furnace { albedo: 0.5, emission: 1.0, ..Default::default() }));
        // In furnace mode, the horizon material should be the furnace material
        assert_eq!(gpu.tris.len(), 2);
        for m in &gpu.materials {
            assert_eq!(m.albedo, [0.5; 3], "furnace albedo");
            assert_eq!(m.emission, [1.0; 3], "furnace emission");
        }
    }

    #[test]
    fn gpu_frame_default_is_all_zeros() {
        // The spec says: "Default (derived) is all zeros = today's behaviour."
        let frame = GpuFrame::default();
        let bytes = bytemuck::bytes_of(&frame);
        for (i, &b) in bytes.iter().enumerate() {
            assert_eq!(b, 0, "byte {i} of default GpuFrame is not zero");
        }
        // Specific fields that matter for "today's behaviour" (no env, no moon, no clip, etc.)
        assert_eq!(frame.flags, 0);
        assert_eq!(frame.env, [0u32; 4]);
        assert_eq!(frame.env_aux, [0u32; 4]);
        assert_eq!(frame.env_params, [0.0f32; 4]);
        assert_eq!(frame.moon_dir, [0.0f32; 4]);
        assert_eq!(frame.moon_rgb, [0.0f32; 4]);
        assert_eq!(frame.clip_min, [0.0f32; 4]);
        assert_eq!(frame.clip_max, [0.0f32; 4]);
        assert_eq!(frame.view, [0.0f32; 4]);
        assert_eq!(frame.tex, [0u32; 4]);
        assert_eq!(frame.look, [0u32; 4]);
    }

    #[test]
    fn frame_flags_are_distinct_and_combinable() {
        // All ten frame flags must be distinct single bits.
        let flags = [
            FRAME_SUN,
            FRAME_SKY,
            FRAME_FURNACE,
            FRAME_GROUND,
            FRAME_ENV,
            FRAME_MOON,
            FRAME_CLIP,
            FRAME_SUN_NO_SHADOW,
            FRAME_NORMAL_MAPS,
            FRAME_LAMBERT,
        ];
        for (i, &a) in flags.iter().enumerate() {
            // Each flag is a single bit.
            assert!(a != 0 && (a & (a - 1)) == 0, "flag {a} is not a single bit");
            for (j, &b) in flags.iter().enumerate() {
                if i != j {
                    assert_eq!(a & b, 0, "flags {a} and {b} overlap");
                }
            }
        }
        // Flags can be combined and tested individually.
        let combined = FRAME_SUN | FRAME_ENV | FRAME_CLIP | FRAME_LAMBERT;
        assert_ne!(combined & FRAME_SUN, 0);
        assert_ne!(combined & FRAME_ENV, 0);
        assert_ne!(combined & FRAME_CLIP, 0);
        assert_ne!(combined & FRAME_LAMBERT, 0);
        assert_eq!(combined & FRAME_SKY, 0);
        assert_eq!(combined & FRAME_MOON, 0);
        // Setting and clearing works.
        let mut f = FRAME_SUN | FRAME_SKY;
        f |= FRAME_ENV;
        assert_ne!(f & FRAME_ENV, 0);
        f &= !FRAME_SUN;
        assert_eq!(f & FRAME_SUN, 0);
        assert_ne!(f & FRAME_SKY, 0);
    }

    #[test]
    fn gpu_frame_round_trips_through_bytes() {
        // GpuFrame is #[repr(C)] and Pod: it must round-trip through bytes exactly.
        let frame = GpuFrame {
            inv_view_proj: [[1.0, 0.0, 0.0, 0.0], [0.0, 2.0, 0.0, 0.0], [0.0, 0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 4.0]],
            eye: [10.0, 20.0, 30.0, 1.0],
            size: [1920, 1080],
            sample_base: 42,
            seed: 0xDEADBEEF,
            bounces: 8,
            light_count: 5,
            flags: FRAME_SUN | FRAME_ENV,
            spp_this_pass: 16,
            sun_dir: [0.0, 0.0, -1.0, 0.0],
            sun_rgb: [1.0, 0.9, 0.8, 0.0],
            sky_zenith: [0.2, 0.4, 0.8, 0.0],
            sky_horizon: [0.6, 0.6, 0.6, 0.0],
            furnace: [0.5, 0.0, 0.0, 0.0],
            probe_count: 3,
            env: [100, 256, 256, 3],
            env_aux: [50, 200, 0, 0],
            env_params: [1000.0, 0.0, 0.0, 0.0],
            moon_dir: [0.0, 0.0, 1.0, 0.0],
            moon_rgb: [0.1, 0.1, 0.15, 0.0],
            clip_min: [-10.0, -10.0, -10.0, 0.0],
            clip_max: [10.0, 10.0, 10.0, 0.0],
            view: [0.0, 0.0, -1.0, 0.5],
            tex: [400, 256, 2, 0],
            look: [1, 0, 0, 0],
            ..Default::default()
        };
        let bytes = bytemuck::bytes_of(&frame);
        let back = bytemuck::from_bytes::<GpuFrame>(bytes);
        assert_eq!(*back, frame, "GpuFrame did not round-trip through bytes");
        // The byte size must be exactly 480 (368 and the phase-22 photo block).
        assert_eq!(bytes.len(), 480);
    }

    #[test]
    fn wgsl_hook_functions_check_clip_flag() {
        // The WGSL hook stubs must check the FRAME_CLIP flag before doing anything.
        let wgsl = include_str!("../shaders/pt/common.wgsl");
        // hit_clipped returns false when FRAME_CLIP is not set.
        let hit_clipped = wgsl.find("fn hit_clipped(p: vec3<f32>) -> bool").expect("hit_clipped not found");
        let after = &wgsl[hit_clipped..];
        let body_end = after.find("}").expect("hit_clipped body not found");
        let body = &after[..body_end];
        assert!(body.contains("FRAME_CLIP"), "hit_clipped does not check FRAME_CLIP");
        assert!(body.contains("return false"), "hit_clipped does not return false when not clipped");
        // camera_t_min uses the view vector (forward and near clip).
        let cam_t_min = wgsl.find("fn camera_t_min(d: vec3<f32>) -> f32").expect("camera_t_min not found");
        let after = &wgsl[cam_t_min..];
        let body_end = after.find("}").expect("camera_t_min body not found");
        let body = &after[..body_end];
        assert!(body.contains("frame.view"), "camera_t_min does not use frame.view");
    }

    #[test]
    fn bvh_splits_at_five_triangles() {
        // Five triangles force a split: one leaf of 4, one of 1, under an inner node.
        let mut mesh = Mesh::new("wall", ArchId(1));
        for i in 0..5 {
            let x = i as f32;
            mesh.positions.push([x, 0.0, 0.0]);
            mesh.positions.push([x + 1.0, 0.0, 0.0]);
            mesh.positions.push([x, 1.0, 0.0]);
            let base = (i * 3) as u32;
            mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };
        let gpu = build_gpu_scene(&scene, false, None);
        assert_eq!(gpu.tris.len(), 5);
        assert!(gpu.nodes.len() >= 3, "expected at least 3 nodes for 5 triangles");
        let root = &gpu.nodes[0];
        assert_eq!(root.count, 0, "root should be an inner node");
        let left = &gpu.nodes[1];
        let right = &gpu.nodes[root.left_or_first as usize];
        assert_eq!(left.count + right.count, 5);
        assert!(left.count <= MAX_LEAF_TRIS);
        assert!(right.count <= MAX_LEAF_TRIS);
        check_tree(&gpu);
    }

    #[test]
    fn trace_origin_on_triangle_is_not_a_hit() {
        // A ray starting on a triangle (t = 0 < TRACE_EPS) must not report a hit.
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        mesh.indices = vec![0, 1, 2].into();
        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };
        let gpu = build_gpu_scene(&scene, false, None);
        // Ray from a point on the triangle, along its normal: t = 0, rejected by epsilon.
        let hit = gpu.trace_cpu([0.5, 0.5, 0.0], [0.0, 0.0, 1.0], 10.0);
        assert!(hit.is_none(), "ray from on the triangle should not hit it");
        // A ray from just above, coming down, should hit.
        let hit2 = gpu.trace_cpu([0.5, 0.5, 0.001], [0.0, 0.0, -1.0], 10.0);
        assert!(hit2.is_some(), "ray from just above should hit");
    }

    #[test]
    fn area_light_with_zero_size_has_zero_radiance() {
        // An area light with zero width or length must not divide by zero.
        let light = SceneLight { kind: LightKind::Area, intensity: 100.0, color: [1.0; 3], size: [0.0, 1.0], ..Default::default() };
        let gpu = build_gpu_scene(&Scene3d { lights: vec![light], ..Default::default() }, false, None);
        assert_eq!(gpu.lights.len(), 1);
        assert_eq!(gpu.lights[0].rgb, [0.0; 3], "zero-area light has zero radiance");
        // A normal area light computes radiance = intensity / area.
        let light2 = SceneLight { kind: LightKind::Area, intensity: 100.0, color: [1.0; 3], size: [0.5, 0.5], ..Default::default() };
        let gpu2 = build_gpu_scene(&Scene3d { lights: vec![light2], ..Default::default() }, false, None);
        let radiance = luminance_of(gpu2.lights[0].rgb);
        assert!((radiance - 100.0 / 0.25).abs() < 1e-3, "radiance = intensity / area: {}", radiance);
    }

    #[test]
    fn luminance_rgb_handles_non_finite() {
        // Non-finite colours fall back to white.
        assert_eq!(luminance_rgb([f64::NAN, 0.0, 0.0]), [1.0; 3]);
        assert_eq!(luminance_rgb([0.0, f64::INFINITY, 0.0]), [1.0; 3]);
        assert_eq!(luminance_rgb([0.0, 0.0, f64::NEG_INFINITY]), [1.0; 3]);
        assert_eq!(luminance_rgb([f64::NAN, f64::NAN, f64::NAN]), [1.0; 3]);
    }

    #[test]
    fn ground_adds_two_triangles() {
        let scene = random_prisms(&mut Rng(5), 3);
        let without = build_gpu_scene(&scene, false, None);
        let with = build_gpu_scene(&scene, true, None);
        assert_eq!(with.tris.len(), without.tris.len() + 2);
        assert_eq!(with.materials.len(), without.materials.len() + 1);
        assert_eq!(with.materials[3], material_for("ground"));
        let ground: Vec<&GpuTri> = with.tris.iter().filter(|t| t.material == 3).collect();
        assert_eq!(ground.len(), 2);
        for t in ground {
            assert_eq!(t.n, [0.0, 0.0, 1.0]);
            for c in corners(t) {
                assert_eq!(c[2], 0.0);
                assert_eq!(c[0].abs(), 100.0);
                assert_eq!(c[1].abs(), 100.0);
            }
        }
        // A ray from above lands on it, 1.5 m down; an empty scene with only the ground has two triangles.
        let hit = with.trace_cpu([50.0, 50.0, 1.5], [0.0, 0.0, -1.0], 100.0).filter(|h| with.tris[h.tri as usize].material == 3);
        assert!(hit.is_some_and(|h| (h.t - 1.5).abs() < 1e-5));
        let only = build_gpu_scene(&Scene3d::default(), true, None);
        assert_eq!((only.tris.len(), only.nodes.len()), (2, 1));
        // The seam diagonal is still a hit (the two triangles share it).
        assert!(only.trace_cpu([3.0, 3.0, 2.0], [0.0, 0.0, -1.0], 10.0).is_some_and(|h| (h.t - 2.0).abs() < 1e-5));
    }

    #[test]
    fn horizon_material_index_with_and_without_ground() {
        let mut scene = Scene3d::default();
        scene.meshes.push(prism("wall", 1, [0.0; 3], [1.0; 3]));
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[-9500.0, -9500.0, -0.5], [9500.0, -9500.0, -0.5], [9500.0, 9500.0, -0.5], [-9500.0, 9500.0, -0.5]].into();
        horizon.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(horizon);

        // Without ground: horizon material index = meshes.len() = 1
        let without = build_gpu_scene(&scene, false, None);
        assert_eq!(without.materials.len(), 2, "wall + horizon");
        let horizon_tris_without: Vec<&GpuTri> = without.tris.iter().filter(|t| t.material == 1).collect();
        assert_eq!(horizon_tris_without.len(), 2, "horizon has two triangles");
        assert!(horizon_tris_without.iter().all(|t| t.flags & TRI_SINGLE_SIDED != 0), "horizon is single-sided");
        assert_eq!(without.materials[1].albedo, material_for("terrain").albedo, "horizon uses terrain material");

        // With ground: horizon material index = meshes.len() + 1 = 2
        let with = build_gpu_scene(&scene, true, None);
        assert_eq!(with.materials.len(), 3, "wall + ground + horizon");
        let horizon_tris_with: Vec<&GpuTri> = with.tris.iter().filter(|t| t.material == 2).collect();
        assert_eq!(horizon_tris_with.len(), 2, "horizon has two triangles");
        assert!(horizon_tris_with.iter().all(|t| t.flags & TRI_SINGLE_SIDED != 0), "horizon is single-sided");
        assert_eq!(with.materials[2].albedo, material_for("terrain").albedo, "horizon uses terrain material");
    }

    #[test]
    fn far_hit_shadow_rays_do_not_self_intersect() {
        let mut scene = Scene3d::default();
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[-9500.0, -9500.0, -0.5], [9500.0, -9500.0, -0.5], [9500.0, 9500.0, -0.5], [-9500.0, 9500.0, -0.5]].into();
        horizon.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(horizon);
        let gpu = build_gpu_scene(&scene, false, None);

        // Trace to a near point
        let hit_near = gpu.trace_cpu([0.0, 0.0, 10.0], [0.0, 0.0, -1.0], 100.0);
        assert!(hit_near.is_some(), "near ray should hit");
        assert!((hit_near.unwrap().t - 10.5).abs() < 1e-4, "near hit distance");

        // Trace to a far point (500 m from origin)
        let hit_far = gpu.trace_cpu([500.0, 500.0, 500.0], [0.0, 0.0, -1.0], 1000.0);
        assert!(hit_far.is_some(), "far ray should hit");
        assert!((hit_far.unwrap().t - 500.5).abs() < 1e-3, "far hit distance");

        // Trace to a very far point (5000 m from origin)
        let hit_very_far = gpu.trace_cpu([5000.0, 5000.0, 5000.0], [0.0, 0.0, -1.0], 10000.0);
        assert!(hit_very_far.is_some(), "very far ray should hit");
        assert!((hit_very_far.unwrap().t - 5000.5).abs() < 1e-2, "very far hit distance");

        // Shadow ray from a far hit point should not self-intersect.
        // The hit point is (500, 500, -0.5); offset along the normal by a distance-scaled epsilon.
        let p = [500.0f32, 500.0f32, -0.5f32];
        let p_max = p.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        let eps = 1e-4 * p_max.max(1.0);
        let shadow_origin = [p[0], p[1], p[2] + eps];
        let shadow_hit = gpu.trace_cpu(shadow_origin, [0.0, 0.0, 1.0], 1000.0);
        assert!(shadow_hit.is_none(), "shadow ray from far point should not self-intersect");

        // And from a very far point
        let p2 = [5000.0f32, 5000.0f32, -0.5f32];
        let p2_max = p2.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        let eps2 = 1e-4 * p2_max.max(1.0);
        let shadow_origin2 = [p2[0], p2[1], p2[2] + eps2];
        let shadow_hit2 = gpu.trace_cpu(shadow_origin2, [0.0, 0.0, 1.0], 10000.0);
        assert!(shadow_hit2.is_none(), "shadow ray from very far point should not self-intersect");
    }

    #[test]
    fn horizon_with_nan_positions_is_skipped() {
        let mut scene = Scene3d::default();
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[f32::NAN, 0.0, 0.0], [0.0, f32::NAN, 0.0], [0.0, 0.0, f32::NAN], [0.0, 0.0, 0.0]].into();
        horizon.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(horizon);
        let gpu = build_gpu_scene(&scene, false, None);
        // Every triangle has at least one NaN vertex, so no triangles are pushed.
        assert_eq!(gpu.tris.len(), 0, "all-NaN horizon positions produce no triangles");
    }

    #[test]
    fn gpu_tri_rejects_zero_area_triangles() {
        // Three collinear points: zero area.
        let tri = gpu_tri([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], 0, 0, 0);
        assert!(tri.is_none(), "collinear points should be rejected");
        // Three coincident points: zero area.
        let tri = gpu_tri([[1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [1.0, 2.0, 3.0]], 0, 0, 0);
        assert!(tri.is_none(), "coincident points should be rejected");
        // A valid triangle.
        let tri = gpu_tri([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], 0, 0, 0);
        assert!(tri.is_some(), "a valid triangle should be accepted");
    }

    #[test]
    fn trace_cpu_t_max_zero_or_negative_misses() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        mesh.indices = vec![0, 1, 2].into();
        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };
        let gpu = build_gpu_scene(&scene, false, None);
        // t_max = 0 should miss.
        assert!(gpu.trace_cpu([0.5, 0.5, 1.0], [0.0, 0.0, -1.0], 0.0).is_none());
        // t_max < 0 should miss.
        assert!(gpu.trace_cpu([0.5, 0.5, 1.0], [0.0, 0.0, -1.0], -1.0).is_none());
        // t_max just below the hit should miss.
        assert!(gpu.trace_cpu([0.5, 0.5, 1.0], [0.0, 0.0, -1.0], 0.999).is_none());
        // t_max just above the hit should hit.
        assert!(gpu.trace_cpu([0.5, 0.5, 1.0], [0.0, 0.0, -1.0], 1.001).is_some());
    }

    #[test]
    fn luminance_rgb_preserves_colour_ratios() {
        let c = luminance_rgb([2.0, 1.0, 0.5]);
        // The ratios should be preserved.
        assert!((c[0] / c[1] - 2.0).abs() < 1e-5, "red/green ratio");
        assert!((c[1] / c[2] - 2.0).abs() < 1e-5, "green/blue ratio");
        // The luminance should be 1.
        let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!((y - 1.0).abs() < 1e-5, "luminance should be 1");
    }

    #[test]
    fn bvh_with_one_triangle_is_a_leaf() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        mesh.indices = vec![0, 1, 2].into();
        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };
        let gpu = build_gpu_scene(&scene, false, None);
        assert_eq!(gpu.tris.len(), 1);
        assert_eq!(gpu.nodes.len(), 1, "one triangle should produce one node");
        assert_eq!(gpu.nodes[0].count, 1, "the node should be a leaf with one triangle");
    }

    #[test]
    fn apply_lambert_makes_every_material_diffuse() {
        let mut scene = GpuScene {
            materials: vec![
                GpuMaterial {
                    albedo: [0.5, 0.3, 0.1],
                    metallic: 0.8,
                    roughness: 0.2,
                    ior: 1.5,
                    transmission: 0.5,
                    flags: 0,
                    emission: [0.0, 0.0, 0.0],
                    ..Default::default()
                },
                GpuMaterial {
                    albedo: [1.0, 1.0, 1.0],
                    metallic: 1.0,
                    roughness: 0.0,
                    ior: 1.5,
                    transmission: 0.65,
                    flags: MAT_GLASS,
                    emission: [0.0, 0.0, 0.0],
                    ..Default::default()
                },
                GpuMaterial {
                    albedo: [0.9, 0.9, 0.9],
                    metallic: 0.0,
                    roughness: 1.0,
                    ior: 1.5,
                    transmission: 0.0,
                    flags: MAT_EMIT_CAMERA_ONLY,
                    emission: [20000.0, 20000.0, 20000.0],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        apply_lambert(&mut scene, 0.7);
        // First two: pure Lambert, no emission, flags preserved
        assert_eq!(
            scene.materials[0],
            GpuMaterial {
                albedo: [0.7, 0.7, 0.7],
                metallic: 0.0,
                roughness: 1.0,
                ior: 1.0,
                transmission: 0.0,
                flags: 0,
                emission: [0.0, 0.0, 0.0],
                ..Default::default()
            }
        );
        assert_eq!(
            scene.materials[1],
            GpuMaterial {
                albedo: [0.7, 0.7, 0.7],
                metallic: 0.0,
                roughness: 1.0,
                ior: 1.0,
                transmission: 0.0,
                flags: MAT_GLASS,
                emission: [0.0, 0.0, 0.0],
                ..Default::default()
            }
        );
        // Lens: emission preserved, flags preserved
        assert_eq!(
            scene.materials[2],
            GpuMaterial {
                albedo: [0.7, 0.7, 0.7],
                metallic: 0.0,
                roughness: 1.0,
                ior: 1.0,
                transmission: 0.0,
                flags: MAT_EMIT_CAMERA_ONLY,
                emission: [20000.0, 20000.0, 20000.0],
                ..Default::default()
            }
        );
    }

    #[test]
    fn material_for_scene_missing_texture_uses_base() {
        // A MaterialDef with a texture key not in the scene uses just the base colour.
        let mut scene = Scene3d::default();
        let def = MaterialDef {
            base_color: [0.5, 0.3, 0.1, 1.0],
            metallic: 0.2,
            roughness: 0.6,
            texture: Some("sym:missing:t0".into()),
            ..Default::default()
        };
        scene.materials.insert("sym:k:0".into(), def);
        let m = material_for_scene(&scene, "sym:k:0");
        assert_eq!(m.albedo, [0.5, 0.3, 0.1]);
        assert_eq!(m.metallic, 0.2);
        assert_eq!(m.roughness, 0.6);
    }

    #[test]
    fn material_for_scene_invalid_texture_uses_base() {
        // A MaterialDef with a texture key in the scene but an invalid image uses just the base colour.
        let mut scene = Scene3d::default();
        let invalid = ImageRgba { width: 0, height: 0, ..Default::default() };
        scene.textures.insert("sym:k:t0".into(), invalid);
        let def = MaterialDef { base_color: [0.4, 0.5, 0.6, 1.0], texture: Some("sym:k:t0".into()), ..Default::default() };
        scene.materials.insert("sym:k:0".into(), def);
        let m = material_for_scene(&scene, "sym:k:0");
        assert_eq!(m.albedo, [0.4, 0.5, 0.6]);
    }

    #[test]
    fn material_for_prefix_only_names() {
        // "window-" (prefix only, no part) falls back to the neutral material.
        let m1 = material_for("window-");
        assert_eq!(m1.albedo, [0.75, 0.75, 0.75]);
        // "door-" (prefix only) matches the "door" prefix in material_pbr, so it gets door albedo.
        let m2 = material_for("door-");
        assert_eq!(m2.albedo, material_pbr("door-").0);
    }

    /// A 1 x 1 m quad at z = 0 with metre UVs; the corner `bad` carries a non-finite u.
    fn bad_uv_quad(material: &str, object: u32, bad: Option<usize>) -> Mesh {
        let mut m = Mesh::new(material, ArchId(object));
        let points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        for (k, p) in points.iter().enumerate() {
            m.positions.push(*p);
            m.normals.push([0.0, 0.0, 1.0]);
            let mut uv = [k as f32, 0.0];
            if bad.is_some_and(|b| b == k) {
                uv[0] = f32::NAN;
            }
            m.uvs.push(uv);
        }
        m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        m
    }

    /// A triangle whose corners do not all carry a finite UV takes no UVs at all (`_pad` 0), so the
    /// kernel falls back to its geometric normal; the rest of the mesh still maps, and the map's
    /// texels are still the last thing in the aux buffer.
    #[test]
    fn a_triangle_with_a_non_finite_uv_takes_no_uvs() {
        use crate::types::MaterialDef;
        let mut image = ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d::default();
        scene.meshes.push(bad_uv_quad("bricky", 1, Some(1)));
        scene.meshes.push(bad_uv_quad("plainish", 2, None));
        for name in ["bricky", "plainish"] {
            scene.materials.insert(name.to_string(), MaterialDef { normal_texture: Some("k:normal".to_string()), ..Default::default() });
        }
        scene.textures.insert("k:normal".to_string(), image);
        let gpu = build_gpu_scene(&scene, false, None);

        assert_eq!(gpu.tris.len(), 4);
        // Only the triangle that contains the bad corner takes no UVs; the rest of the bad mesh and
        // the good mesh still map.
        assert_eq!(gpu.tris[0]._pad, 0);
        assert_ne!(gpu.tris[1]._pad, 0, "the bad mesh's other triangle still maps");
        assert_ne!(gpu.tris[2]._pad, 0, "the good mesh still maps");
        assert_ne!(gpu.tris[3]._pad, 0, "the good mesh's second triangle still maps");
        // Every mapped triangle carries its own three corner UVs, so their offsets differ.
        assert_ne!(gpu.tris[3]._pad, gpu.tris[2]._pad, "one UV table per triangle");
        // The map is uploaded once for both materials, and the UVs are the only floats before it.
        assert_eq!((gpu.materials[0]._pad, gpu.materials[1]._pad), (1, 1));
        assert_eq!(gpu.tex[1], NORMAL_MAP_EDGE);
        let uvs = 3 * 6;
        assert_eq!(gpu.ies.len(), uvs + (NORMAL_MAP_EDGE * NORMAL_MAP_EDGE) as usize, "the good mesh's two triangles' UVs, then the texels");
        assert_eq!(gpu.tex[0], uvs as u32, "the texels start after the UVs");
    }

    /// A tile that is not positive and finite cannot reach the UV table (it reads as one metre per
    /// repeat, so every float written is finite), and a mesh whose vertices carry no UVs at all
    /// takes none: its triangles stay flat even though its material still names the map.
    #[test]
    fn uvs_of_a_hostile_tile_stay_finite_and_a_mesh_without_uvs_is_flat() {
        use crate::types::MaterialDef;
        let mut image = ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d::default();
        scene.textures.insert("k:normal".to_string(), image);
        scene.meshes.push(uv_quad("badtile", 1));
        scene
            .materials
            .insert("badtile".to_string(), MaterialDef { normal_texture: Some("k:normal".to_string()), tile: [0.0, -2.0], ..Default::default() });
        let mut bare = uv_quad("noun", 2);
        bare.uvs.clear();
        scene.meshes.push(bare);
        scene.materials.insert("noun".to_string(), MaterialDef { normal_texture: Some("k:normal".to_string()), ..Default::default() });

        let gpu = build_gpu_scene(&scene, false, None);
        assert_eq!(gpu.tris.len(), 4, "both meshes still contribute their triangles");
        // The map is uploaded once and its texels are the last thing in the aux buffer.
        assert_eq!(gpu.tex[2], 1);
        // The bad tile reads as one metre per repeat: the metre UVs, finite.
        assert_eq!(gpu.materials[0]._pad, 1);
        // Two mapped triangles of the mapped mesh, six floats a triangle, then the texels.
        let base = gpu.tex[0] as usize - 12;
        assert!(gpu.ies[base..base + 12].iter().all(|v| v.is_finite()), "{:?}", &gpu.ies[base..base + 12]);
        // The mesh without UVs takes none, so its triangles draw flat.
        assert_eq!(gpu.tris[2]._pad, 0);
        assert_eq!(gpu.tris[3]._pad, 0);
        // Twelve UV floats of the mapped mesh, then the texels.
        assert_eq!(gpu.ies.len(), 12 + (NORMAL_MAP_EDGE * NORMAL_MAP_EDGE) as usize);
    }

    /// A positive tile divides the metre UVs before they reach the aux buffer, and every divided
    /// float stays finite.
    #[test]
    fn uv_table_divides_a_positive_tile() {
        use crate::types::MaterialDef;
        let mut image = ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d::default();
        scene.meshes.push(uv_quad("tiled", 1));
        scene
            .materials
            .insert("tiled".to_string(), MaterialDef { normal_texture: Some("k:normal".to_string()), tile: [2.0, 4.0], ..Default::default() });
        scene.textures.insert("k:normal".to_string(), image);
        let gpu = build_gpu_scene(&scene, false, None);

        assert_eq!(gpu.materials[0]._pad, 1);
        assert_eq!(gpu.tex[0], 12, "the texels start after the two mapped triangles' UVs");
        // The UV table is the last thing before the texels, and holds every mapped triangle in
        // scene order: the quad's [0, 1, 2] then its [0, 2, 3], each corner divided by the tile.
        let want = [
            0.0f32, 0.0, 2.0, 0.0, 2.0, 0.5, // triangle [0, 1, 2]
            0.0, 0.0, 2.0, 0.5, 0.0, 0.5, // triangle [0, 2, 3]
        ];
        let base = gpu.tex[0] as usize - want.len();
        assert_eq!(base, 0, "the UVs are the first thing in the aux buffer");
        assert_eq!(&gpu.ies[base..base + want.len()], &want[..]);
        assert!(gpu.ies[base..base + want.len()].iter().all(|v| v.is_finite()));
    }

    /// A tile that is not positive and finite reads as one metre per repeat, so its UVs are the
    /// mesh's own finite metre UVs rather than infinities or NaNs.
    #[test]
    fn a_non_positive_tile_is_read_as_one_metre_per_repeat() {
        use crate::types::MaterialDef;
        let mut image = ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d::default();
        scene.meshes.push(uv_quad("badtile", 1));
        scene
            .materials
            .insert("badtile".to_string(), MaterialDef { normal_texture: Some("k:normal".to_string()), tile: [0.0, -2.0], ..Default::default() });
        scene.textures.insert("k:normal".to_string(), image);
        let gpu = build_gpu_scene(&scene, false, None);

        assert_eq!(gpu.materials[0]._pad, 1);
        assert_eq!(gpu.tex[0], 12, "the texels start after the two mapped triangles' UVs");
        // The UV table is the last thing before the texels: the tile reads as one metre per repeat,
        // so every triangle carries the mesh's own metre UVs, in scene order.
        let want = [
            0.0f32, 0.0, 4.0, 0.0, 4.0, 2.0, // triangle [0, 1, 2]
            0.0, 0.0, 4.0, 2.0, 0.0, 2.0, // triangle [0, 2, 3]
        ];
        let base = gpu.tex[0] as usize - want.len();
        assert_eq!(base, 0, "the UVs are the first thing in the aux buffer");
        assert_eq!(&gpu.ies[base..base + want.len()], &want[..]);
        assert!(gpu.ies[base..base + want.len()].iter().all(|v| v.is_finite()));
    }

    /// Past [`MAX_PT_NORMAL_MAPS`] the meshes draw flat: only the maps of the meshes that come first
    /// are uploaded, the frame says how many there are, and no UV is appended for the rest.
    #[test]
    fn uv_table_stops_at_the_normal_map_cap() {
        use crate::types::MaterialDef;
        let mut image = ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d::default();
        let past = (MAX_PT_NORMAL_MAPS as usize) + 4;
        for i in 0..past {
            let material = format!("m{i:02}");
            scene.meshes.push(uv_quad(&material, i as u32 + 1));
            scene.materials.insert(material.clone(), MaterialDef { normal_texture: Some(format!("k{i:02}:normal")), ..Default::default() });
            scene.textures.insert(format!("k{i:02}:normal"), image.clone());
        }
        let gpu = build_gpu_scene(&scene, false, None);

        // Exactly the cap's maps are uploaded, in the meshes' own order.
        assert_eq!((gpu.tex[1], gpu.tex[2]), (NORMAL_MAP_EDGE, MAX_PT_NORMAL_MAPS));
        assert_eq!(gpu.materials.iter().filter(|m| m._pad != 0).count(), MAX_PT_NORMAL_MAPS as usize);
        // The meshes past the cap draw flat: no triangles of theirs carry UVs.
        // Two triangles a mesh, six UV floats a triangle.
        assert_eq!(gpu.tris.iter().filter(|t| t._pad != 0).count(), (MAX_PT_NORMAL_MAPS as usize) * 2);
        assert_eq!(gpu.tris.len(), past * 2);
        // The aux buffer stays inside its cap: the maps alone are the most of it.
        let texels = (MAX_PT_NORMAL_MAPS as usize) * (NORMAL_MAP_EDGE * NORMAL_MAP_EDGE) as usize;
        assert!(gpu.ies.len() <= MAX_AUX_FLOATS && gpu.ies.len() >= texels, "{}", gpu.ies.len());
    }

    /// The aux buffer's order against a light's IES table: the IES floats first, then every mapped
    /// triangle's six UVs in scene order, then the maps' texels ([`GpuFrame::tex`] points at the
    /// texels, so the UV table is the floats just before it).
    #[test]
    fn uv_table_follows_the_ies_tables_and_precedes_the_texels() {
        use crate::types::MaterialDef;
        let mut image = ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d { meshes: vec![uv_quad("tiled", 1)], ..Default::default() };
        scene.materials.insert("tiled".to_string(), MaterialDef { normal_texture: Some("k:normal".to_string()), ..Default::default() });
        scene.textures.insert("k:normal".to_string(), image);
        let mut light =
            SceneLight { kind: LightKind::Point, intensity: 500.0, color: [1.0; 3], ies: Some(Arc::new(Default::default())), ..Default::default() };
        if let Some(p) = light.ies.as_mut().and_then(Arc::get_mut) {
            p.vertical = vec![0.0, 90.0];
            p.horizontal = vec![0.0];
            p.candela = vec![1000.0, 0.0];
            p.lumens = -1.0;
        }
        scene.lights.push(light);
        let gpu = build_gpu_scene(&scene, false, None);

        // Two vertical angles, one horizontal angle, two candela.
        let (ies, uvs) = (5usize, 12usize);
        assert_eq!(gpu.tex[0] as usize, ies + uvs, "the texels start after the IES table and the UVs");
        assert_eq!((gpu.tex[1], gpu.tex[2]), (NORMAL_MAP_EDGE, 1));
        let want = [0.0f32, 0.0, 4.0, 0.0, 4.0, 2.0, 0.0, 0.0, 4.0, 2.0, 0.0, 2.0];
        assert_eq!(&gpu.ies[ies..ies + uvs], &want[..], "every mapped triangle's own corner UVs");
        assert_eq!(gpu.ies.len(), ies + uvs + (NORMAL_MAP_EDGE * NORMAL_MAP_EDGE) as usize, "the texels are last");
    }

    /// Every mapped triangle carries its own six floats, at a `_pad` offset that steps by six in
    /// scene order, each mesh divided by its own tile.
    #[test]
    fn mapped_triangles_take_their_uvs_in_scene_order() {
        use crate::types::MaterialDef;
        let mut image = ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d { meshes: vec![uv_quad("wide", 1), uv_quad("tall", 2)], ..Default::default() };
        scene.textures.insert("k:normal".to_string(), image);
        scene
            .materials
            .insert("wide".to_string(), MaterialDef { normal_texture: Some("k:normal".to_string()), tile: [2.0, 1.0], ..Default::default() });
        scene
            .materials
            .insert("tall".to_string(), MaterialDef { normal_texture: Some("k:normal".to_string()), tile: [1.0, 2.0], ..Default::default() });
        let gpu = build_gpu_scene(&scene, false, None);

        let want = [
            0.0f32, 0.0, 2.0, 0.0, 2.0, 2.0, // "wide", triangle 0, over its 2 x 1 tile
            0.0, 0.0, 2.0, 2.0, 0.0, 2.0, // "wide", triangle 1
            0.0, 0.0, 4.0, 0.0, 4.0, 1.0, // "tall", triangle 0, over its 1 x 2 tile
            0.0, 0.0, 4.0, 1.0, 0.0, 1.0, // "tall", triangle 1
        ];
        assert_eq!(gpu.tex[0] as usize, want.len());
        assert_eq!(&gpu.ies[..want.len()], &want[..]);
        // Every triangle's `_pad` is its own six floats' index plus one, so the offsets step by six
        // in scene order and each points at the pair of UVs written for it.
        for (k, t) in gpu.tris.iter().enumerate() {
            assert_eq!(t._pad as usize, 6 * k + 1, "triangle {k}");
            let at = (t._pad - 1) as usize;
            assert!(at + 6 <= gpu.ies.len(), "triangle {k} reads past the UV table");
        }
    }
}

#[cfg(test)]
mod ext_tests {
    use super::super::PathOptions;
    use super::*;
    use crate::types::ArchId;
    use cadcraft_arch3d::MaterialDef;
    use cadcraft_arch3d::material_ext::MaterialExt;

    fn tri_mesh(material: &str, object: u32, z: f32) -> Mesh {
        let mut m = Mesh::new(material, ArchId(object));
        m.positions.extend([[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]]);
        m.indices.extend([0, 1, 2]);
        m
    }

    fn ext_scene() -> Scene3d {
        let mut scene = Scene3d::default();
        scene.meshes.push(tri_mesh("quartz", 1, 0.0));
        scene.meshes.push(tri_mesh("glow", 2, 1.0));
        let ext = MaterialExt {
            clearcoat: 0.6,
            anisotropy: 0.4,
            sheen: [0.3; 3],
            thickness: 0.01,
            variation_scale: 0.5,
            variation_amount: 0.1,
            metallic: Some(0.5),
            ..Default::default()
        };
        scene.materials.insert("quartz".into(), MaterialDef { ext, ..Default::default() });
        scene.materials.insert("glow".into(), MaterialDef { emission: 300.0, ..Default::default() });
        scene
    }

    fn mapped(opts: &PathOptions) -> (GpuScene, GpuScene) {
        let scene = ext_scene();
        let base = build_gpu_scene(&scene, false, None);
        let mut gpu = base.clone();
        apply_material_ext(&mut gpu, &scene, &material_names(&scene, false), opts);
        (base, gpu)
    }

    #[test]
    fn materials_basic_leaves_extension_fields_zero() {
        let (base, gpu) = mapped(&PathOptions::default());
        for (m, b) in gpu.materials.iter().zip(&base.materials) {
            assert_eq!(m.edge_radius, 0.002);
            let mut m = *m;
            m.edge_radius = 0.0;
            m.emission = b.emission;
            assert_eq!(m, *b);
        }
    }

    #[test]
    fn materials_full_copies_the_ext_table() {
        let (_, gpu) = mapped(&PathOptions { materials_full: true, ..Default::default() });
        let m = gpu.materials[0];
        assert_eq!((m.coat, m.aniso, m.sheen, m.thickness, m.metallic), (0.6, 0.4, [0.3; 3], 0.01, 0.5));
        assert_eq!(m.flags & MAT_EXT, MAT_EXT);
        assert_eq!(m.var_scale, 0.0);
    }

    #[test]
    fn variation_fields_only_with_the_option() {
        let (_, gpu) = mapped(&PathOptions { variation: true, ..Default::default() });
        assert_eq!((gpu.materials[0].var_scale, gpu.materials[0].var_amount), (0.5, 0.1));
        assert_eq!(gpu.materials[0].coat, 0.0);
        let (_, off) = mapped(&PathOptions::default());
        assert_eq!(off.materials[0].var_scale, 0.0);
    }

    #[test]
    fn lambert_calibration_clears_extensions() {
        let (_, mut gpu) = mapped(&PathOptions { materials_full: true, variation: true, ..Default::default() });
        apply_lambert(&mut gpu, 0.5);
        for m in &gpu.materials {
            assert_eq!((m.coat, m.aniso, m.sheen, m.thickness, m.edge_radius, m.var_scale, m.var_amount), (0.0, 0.0, [0.0; 3], 0.0, 0.0, 0.0, 0.0));
            assert_eq!(m.flags & (MAT_EXT | MAT_TRANS | MAT_THIN), 0);
        }
    }

    #[test]
    fn material_def_emission_reaches_the_gpu_material() {
        let (_, gpu) = mapped(&PathOptions::default());
        assert_eq!(gpu.materials[1].emission, [300.0; 3]);
        assert_eq!(gpu.materials[0].emission, [0.0; 3]);
    }

    #[test]
    fn mat_trans_flag_set_when_thin() {
        let mut scene = Scene3d::default();
        scene.meshes.push(tri_mesh("thin", 1, 0.0));
        let ext = MaterialExt { thin: true, ..Default::default() };
        scene.materials.insert("thin".into(), MaterialDef { ext, ..Default::default() });
        let base = build_gpu_scene(&scene, false, None);
        let mut gpu = base.clone();
        apply_material_ext(&mut gpu, &scene, &material_names(&scene, false), &PathOptions { materials_full: true, ..Default::default() });
        assert_eq!(gpu.materials[0].flags & MAT_TRANS, MAT_TRANS, "MAT_TRANS must be set when thin");
        assert_eq!(gpu.materials[0].flags & MAT_THIN, MAT_THIN, "MAT_THIN must be set when thin");
    }

    #[test]
    fn mat_trans_flag_set_when_transmission_and_rough() {
        let mut scene = Scene3d::default();
        scene.meshes.push(tri_mesh("trans", 1, 0.0));
        let ext = MaterialExt { transmission: 0.5, ..Default::default() };
        scene.materials.insert("trans".into(), MaterialDef { ext, roughness: 0.1, ..Default::default() });
        let base = build_gpu_scene(&scene, false, None);
        let mut gpu = base.clone();
        apply_material_ext(&mut gpu, &scene, &material_names(&scene, false), &PathOptions { materials_full: true, ..Default::default() });
        assert_eq!(gpu.materials[0].flags & MAT_TRANS, MAT_TRANS, "MAT_TRANS must be set when transmission > 0 and rough");
        assert_eq!(gpu.materials[0].flags & MAT_THIN, 0, "MAT_THIN must not be set when not thin");
        assert_eq!(gpu.materials[0].transmission, 0.5);
    }

    #[test]
    fn mat_trans_flag_not_set_when_smooth() {
        let mut scene = Scene3d::default();
        scene.meshes.push(tri_mesh("smooth", 1, 0.0));
        let ext = MaterialExt { transmission: 0.5, ..Default::default() };
        scene.materials.insert("smooth".into(), MaterialDef { ext, roughness: 0.01, ..Default::default() });
        let base = build_gpu_scene(&scene, false, None);
        let mut gpu = base.clone();
        apply_material_ext(&mut gpu, &scene, &material_names(&scene, false), &PathOptions { materials_full: true, ..Default::default() });
        assert_eq!(gpu.materials[0].flags & MAT_TRANS, 0, "MAT_TRANS must not be set for smooth transmission");
    }

    #[test]
    fn ior_and_overrides_are_copied() {
        let mut scene = Scene3d::default();
        scene.meshes.push(tri_mesh("ior", 1, 0.0));
        let ext = MaterialExt { ior: 2.0, metallic: Some(0.8), roughness: Some(0.3), ..Default::default() };
        scene.materials.insert("ior".into(), MaterialDef { ext, ..Default::default() });
        let base = build_gpu_scene(&scene, false, None);
        let mut gpu = base.clone();
        apply_material_ext(&mut gpu, &scene, &material_names(&scene, false), &PathOptions { materials_full: true, ..Default::default() });
        assert_eq!(gpu.materials[0].ior, 2.0, "ior must be copied");
        assert_eq!(gpu.materials[0].metallic, 0.8, "metallic override must be applied");
        assert_eq!(gpu.materials[0].roughness, 0.3, "roughness override must be applied");
    }

    #[test]
    fn edge_radius_zero_is_kept() {
        let mut scene = Scene3d::default();
        scene.meshes.push(tri_mesh("zero", 1, 0.0));
        let ext = MaterialExt { edge_radius: Some(0.0), ..Default::default() };
        scene.materials.insert("zero".into(), MaterialDef { ext, ..Default::default() });
        let base = build_gpu_scene(&scene, false, None);
        let mut gpu = base.clone();
        apply_material_ext(&mut gpu, &scene, &material_names(&scene, false), &PathOptions::default());
        assert_eq!(gpu.materials[0].edge_radius, 0.0, "edge_radius 0.0 must be kept");
    }

    #[test]
    fn edge_radius_nan_uses_default() {
        let mut scene = Scene3d::default();
        scene.meshes.push(tri_mesh("nan", 1, 0.0));
        let ext = MaterialExt { edge_radius: Some(f32::NAN), ..Default::default() };
        scene.materials.insert("nan".into(), MaterialDef { ext, ..Default::default() });
        let base = build_gpu_scene(&scene, false, None);
        let mut gpu = base.clone();
        apply_material_ext(&mut gpu, &scene, &material_names(&scene, false), &PathOptions::default());
        assert_eq!(gpu.materials[0].edge_radius, cadcraft_doc::arch::DEFAULT_EDGE_RADIUS as f32, "NaN edge_radius must use default");
    }

    #[test]
    fn emission_nan_is_not_set() {
        let mut scene = Scene3d::default();
        scene.meshes.push(tri_mesh("nanemit", 1, 0.0));
        scene.materials.insert("nanemit".into(), MaterialDef { emission: f32::NAN, ..Default::default() });
        let base = build_gpu_scene(&scene, false, None);
        let mut gpu = base.clone();
        apply_material_ext(&mut gpu, &scene, &material_names(&scene, false), &PathOptions::default());
        assert_eq!(gpu.materials[0].emission, [0.0; 3], "NaN emission must not be set");
    }
}
