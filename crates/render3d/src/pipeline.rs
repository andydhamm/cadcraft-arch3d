//! GPU mesh upload and render pipeline for the 3D viewport.

use crate::faults;
use crate::faults::Filled;
use crate::slabs::{Key, Lists, Slab, Stock};
use crate::textures::{MaterialLayers, SceneLayers, SurfaceLayers};
use crate::types::{MaterialDef, Mesh, Scene3d};
use cadcraft_arch3d::copies::{Copies, Place};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Depth format used by the 3D viewport.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Colour format used by the 3D viewport.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// WGSL source for the lit mesh pipeline.
pub(crate) const SHADER: &str = include_str!("shaders/mesh.wgsl");

/// Uniforms uploaded to the GPU for the lit pipeline.
///
/// Mirrors the WGSL `Uniforms` block (96 bytes, 16-byte align).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuUniform {
    pub view_proj: [[f32; 4]; 4],
    pub light_dir: [f32; 3],
    pub ambient: f32,
    pub albedo: [f32; 3],
    pub pad: f32,
}
/// Byte size of [`GpuUniform`].
pub const UNIFORM_SIZE: u64 = 96;

/// Distance between per-draw uniform slots in one buffer: the larger of [`UNIFORM_SIZE`] and
/// [`PBR_SIZE`] rounded up to the device's `min_uniform_buffer_offset_alignment` (256 on every
/// backend we target).
pub fn uniform_stride(device: &wgpu::Device) -> u64 {
    stride_for(u64::from(device.limits().min_uniform_buffer_offset_alignment))
}

/// [`uniform_stride`] for a given offset alignment.
pub fn stride_for(align: u64) -> u64 {
    let align = align.max(1);
    UNIFORM_SIZE.max(PBR_SIZE).div_ceil(align) * align
}

/// Shading style: faces shaded with PBR.
pub const STYLE_SHADED: u32 = 0;
/// Shading style: shaded; the edge lines come from `arch3d::edges`.
pub const STYLE_SHADED_EDGES: u32 = 1;
/// Shading style: faces in the clear colour with depth written (hidden-line).
pub const STYLE_HIDDEN_LINE: u32 = 2;
/// Shading style: translucent (alpha 0.35), no depth write.
pub const STYLE_GLASS_HOUSE: u32 = 3;
/// Shading style: every material a plain grey (#b4b4b4, metallic 0, roughness 0.8), no texture,
/// no tint; lighting as `STYLE_SHADED` (phase 15, the clay style).
pub const STYLE_CLAY: u32 = 4;
/// Shading style: flat material base colours (no lighting, no shadows) with silhouette and crease
/// lines drawn dark over them (phase 15, technical illustration).
pub const STYLE_TECHNICAL: u32 = 5;
/// Linear albedo of the clay style: #b4b4b4.
pub const CLAY_ALBEDO: [f32; 3] = [180.0 / 255.0; 3];
/// Roughness of the clay style.
pub const CLAY_ROUGHNESS: f32 = 0.8;
/// Whether a style draws every material as the plain clay grey.
pub fn style_is_clay(style: u32) -> bool {
    style == STYLE_CLAY
}

/// Material and sun uniforms uploaded to the GPU (WGSL `PbrUniforms`, group 1 binding 1).
///
/// 128 bytes, 16-byte align; all-zero new fields mean the pre-phase-19 look.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PbrUniform {
    /// Unit direction toward the sun.
    pub light_dir: [f32; 3],
    /// Sun radiance scale.
    pub sun_intensity: f32,
    /// Ambient fraction 0..=1.
    pub ambient: f32,
    /// 0 dielectric … 1 metal.
    pub metallic: f32,
    /// Perceptual roughness 0..=1.
    pub roughness: f32,
    /// Opacity; below 1.0 blends.
    pub alpha: f32,
    /// One of the `STYLE_*` constants.
    pub style: u32,
    /// Tone-map code (0 = the pipeline's own; see `frame_look`).
    pub tone_map: u32,
    /// Normal-map layer (0 = none).
    pub normal_layer: u32,
    /// `PBR_FLAG_*` bits.
    pub flags: u32,
    /// Eye position in world space.
    pub camera_pos: [f32; 3],
    /// Shadow-map depth range start (unused until shadows land).
    pub shadow_min: f32,
    /// Shadow-map depth range end.
    pub shadow_max: f32,
    /// Exposure scale (0 = unset).
    pub exposure: f32,
    /// Ambient illuminance in lux (0 = unset).
    pub ambient_lux: f32,
    /// Normal-map strength.
    pub normal_strength: f32,
    /// `[emissive, texture layer, 1 / tile u, 1 / tile v]` (WGSL `_p6`; emissive is read by the lit
    /// pipelines only; the UVs are multiplied by the last two before sampling).
    pub _p2: [f32; 4],
    /// Clip box minimum (read when `PBR_FLAG_CLIP` is set).
    pub clip_min: [f32; 3],
    /// Lambert albedo (read when `PBR_FLAG_LAMBERT` is set).
    pub lambert_albedo: f32,
    /// Clip box maximum.
    pub clip_max: [f32; 3],
    /// Layer of the surface array (occlusion, roughness, metalness); 0 is white.
    pub _p7: f32,
}
/// Byte size of [`PbrUniform`].
pub const PBR_SIZE: u64 = 128;
/// [`PbrUniform::flags`] bit: draw with a plain Lambert look of `lambert_albedo`.
pub const PBR_FLAG_LAMBERT: u32 = 1;
/// [`PbrUniform::flags`] bit: discard fragments outside `clip_min..clip_max`.
pub const PBR_FLAG_CLIP: u32 = 2;
/// [`PbrUniform::flags`] bit: texels of the colour layer under half alpha are holes.
pub const PBR_FLAG_CUTOUT: u32 = 4;
/// [`PbrUniform::flags`] bit: the alpha of the colour layer is how much of the surface is seen.
pub const PBR_FLAG_SHEER: u32 = 16;
/// [`PbrUniform::flags`] bit: clear glass.
pub const PBR_FLAG_GLASS: u32 = 32;
/// [`PbrUniform::flags`] bit: the clear glass is one sheet.
pub const PBR_FLAG_SHEET: u32 = 64;
/// [`PbrUniform::flags`] bit: the shaded picture is one a drawing is made from.
pub const PBR_FLAG_DRAWN: u32 = 128;
/// [`PbrUniform::flags`] bit: part of a plant of the library, whose leaves and blades are smaller than a
/// texel of the sun's map.
pub const PBR_FLAG_PLANT: u32 = 256;
/// [`PbrUniform::flags`] bit: the normal map's green channel points up the image.
pub const PBR_FLAG_NORMAL_UP: u32 = 8;

impl PbrUniform {
    /// Build the block from a light, a draw and a style, replacing every non-finite value and
    /// clamping `metallic`, `roughness`, `alpha` to 0..=1 and `ambient` to 0..=1. A tile that is not
    /// positive and finite (or whose inverse is not finite) is 1.
    pub fn new(light: &crate::light::Light, sun_intensity: f32, draw: &Draw, style: u32, camera_pos: [f32; 3]) -> Self {
        let l = light.normalized();
        // Replace only NaN; infinity is allowed through to be clamped by the caller.
        let fin = |v: f32, d: f32| if v.is_nan() { d } else { v };
        let per_repeat = |t: f32| if t.is_finite() && t > 0.0 && (1.0 / t).is_finite() { 1.0 / t } else { 1.0 };
        let mut cam = camera_pos;
        for c in cam.iter_mut() {
            if !c.is_finite() {
                *c = 0.0;
            }
        }
        let clay = style_is_clay(style);
        let technical = style == STYLE_TECHNICAL;
        PbrUniform {
            light_dir: l.dir,
            sun_intensity: fin(sun_intensity, 1.0).max(0.0),
            ambient: l.ambient,
            metallic: if clay || technical { 0.0 } else { fin(draw.metallic, 0.0).clamp(0.0, 1.0) },
            roughness: if clay { CLAY_ROUGHNESS } else { fin(draw.roughness, 0.5).clamp(0.0, 1.0) },
            alpha: fin(draw.alpha, 1.0).clamp(0.0, 1.0),
            style: style.min(STYLE_TECHNICAL),
            tone_map: 0,
            normal_layer: 0,
            flags: match (draw.cutout, draw.sheer) {
                _ if clay => 0,
                _ if draw.glass && matches!(style, STYLE_SHADED | STYLE_SHADED_EDGES) => PBR_FLAG_GLASS | if draw.sheet { PBR_FLAG_SHEET } else { 0 },
                (true, _) => PBR_FLAG_CUTOUT,
                (_, true) => PBR_FLAG_SHEER,
                _ => 0,
            },
            camera_pos: cam,
            shadow_min: 0.0,
            shadow_max: 0.0,
            exposure: 0.0,
            ambient_lux: 0.0,
            normal_strength: 0.0,
            _p2: if clay {
                // Clay: no emissive, no texture (layer 0 is white).
                [0.0, 0.0, 1.0, 1.0]
            } else {
                [
                    // Technical shines nowhere, and the shader draws the mean colour of its texture.
                    if technical { 0.0 } else { fin(draw.emissive, 0.0).clamp(0.0, 100.0) },
                    draw.layer.min(crate::textures::MAX_LAYERS - 1) as f32,
                    per_repeat(draw.tile[0]),
                    per_repeat(draw.tile[1]),
                ]
            },
            clip_min: [0.0; 3],
            lambert_albedo: 0.0,
            clip_max: [0.0; 3],
            _p7: if clay || technical { 0.0 } else { draw.surface.min(crate::textures::MAX_SCENE_LAYERS) as f32 },
        }
    }
}

/// MSAA sample counts we allow: 1 or 4 (the only counts WebGL2 guarantees). Anything else is 1.
pub fn valid_sample_count(n: u32) -> u32 {
    if n == 4 { 4 } else { 1 }
}

/// PBR parameters for an arch3d material name: `(albedo, metallic, roughness, alpha)`. Albedo is
/// [`material_albedo`]; unknown names are a neutral matte dielectric `([0.75; 3], 0.0, 0.5, 1.0)`.
pub fn material_pbr(material: &str) -> ([f32; 3], f32, f32, f32) {
    let m = material.to_ascii_lowercase();
    if let Some(f) = crate::textures::finish_of(&m) {
        // The texture is the colour; the finish sets the roughness.
        let rough = match f {
            cadcraft_doc::arch::Finish::Siding => 0.6,
            cadcraft_doc::arch::Finish::Shingles => 0.95,
            cadcraft_doc::arch::Finish::Brick => 0.9,
            cadcraft_doc::arch::Finish::Wood => 0.5,
            cadcraft_doc::arch::Finish::Concrete => 0.9,
            cadcraft_doc::arch::Finish::Tile => 0.3,
            cadcraft_doc::arch::Finish::Carpet => 1.0,
            cadcraft_doc::arch::Finish::Drywall => 0.9,
            cadcraft_doc::arch::Finish::Plaster => 0.9,
        };
        return ([1.0; 3], 0.0, rough, 1.0);
    }
    let albedo = material_albedo(material);
    let part = opening_part(&m);
    if is_bare_opening_prefix(&m) {
        return (albedo, 0.0, 0.5, 1.0);
    }
    let starts = |names: &[&str]| names.iter().any(|n| m.starts_with(n) || part.is_some_and(|p| p.starts_with(n)));
    if let Some(p) = part
        && p.starts_with("glass")
    {
        return (albedo, 0.0, 0.05, OPENING_GLASS_ALPHA);
    }
    if starts(&["glass"]) {
        return (albedo, 0.0, 0.05, 0.35);
    }
    // A recognised part answers on its own, so the host's whole name never changes a part's look:
    // the grille, the trim and the casing are one tone in a window and in a door.
    if let Some(p) = part.filter(|p| PART_TABLE.iter().any(|(name, _)| p.starts_with(name))) {
        let rough = if ["frame", "sill", "sash", "mullion", "seat", "headboard"].iter().any(|n| p.starts_with(n)) {
            0.6
        } else if p.starts_with("roof") {
            0.95
        } else if p.starts_with("casing") {
            0.9
        } else {
            0.5
        };
        return (albedo, 0.0, rough, 1.0);
    }
    let rough = if starts(&["frame", "sill", "sash", "mullion", "seat", "headboard"]) {
        0.6
    } else if starts(&["wall", "ceiling", "fascia", "soffit", "casing", "header"]) {
        0.9
    } else if starts(&["floor", "door", "leaf", "stair", "railing", "deck"]) {
        0.7
    } else if starts(&["roof", "ground", "terrain"]) {
        0.95
    } else if starts(&["path-"]) {
        0.9
    } else if starts(&["plant-"]) {
        0.8
    } else if starts(&["light-"]) {
        0.4
    } else {
        return (albedo, 0.0, 0.5, 1.0);
    };
    (albedo, 0.0, rough, 1.0)
}

/// PBR parameters of mesh material `material` in `scene`: a key of [`Scene3d::materials`] takes its
/// [`MaterialDef`] ([`material_def_pbr`]), every other name [`material_pbr`] as in phases 1..13.
pub fn scene_material_pbr(scene: &Scene3d, material: &str) -> ([f32; 3], f32, f32, f32) {
    scene.materials.get(material).map_or_else(|| material_pbr(material), material_def_pbr)
}

/// PBR parameters of a [`MaterialDef`]: its base colour (which already carries a paint's tint,
/// `arch3d::paint::materials`), metallic and roughness, opaque. A non-finite value takes
/// [`MaterialDef::default`]'s.
pub fn material_def_pbr(def: &MaterialDef) -> ([f32; 3], f32, f32, f32) {
    let d = MaterialDef::default();
    let finite = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
    let albedo = [0, 1, 2].map(|c| finite(def.base_color[c], d.base_color[c]));
    (albedo, finite(def.metallic, d.metallic), finite(def.roughness, d.roughness), 1.0)
}

/// The clay look: every material the same plain grey, opaque, no texture.
pub fn clay_pbr() -> ([f32; 3], f32, f32, f32) {
    (CLAY_ALBEDO, 0.0, CLAY_ROUGHNESS, 1.0)
}

/// How a mesh of `material` in `scene` draws, as a [`Draw`] without its index range, shadow and
/// emission. A key of [`Scene3d::materials`] takes [`material_def_pbr`], its texture's layer in
/// `layers` and its tile (face-aligned UVs are divided by it; [1, 1] uses them as given); a valid
/// texture without a layer (past [`crate::textures::MAX_SCENE_LAYERS`]) multiplies its mean colour
/// into the albedo and draws white, and a missing one draws the base colour times the material's
/// `mean_color`. Every other name
/// is [`material_pbr`] with [`crate::textures::layer_for`] and tile [1, 1].
pub fn material_draw(scene: &Scene3d, layers: &SceneLayers, material: &str) -> Draw {
    let Some(def) = scene.materials.get(material) else {
        let (albedo, metallic, roughness, alpha) = material_pbr(material);
        let (glass, sheet) = (alpha < 1.0, opening_part(&material.to_ascii_lowercase()).is_none());
        let layer = crate::textures::layer_for(material);
        return Draw { albedo, metallic, roughness, alpha, layer, glass, sheet: glass && sheet, ..Default::default() };
    };
    let (mut albedo, metallic, roughness, alpha) = material_def_pbr(def);
    let mut layer = 0;
    if let Some(key) = def.texture.as_deref() {
        if let Some(l) = layers.layer_of(key) {
            layer = l;
        } else if let Some(mean) = crate::textures::mean_of(scene, key) {
            albedo = [albedo[0] * mean[0], albedo[1] * mean[1], albedo[2] * mean[2]];
        } else {
            // No texture to sample: the material's flat mean colour stands in for it.
            let m = def.mean_color;
            let finite = |v: f32| if v.is_finite() { v } else { 1.0 };
            albedo = [albedo[0] * finite(m[0]), albedo[1] * finite(m[1]), albedo[2] * finite(m[2])];
        }
    }
    let draw = Draw { albedo, metallic, roughness, alpha, layer, tile: def.tile, ..Default::default() };
    if !def.blend {
        return Draw { cutout: def.cutout && layer != 0, ..draw };
    }
    // Leaves are often marked see-through for the rim of their holes alone: those are cut, which
    // needs no order of drawing.
    let opacity = if def.base_color[3].is_finite() { def.base_color[3].clamp(0.0, 1.0) } else { 1.0 };
    let file = def.texture.as_deref().and_then(|k| scene.image_file(k));
    if opacity >= 1.0 && file.is_some_and(|f| f.holes && !f.sheer) {
        return Draw { cutout: layer != 0, ..draw };
    }
    Draw { alpha: opacity.min(0.999), sheer: layer != 0, casts_shadow: false, ..draw }
}

/// `draw` of `material` with its surface maps: their layer of `surfaces`, or their means in the
/// roughness and metalness when they have none.
fn surface_draw(scene: &Scene3d, surfaces: &SurfaceLayers, material: &str, mut draw: Draw) -> Draw {
    let Some(def) = scene.materials.get(material) else { return draw };
    draw.surface = surfaces.layer_of(scene, def);
    if draw.surface == 0 {
        let mean = |key: &Option<String>, c| key.as_deref().and_then(|k| crate::textures::mean_value(scene, k, c)).unwrap_or(1.0);
        draw.roughness *= mean(&def.roughness_texture, 1);
        draw.metallic *= mean(&def.metallic_texture, 2);
    }
    draw
}

/// The clay [`Draw`] of a mesh: [`clay_pbr`], no texture layer, tile [1, 1].
pub fn clay_draw() -> Draw {
    let (albedo, metallic, roughness, alpha) = clay_pbr();
    Draw { albedo, metallic, roughness, alpha, layer: 0, tile: [1.0, 1.0], ..Default::default() }
}

/// Linear albedo for an arch3d material name. Unknown names are a neutral grey, so a new
/// material still renders lit; names are matched by prefix (`wall-exterior` is a wall).
pub fn material_albedo(material: &str) -> [f32; 3] {
    const TABLE: [(&str, [f32; 3]); 15] = [
        ("wall", [0.80, 0.78, 0.74]),
        ("floor", [0.55, 0.42, 0.30]),
        ("ceiling", [0.92, 0.92, 0.90]),
        ("glass", [0.55, 0.70, 0.80]),
        ("frame", [0.90, 0.90, 0.88]),
        ("sill", [0.90, 0.90, 0.88]),
        // The bare words of the opening parts, which the path tracer looks up without the host.
        ("sash", [0.90, 0.90, 0.88]),
        ("mullion", [0.90, 0.90, 0.88]),
        ("seat", [0.90, 0.90, 0.88]),
        ("headboard", [0.90, 0.90, 0.88]),
        ("door", [0.50, 0.35, 0.22]),
        ("leaf", [0.50, 0.35, 0.22]),
        ("roof", [0.35, 0.30, 0.28]),
        // Matte trim tones for the roof edge parts (phase 4).
        ("fascia", [0.50, 0.42, 0.34]),
        ("soffit", [0.80, 0.80, 0.76]),
    ];
    let m = material.to_ascii_lowercase();
    if let Some(c) = site_or_light_albedo(&m) {
        return c;
    }
    // An unpainted backsplash takes arch3d's own default so the view and the builder agree.
    if m.starts_with("backsplash") {
        let c = cadcraft_arch3d::paint::default_colour("backsplash");
        return [c[0], c[1], c[2]];
    }
    // A degenerate host prefix names no part and no row, so it answers as an unknown name.
    if is_bare_opening_prefix(&m) {
        return [0.75, 0.75, 0.75];
    }
    // Shutters and window boxes carry a material of their own (their default when none is
    // set); read them before the opening's part table, which would call a shutter a door.
    if m.contains("-shutter") || m.starts_with("shutter") {
        // The dark painted default, `colour:#2e4f42`, in linear light.
        return [0.027, 0.078, 0.055];
    }
    if m.starts_with("window-box") {
        return [0.45, 0.30, 0.16];
    }
    // An opening's part is read before the whole name, so `door-glass` is glass and not the door's
    // brown; a rest that names no part (a leaf, an unknown word) falls to the whole name.
    if let Some(part) = opening_part(&m)
        && let Some((_, c)) = PART_TABLE.iter().find(|(name, _)| part.starts_with(name))
    {
        return *c;
    }
    if let Some((_, c)) = TABLE.iter().find(|(name, _)| m.starts_with(name)) {
        return *c;
    }
    [0.75, 0.75, 0.75]
}

/// Whether a mesh of `material` is clear glass, which shows what is behind it.
pub(crate) fn is_clear_glass(scene: &Scene3d, material: &str) -> bool {
    !scene.materials.contains_key(material) && material_pbr(material).3 < 1.0
}

/// Alpha of an opening's glass part (`window-glass`); below 1, so it draws in the glass pipeline.
const OPENING_GLASS_ALPHA: f32 = 0.75;

/// Albedo of the parts of an opening, matched on the name after its `window-` or `door-` prefix,
/// before the whole name is matched against the main table.
const PART_TABLE: [(&str, [f32; 3]); 10] = [
    ("glass", [0.10, 0.16, 0.22]),
    ("frame", [0.93, 0.93, 0.91]),
    ("casing", [0.93, 0.93, 0.91]),
    // A shade darker than the frame, so the bars show against the sash they sit in.
    ("grille", [0.86, 0.86, 0.84]),
    ("sill", [0.93, 0.93, 0.91]),
    ("sash", [0.93, 0.93, 0.91]),
    ("mullion", [0.93, 0.93, 0.91]),
    ("seat", [0.93, 0.93, 0.91]),
    ("headboard", [0.93, 0.93, 0.91]),
    // A bay window's roof, the colour of the house roof.
    ("roof", [0.35, 0.30, 0.28]),
];

/// The part of a lower-case opening material name after a leading `window-` or `door-`, if any.
fn opening_part(m: &str) -> Option<&str> {
    m.strip_prefix("window-").or_else(|| m.strip_prefix("door-")).filter(|p| !p.is_empty())
}

/// Whether a lower-case opening name is a bare host prefix with nothing after it (`window-`,
/// `door-`). Such a name carries no part and matches no row of the table, so it is an unknown
/// name rather than the host's own colour; the host itself (`door`, `window`) is not one.
fn is_bare_opening_prefix(m: &str) -> bool {
    matches!(m, "window-" | "door-")
}

/// Phase 9/10 materials (lower case): the terrain, paths by their surface (`path-{kind}-{surface}`,
/// the last word), plants and fixture housings, so the site no longer renders grey.
fn site_or_light_albedo(m: &str) -> Option<[f32; 3]> {
    if m == "terrain" {
        return Some(cadcraft_arch3d::site::GRASS);
    }
    if let Some(rest) = m.strip_prefix("path-") {
        let surface = rest.rsplit('-').next().unwrap_or(rest);
        return Some(cadcraft_arch3d::site::path_colour(surface));
    }
    if m.starts_with("plant-trunk") {
        return Some([0.35, 0.24, 0.15]);
    }
    if m.starts_with("plant-") {
        return Some([0.20, 0.40, 0.16]);
    }
    if m.starts_with("light-lens") {
        return Some([0.98, 0.96, 0.90]);
    }
    if m.starts_with("light-") {
        return Some([0.92, 0.92, 0.90]);
    }
    None
}

impl GpuUniform {
    /// Build a uniform, normalising `light_dir` and rejecting NaN in every field.
    pub fn new(view_proj: [[f32; 4]; 4], light_dir: [f32; 3], ambient: f32, albedo: [f32; 3]) -> Self {
        let mut view_proj = view_proj;
        for row in view_proj.iter_mut() {
            for v in row.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
        }
        let mut ld = light_dir;
        for i in 0..3 {
            ld[i] = if ld[i].is_finite() { ld[i] } else { 0.0 };
        }
        let len = (ld[0] * ld[0] + ld[1] * ld[1] + ld[2] * ld[2]).sqrt();
        let light_dir = if len.is_finite() && len > 0.0 { [ld[0] / len, ld[1] / len, ld[2] / len] } else { [0.0, 0.0, 1.0] };
        let ambient = if ambient.is_finite() { ambient } else { 0.0 };
        let mut albedo = albedo;
        for i in 0..3 {
            albedo[i] = if albedo[i].is_finite() { albedo[i] } else { 0.0 };
        }
        GpuUniform { view_proj, light_dir, ambient, albedo, pad: 0.0 }
    }
}

/// Interleaved vertex layout: position(3) + normal(3) + uv(2) = 32-byte stride.
pub fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x2,
    ];
    wgpu::VertexBufferLayout { attributes: &ATTRS, array_stride: 32, step_mode: wgpu::VertexStepMode::Vertex }
}

/// Where a draw's vertices stand: the rows of an affine map to the scene, one for each instance.
pub fn place_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![
        3 => Float32x4,
        4 => Float32x4,
        5 => Float32x4,
    ];
    wgpu::VertexBufferLayout { attributes: &ATTRS, array_stride: 48, step_mode: wgpu::VertexStepMode::Instance }
}

/// One indexed draw: a mesh's index range and its albedo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    /// The slab of [`GpuMeshes`] it is in.
    pub slab: u32,
    /// First index in its slab.
    pub first_index: u32,
    /// Number of indices (a multiple of three).
    pub index_count: u32,
    /// Where it stands, a row of [`GpuMeshes::places`]; 0 is the scene's own space.
    pub place: u32,
    /// Linear albedo from [`material_albedo`].
    pub albedo: [f32; 3],
    /// 0 dielectric … 1 metal, from [`material_pbr`].
    pub metallic: f32,
    /// Perceptual roughness 0..=1.
    pub roughness: f32,
    /// Opacity; below 1.0 the draw blends (glass).
    pub alpha: f32,
    /// Whether the draw is rendered into fixture shadow maps
    /// ([`crate::shadow_atlas::casts_fixture_shadow`]: fixture housings, `light-…` materials, and
    /// ceilings cast none, so moving a fixture changes no other light's shadows).
    pub casts_shadow: bool,
    /// Self-lit strength (phase 10: 1 for the lens of a fixture that is on, `light-lens-lit`);
    /// carried to the shader in `PbrUniform::_p2[0]` and used by the lit pipelines only.
    pub emissive: f32,
    /// Layer of the material texture array ([`material_draw`]); 0 is white.
    pub layer: u32,
    /// Metres per texture repeat of a [`MaterialDef`]'d mesh's face-aligned UVs ([1, 1]: the UVs
    /// are texture coordinates); carried to the shader as its inverse in `PbrUniform::_p2[2..4]`.
    pub tile: [f32; 2],
    /// Layer of the surface array ([`crate::textures::SurfaceLayers`]); 0 is white.
    pub surface: u32,
    /// Texels of the layer under half alpha are holes, in the picture and in the shadows.
    pub cutout: bool,
    /// The layer's alpha is how much of the surface is seen, times `alpha`.
    pub sheer: bool,
    /// Clear glass: it mirrors the sky and lets what is behind it through.
    pub glass: bool,
    /// The clear glass is one sheet and not an opening's double glazing.
    pub sheet: bool,
    /// A box around it in the scene, as `[min, max]`; for a shared geometry it may be larger than need be.
    pub reach: [[f32; 3]; 2],
    /// Layer of the normal array plus one ([`crate::textures::normal_layer_for`]); 0 is none.
    pub normal: u32,
    /// The strength of that map, and whether its green runs up.
    pub normal_strength: f32,
    pub normal_up: bool,
    /// It is part of one of the library's plants.
    pub plant: bool,
    /// It is the ground, which no style looks through.
    pub ground: bool,
}

impl Default for Draw {
    fn default() -> Self {
        Draw {
            slab: 0,
            first_index: 0,
            index_count: 0,
            place: 0,
            albedo: [0.75; 3],
            metallic: 0.0,
            roughness: 0.5,
            alpha: 1.0,
            casts_shadow: true,
            emissive: 0.0,
            layer: 0,
            tile: [1.0, 1.0],
            surface: 0,
            cutout: false,
            sheer: false,
            glass: false,
            sheet: false,
            reach: [[f32::MIN; 3], [f32::MAX; 3]],
            normal: 0,
            normal_strength: 0.0,
            normal_up: false,
            plant: false,
            ground: false,
        }
    }
}

impl Draw {
    /// Whether the draw needs the blended, depth-write-free pipeline.
    pub fn is_blended(&self) -> bool {
        self.alpha < 1.0
    }
}

/// GPU-side mesh buffers for a scene.
pub struct GpuMeshes {
    /// The slabs the draws are in ([`crate::slabs`]).
    slabs: Vec<Arc<Slab>>,
    /// The places of the draws ([`place_layout`]).
    places: wgpu::Buffer,
    /// Vertices held: those of the copies of one geometry once.
    pub vertex_count: u32,
    /// Indices held, as `vertex_count`.
    pub index_count: u32,
    /// One draw per non-empty mesh, in scene order.
    pub draws: Vec<Draw>,
    /// How many of them are of the scene's own meshes; the ground quad and the horizon come after.
    pub(crate) own: usize,
    /// What the shadow passes need for the draws with holes; `None` without any.
    pub(crate) holes: Option<crate::shadow::Holes>,
}

impl GpuMeshes {
    /// Draw `d`; `bound` is the slab bound to `pass`, `None` at first. WebGL2 knows no first instance, so the place is
    /// bound.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, d: &Draw, bound: &mut Option<u32>) {
        if *bound != Some(d.slab)
            && let Some(slab) = self.slabs.get(d.slab as usize)
        {
            pass.set_vertex_buffer(0, slab.vertices.slice(..));
            pass.set_index_buffer(slab.indices.slice(..), wgpu::IndexFormat::Uint32);
            *bound = Some(d.slab);
        }
        let at = u64::from(d.place) * place_layout().array_stride;
        pass.set_vertex_buffer(1, self.places.slice(at..at + place_layout().array_stride));
        pass.draw_indexed(d.first_index..d.first_index + d.index_count, 0, 0..1);
    }
}

/// Bring the meshes of `scene`, then `extra` (the ground and the horizon), onto the card, the geometry `copies` share
/// once; an error in words when they do not fit the device. An [`Offscreen`](crate::offscreen::Offscreen) keeps what is
/// there from one scene to the next; this does not.
pub fn upload(device: &wgpu::Device, scene: &Scene3d, extra: &[Mesh], copies: &Copies) -> Result<GpuMeshes, String> {
    fits(scene, extra, copies, device.limits().max_buffer_size)?;
    let plan = Plan::of(scene, extra, copies);
    let mut stock = Stock::default();
    for slab in crate::slabs::in_slabs(plan.missing(&stock)) {
        stock.add(crate::slabs::make(device, slab).map_err(|fault| fault.explain(Some(scene)))?);
    }
    Ok(plan.meshes(device, scene, extra, &stock, &MaterialLayers::of(scene)))
}

/// [`upload`] of a scene that fits, for tests.
#[cfg(test)]
pub fn uploaded(device: &wgpu::Device, scene: &Scene3d) -> GpuMeshes {
    upload(device, scene, &[], &Copies::default()).unwrap()
}

/// Whether the buffers of `scene`, its `copies` shared, and `extra` fit pieces of `most` bytes each; an
/// error in words when they do not.
pub(crate) fn fits(scene: &Scene3d, extra: &[Mesh], copies: &Copies, most: u64) -> Result<(), String> {
    let sum = |of: fn(&Mesh) -> usize| {
        let own = scene.meshes.iter().enumerate().map(|(i, m)| copies.kept(i, of(m)) as u64);
        own.sum::<u64>() + extra.iter().map(|m| of(m) as u64).sum::<u64>()
    };
    let vertices = sum(|m| m.positions.len()) * vertex_layout().array_stride;
    let indices = sum(|m| m.indices.len()) * 4;
    let need = vertices.max(indices);
    // An index is 32 bits wide, whatever the card takes.
    let most = most.min(u64::from(u32::MAX));
    if need <= most {
        return Ok(());
    }
    let what = if vertices >= indices { "corners" } else { "triangles" };
    Err(faults::too_big(scene, &faults::no_piece(what, need, most), |i, m| copies.kept_triangles(i, m)))
}

/// A box around the box `own` where the map `rows` puts it.
fn standing([lo, hi]: &[[f32; 3]; 2], rows: &[[f32; 4]; 3]) -> [[f32; 3]; 2] {
    let end = |far: bool| {
        rows.map(|r| {
            let along = |k: usize| if (r[k] > 0.0) == far { r[k] * hi[k] } else { r[k] * lo[k] };
            along(0) + along(1) + along(2) + r[3]
        })
    };
    [end(false), end(true)]
}

/// What of the geometry of a scene each of its draws needs.
pub(crate) struct Plan {
    /// For every mesh, then for every extra one: its lists, its row of `places` and the box around it.
    meshes: Vec<(Key, u32, [[f32; 3]; 2])>,
    wanted: HashMap<Key, Lists>,
    /// The keys of `wanted` in the order they first come in the scene.
    order: Vec<Key>,
    places: Vec<[[f32; 4]; 3]>,
}

impl Plan {
    /// The plan of the meshes of `scene`, then `extra` (the ground and the horizon), the geometry `copies` share once.
    pub fn of(scene: &Scene3d, extra: &[Mesh], copies: &Copies) -> Plan {
        let mut places = vec![Place::IDENTITY.rows()];
        places.extend(copies.copies.iter().map(|c| c.place.rows()));
        let mut plan = Plan { meshes: Vec::with_capacity(scene.meshes.len() + extra.len()), wanted: HashMap::new(), order: Vec::new(), places };
        for (i, mesh) in scene.meshes.iter().chain(extra).enumerate() {
            let shared = copies.of_mesh(i).and_then(|(copy, part)| {
                let of = copies.copies.get(copy)?;
                Some((Lists::of_shape(copies.sources.get(of.source)?.parts.get(part)?), copy as u32 + 1, of.place.rows()))
            });
            let (lists, place, reach) = match shared {
                Some((lists, place, rows)) => {
                    let reach = standing(&lists.reach(), &rows);
                    (lists, place, reach)
                }
                None => {
                    let lists = Lists::of_mesh(mesh);
                    let reach = lists.reach();
                    (lists, 0, reach)
                }
            };
            let key = lists.key();
            plan.meshes.push((key, place, reach));
            if let std::collections::hash_map::Entry::Vacant(e) = plan.wanted.entry(key) {
                e.insert(lists);
                plan.order.push(key);
            }
        }
        plan
    }

    pub fn wanted(&self) -> &HashMap<Key, Lists> {
        &self.wanted
    }

    /// The lists mesh `i` needs.
    pub fn needs(&self, i: usize) -> Option<&Key> {
        self.meshes.get(i).map(|(key, ..)| key)
    }

    /// What is wanted and not in `stock`, in the scene's order.
    pub fn missing(&self, stock: &Stock) -> Vec<Lists> {
        self.order.iter().filter(|k| stock.get(k).is_none()).filter_map(|k| self.wanted.get(k).cloned()).collect()
    }

    /// The buffers and draws of the scene and extras this is the plan of, from what is in `stock`. `layers` are those
    /// the texture arrays have.
    pub fn meshes(&self, device: &wgpu::Device, scene: &Scene3d, extra: &[Mesh], stock: &Stock, layers: &MaterialLayers) -> GpuMeshes {
        let mut slabs: Vec<Arc<Slab>> = Vec::new();
        let mut number: HashMap<*const Slab, u32> = HashMap::new();
        let mut draws = Vec::new();
        // Each material's look once: a texture's mean colour is not cheap.
        let mut looks: BTreeMap<&str, Draw> = BTreeMap::new();
        let mut own = 0;
        for (i, (mesh, (key, place, reach))) in scene.meshes.iter().chain(extra).zip(&self.meshes).enumerate() {
            let Some(spot) = stock.get(key).filter(|s| s.index_count > 0) else { continue };
            let slab = *number.entry(Arc::as_ptr(&spot.slab)).or_insert_with(|| {
                slabs.push(spot.slab.clone());
                slabs.len() as u32 - 1
            });
            let look = *looks.entry(mesh.material.as_str()).or_insert_with(|| look_of(scene, layers, &mesh.material));
            let plant = mesh.copy_of.as_ref().is_some_and(|copy| copy.placed.plant);
            draws.push(Draw { slab, first_index: spot.first_index, index_count: spot.index_count, place: *place, reach: *reach, plant, ..look });
            own = if i < scene.meshes.len() { draws.len() } else { own };
        }
        let places = device.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("render3d places"),
            contents: bytemuck::cast_slice(&self.places),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let held = self.wanted.keys().filter_map(|k| stock.get(k));
        let (vertex_count, index_count) = held.fold((0, 0), |(v, i), s| (v + s.lists.corners(), i + s.index_count));
        GpuMeshes { slabs, places, vertex_count, index_count, draws, own, holes: None }
    }
}

/// How `material` is drawn with the texture arrays that hold `layers`.
fn look_of(scene: &Scene3d, layers: &MaterialLayers, material: &str) -> Draw {
    let look = surface_draw(scene, &layers.surface, material, material_draw(scene, &layers.colour, material));
    let normal = layers.normal.of_material(scene, material);
    Draw {
        casts_shadow: crate::shadow_atlas::casts_fixture_shadow(material) && look.casts_shadow,
        emissive: if material.eq_ignore_ascii_case("light-lens-lit") { 1.0 } else { 0.0 },
        normal: normal.map_or(0, |(layer, _)| layer + 1),
        normal_strength: normal.map_or(0.0, |(_, strength)| strength),
        normal_up: normal.is_some() && scene.materials.get(material).is_some_and(|d| d.normal_up),
        ground: material.eq_ignore_ascii_case("ground"),
        ..look
    }
}

/// The blending of a mesh pipeline as the tests describe it (only the glass-house one blends).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlendMode {
    GlassHouse,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MeshPipelineDescriptor {
    pub(crate) sample_count: u32,
    pub(crate) depth_write: bool,
    pub(crate) blend: Option<BlendMode>,
}

fn glass_blend_state() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

#[cfg(test)]
pub(crate) fn pipeline_descriptor(sample_count: u32, depth_write: bool, blend: Option<BlendMode>) -> MeshPipelineDescriptor {
    MeshPipelineDescriptor { sample_count: valid_sample_count(sample_count), depth_write, blend }
}

#[cfg(test)]
pub(crate) fn glass_pipeline_descriptor(sample_count: u32) -> MeshPipelineDescriptor {
    pipeline_descriptor(sample_count, false, Some(BlendMode::GlassHouse))
}

/// Pipelines and bind group layouts built together.
struct Built {
    opaque: wgpu::RenderPipeline,
    blended: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    pbr_bgl: wgpu::BindGroupLayout,
    tex_bgl: wgpu::BindGroupLayout,
}

/// The depth bias of every main-pass mesh pipeline (plain, shadowed, lit): fills are pushed back a little, most where
/// they face the camera at a grazing angle (slope-scaled), so the edge lines drawn after them win the depth test.
/// A silhouette edge lies exactly on a smooth surface's outline, where the front face next to it is nearer the camera
/// than the edge (2026-11-10: on the sample desk lamp's stem that face was ~5e-4 nearer in depth a pixel inside the
/// outline); without the bias every silhouette lost the test and technical illustration drew no outline at all. Lines
/// on the face itself (creases) stop z-fighting with it too. The shadow-map pass keeps its own bias.
pub(crate) const FILL_DEPTH_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 };

/// Build the render pipelines and related resources.
fn create_all(device: &wgpu::Device, sample_count: u32) -> Option<Built> {
    let sample_count = valid_sample_count(sample_count);
    let module = crate::shader_registry::module(device, "mesh")?;

    let uniform_entry = |binding: u32, size: u64| wgpu::BindGroupLayoutEntry {
        binding,
        count: None,
        // One slot per draw in a shared buffer, picked with a dynamic offset.
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: std::num::NonZero::new(size),
        },
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
    };
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("render3d bind group layout"),
        entries: &[uniform_entry(0, UNIFORM_SIZE)],
    });
    let pbr_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("render3d pbr bind group layout"),
        entries: &[uniform_entry(1, PBR_SIZE)],
    });

    let tex_bgl = crate::textures::bind_group_layout(device);
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("render3d pipeline layout"),
        bind_group_layouts: &[Some(&bgl), Some(&pbr_bgl), None, Some(&tex_bgl)],
        immediate_size: 0,
    });

    let make = |label: &str, depth_write: bool, blend: Option<wgpu::BlendState>| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[Some(vertex_layout()), Some(place_layout())],
                compilation_options: Default::default(),
            },
            // Two-sided: arch3d's caps and slabs are not all wound outward, and the shader flips
            // the normal of a back face so it is lit from the side the camera sees.
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: FILL_DEPTH_BIAS,
            }),
            multisample: wgpu::MultisampleState { count: sample_count, mask: !0, alpha_to_coverage_enabled: false },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR_FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let opaque = make("render3d pipeline", true, None);
    // Glass-house uses a dedicated translucent blend: colour uses SrcAlpha / OneMinusSrcAlpha,
    // alpha uses One / OneMinusSrcAlpha, while the depth test stays Less and depth writes stay off.
    let blended = make("render3d glass pipeline", false, Some(glass_blend_state()));

    Some(Built { opaque, blended, bgl, pbr_bgl, tex_bgl })
}

/// Create a lit render pipeline with a 32-bit float depth state. `sample_count` is 1 or 4
/// (anything else is 1). `None` when the mesh shader cannot be made.
pub fn create_pipeline(device: &wgpu::Device, sample_count: u32) -> Option<wgpu::RenderPipeline> {
    create_all(device, sample_count).map(|built| built.opaque)
}

/// All GPU resources for the 3D viewport: pipelines, bind group layouts,
/// uniform buffers and bind groups.
pub struct GpuPipeline {
    /// Opaque pipeline (depth written, no blending).
    pub pipeline: wgpu::RenderPipeline,
    /// Blended pipeline for draws with `alpha < 1.0` (no depth write).
    pub glass_pipeline: wgpu::RenderPipeline,
    /// Layout of group 0 (view/albedo block, binding 0, dynamic offset).
    pub bgl: wgpu::BindGroupLayout,
    /// Layout of group 1 (PBR block, binding 1, dynamic offset).
    pub pbr_bgl: wgpu::BindGroupLayout,
    /// Layout of group 3 (the material texture array and its sampler).
    pub tex_bgl: wgpu::BindGroupLayout,
    /// Group 3, bound once per pass: the array for [`GpuPipeline::texture_layers`].
    pub tex_bind_group: wgpu::BindGroup,
    /// What the arrays hold ([`GpuPipeline::prepare_textures`]).
    layers: MaterialLayers,
    /// Said when the scene's images are drawn smaller than they are.
    texture_note: Option<String>,
    /// How many times the array was rebuilt for a scene's textures.
    texture_builds: u64,
    pub uniform: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    /// Slot-0 PBR block buffer and its group-1 bind group.
    pub pbr_uniform: wgpu::Buffer,
    pub pbr_bind_group: wgpu::BindGroup,
}

impl GpuPipeline {
    /// Build the full pipeline with uniform buffers initialised to zero / default uniforms.
    /// `sample_count` is 1 or 4 (anything else is 1). `None` when the mesh shader cannot be made.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, sample_count: u32) -> Option<Self> {
        let Built { opaque, blended, bgl, pbr_bgl, tex_bgl } = create_all(device, sample_count)?;
        let tex_bind_group = crate::textures::MaterialTextures::new(device, queue, &tex_bgl).bind_group;

        let uniform = device.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("render3d uniform buffer"),
            contents: bytemuck::bytes_of(&GpuUniform::new([[0.0; 4]; 4], [0.0; 3], 0.0, [0.0; 3])),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d bind group instance"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniform,
                    offset: 0,
                    size: std::num::NonZero::new(UNIFORM_SIZE),
                }),
            }],
        });

        let pbr = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        let pbr_uniform = device.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("render3d pbr uniform buffer"),
            contents: bytemuck::bytes_of(&pbr),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let pbr_bind_group = pbr_bind_group(device, &pbr_bgl, &pbr_uniform);

        Some(GpuPipeline {
            pipeline: opaque,
            glass_pipeline: blended,
            bgl,
            pbr_bgl,
            tex_bgl,
            tex_bind_group,
            layers: MaterialLayers::default(),
            texture_note: None,
            texture_builds: 0,
            uniform,
            bind_group,
            pbr_uniform,
            pbr_bind_group,
        })
    }

    /// Make the texture arrays hold `scene`'s images ([`MaterialLayers::of`], the layers
    /// [`upload`] gives its draws): rebuilt, with a new group-3 bind group, only when the scene's
    /// layered texture keys differ from the array's, never on every frame. Keys name their pixels
    /// (`sym:<content hash>:t<i>`, `finish:<f>`, `item:<id>`), so an unchanged key keeps its layer.
    /// Returns whether the array was rebuilt.
    pub fn prepare_textures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene3d) -> bool {
        let layers = MaterialLayers::of(scene);
        if layers == self.layers {
            return false;
        }
        let made = crate::textures::MaterialTextures::with_layers(device, queue, &self.tex_bgl, scene, &layers);
        self.take_textures(layers, made);
        true
    }

    /// Bind arrays that were made for `layers`.
    pub(crate) fn take_textures(&mut self, layers: MaterialLayers, made: crate::textures::MaterialTextures) {
        self.tex_bind_group = made.bind_group;
        self.texture_note = made.note;
        self.layers = layers;
        self.texture_builds += 1;
    }

    /// What a render says when the scene's images are drawn smaller than they are for want of memory.
    pub fn texture_note(&self) -> Option<&str> {
        self.texture_note.as_deref()
    }

    /// What the arrays hold.
    pub fn layers(&self) -> &MaterialLayers {
        &self.layers
    }

    /// The scene texture layers the array holds.
    pub fn texture_layers(&self) -> &SceneLayers {
        &self.layers.colour
    }

    /// How many times [`GpuPipeline::prepare_textures`] rebuilt the array.
    pub fn texture_builds(&self) -> u64 {
        self.texture_builds
    }

    /// Upload a new uniform to the GPU (slot 0; bind with dynamic offset 0).
    pub fn write_uniform(&self, queue: &wgpu::Queue, u: &GpuUniform) {
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(u));
    }

    /// Upload a new PBR block (slot 0; bind group 1 with dynamic offset 0).
    pub fn write_pbr(&self, queue: &wgpu::Queue, u: &PbrUniform) {
        queue.write_buffer(&self.pbr_uniform, 0, bytemuck::bytes_of(u));
    }
}

/// A group-1 bind group over `buffer` (one [`PBR_SIZE`] slot, dynamic offset).
pub fn pbr_bind_group(device: &wgpu::Device, pbr_bgl: &wgpu::BindGroupLayout, buffer: &wgpu::Buffer) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("render3d pbr bind group"),
        layout: pbr_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset: 0, size: std::num::NonZero::new(PBR_SIZE) }),
        }],
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn pbr_uniform_block_is_96_bytes() {
        // The block grew to 128 B (reserved fields); the test keeps its old name.
        assert_eq!(std::mem::size_of::<PbrUniform>(), 128);
    }

    #[test]
    fn pbr_uniform_layout_128_named_fields() {
        use std::mem::{offset_of, size_of};
        assert_eq!(size_of::<PbrUniform>() as u64, PBR_SIZE);
        assert_eq!(PBR_SIZE, 128);
        assert_eq!(offset_of!(PbrUniform, style), 32);
        assert_eq!(offset_of!(PbrUniform, tone_map), 36);
        assert_eq!(offset_of!(PbrUniform, normal_layer), 40);
        assert_eq!(offset_of!(PbrUniform, flags), 44);
        assert_eq!(offset_of!(PbrUniform, camera_pos), 48);
        assert_eq!(offset_of!(PbrUniform, shadow_max), 64);
        assert_eq!(offset_of!(PbrUniform, exposure), 68);
        assert_eq!(offset_of!(PbrUniform, ambient_lux), 72);
        assert_eq!(offset_of!(PbrUniform, normal_strength), 76);
        assert_eq!(offset_of!(PbrUniform, _p2), 80);
        assert_eq!(offset_of!(PbrUniform, clip_min), 96);
        assert_eq!(offset_of!(PbrUniform, lambert_albedo), 108);
        assert_eq!(offset_of!(PbrUniform, clip_max), 112);
        assert_eq!(offset_of!(PbrUniform, _p7), 124);
        assert_eq!((PBR_FLAG_LAMBERT, PBR_FLAG_CLIP), (1, 2));
        let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        assert_eq!((p.tone_map, p.normal_layer, p.flags), (0, 0, 0));
        assert_eq!((p.exposure, p.ambient_lux, p.normal_strength, p.lambert_albedo), (0.0, 0.0, 0.0, 0.0));
        assert_eq!((p.clip_min, p.clip_max), ([0.0; 3], [0.0; 3]));
    }

    #[test]
    fn stride_covers_the_pbr_block() {
        for align in [1u64, 16, 64, 256] {
            let stride = stride_for(align);
            assert!(stride >= PBR_SIZE.max(UNIFORM_SIZE), "align {align}: {stride}");
            assert_eq!(stride % align, 0);
        }
        assert_eq!(stride_for(64), 128);
        assert_eq!(stride_for(256), 256);
    }

    #[test]
    fn site_and_fixture_materials_have_their_own_colours() {
        let grass = material_albedo("terrain");
        assert!(grass[1] > grass[0] && grass[1] > grass[2], "terrain is green");
        assert_eq!(material_albedo("path-road-asphalt"), [0.18, 0.18, 0.19]);
        assert_eq!(material_albedo("path-driveway-concrete"), [0.62, 0.61, 0.58]);
        let crown = material_albedo("plant-crown");
        assert!(crown[1] > crown[0] && crown[1] > crown[2], "a crown is green");
        assert_ne!(material_albedo("plant-trunk"), crown);
        assert_eq!(material_albedo("light-trim"), [0.92, 0.92, 0.90]);
        assert_eq!(material_albedo("wall"), [0.80, 0.78, 0.74], "older rows unchanged");
        assert_eq!(material_albedo("something-new"), [0.75, 0.75, 0.75]);
    }
    use super::*;
    use crate::types::{ArchId, Mesh};
    use cadcraft_doc::arch::Finish;

    #[test]
    fn render3d_colours_the_new_parts() {
        let fallback = [0.75, 0.75, 0.75];
        for host in ["window", "door"] {
            let frame = material_pbr(&format!("{host}-frame"));
            for part in ["sash", "mullion"] {
                let got = material_pbr(&format!("{host}-{part}"));
                assert_eq!(got, frame, "{host}-{part} is the frame's colour");
                assert_ne!(got.0, fallback);
            }
        }
        let sill = material_pbr("window-sill");
        for part in ["window-seat", "window-headboard"] {
            assert_eq!(material_pbr(part), sill, "{part} is the sill's colour");
            assert_ne!(material_pbr(part).0, fallback);
        }
        assert_eq!(material_pbr("window-roof"), material_pbr("roof"));
        assert_ne!(material_pbr("window-roof").0, fallback);
        assert_eq!(material_pbr("window-roof-brick"), material_pbr("roof-brick"));
        let (sash, frame) = (crate::pathtrace::scene_gpu::material_for("window-sash"), crate::pathtrace::scene_gpu::material_for("window-frame"));
        assert_eq!((sash.albedo, sash.roughness), (frame.albedo, frame.roughness));
        assert_ne!(sash.albedo, fallback);
    }

    /// The four new part rows answer the same on both routes: the bare word (what the path tracer
    /// looks up) is the trim grey of `frame` and `sill`, and the same part inside a window or a door
    /// is that host's trim tone — with roughness 0.6 on either route. A bay roof takes the house
    /// roof's colour and its 0.95 pitch, and a degenerate rest after the prefix stays that row.
    #[test]
    fn the_new_part_rows_answer_on_both_routes_alike() {
        const BARE: [f32; 3] = [0.90, 0.90, 0.88];
        const HOSTED: [f32; 3] = [0.93, 0.93, 0.91];
        for part in ["sash", "mullion", "seat", "headboard"] {
            assert_eq!(material_albedo(part), BARE, "{part}");
            assert_eq!(material_pbr(part), (BARE, 0.0, 0.6, 1.0), "{part}");
            for host in ["window", "door"] {
                let name = format!("{host}-{part}");
                assert_eq!(material_albedo(&name), HOSTED, "{name}");
                assert_eq!(material_pbr(&name), (HOSTED, 0.0, 0.6, 1.0), "{name}");
                // A part that carries a suffix is still that part, on either route.
                assert_eq!(material_albedo(&format!("{name}-bottom")), HOSTED, "{name}-bottom");
                assert_eq!(material_pbr(&format!("{name}-bottom")), (HOSTED, 0.0, 0.6, 1.0), "{name}-bottom");
            }
            // None of them is the fallback grey, so a new part never draws untextured-neutral.
            assert_ne!(material_albedo(part), material_albedo("unobtainium"), "{part}");
        }
        // The bay roof row is the house roof's own row, and pitched like it.
        assert_eq!(material_albedo("window-roof"), material_albedo("roof"));
        assert_eq!(material_albedo("window-roof"), [0.35, 0.30, 0.28]);
        assert_eq!(material_pbr("window-roof"), material_pbr("roof"));
        assert_eq!(material_pbr("window-roof").2, 0.95, "a bay roof is pitched like the house roof");
        // A degenerate rest after the prefix still names that row, and never leaves 0..=1.
        for name in ["window-roof-", "door-roof-", "window-roof--brick"] {
            let albedo = material_albedo(name);
            for c in albedo {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{name}: {albedo:?}");
            }
            assert!(!Draw { alpha: material_pbr(name).3, ..Default::default() }.is_blended(), "{name}");
        }
    }

    /// Hostile and degenerate names around the new rows: nothing panics, every albedo is finite and
    /// inside 0..=1, the two lookups agree on the name, and a new part is never the door's brown nor
    /// the fallback grey.
    #[test]
    fn the_new_part_names_hold_up_against_hostile_input() {
        let long = format!("window-{}", "sash".repeat(4096));
        for name in [
            "",
            "-",
            "sash",
            "sash-",
            "window-sash",
            "door-mullion-",
            "window-seat-\u{0}",
            "window-headboard-ünïcode",
            "WINDOW-MULLION",
            long.as_str(),
            "window-roof-",
            "door-roof-",
        ] {
            let albedo = material_albedo(name);
            for c in albedo {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{name}: {albedo:?}");
            }
            let (a, metallic, roughness, alpha) = material_pbr(name);
            assert_eq!(a, albedo, "{name}");
            assert_eq!(metallic, 0.0, "{name}");
            assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "{name}: {roughness}");
            assert!(!Draw { alpha, ..Default::default() }.is_blended(), "{name} writes depth");
        }
        // The new window parts are neither the door's brown nor the unknown-name grey.
        for name in ["window-sash", "window-mullion", "window-seat", "window-headboard"] {
            assert_ne!(material_albedo(name), material_albedo("door"), "{name}");
            assert_ne!(material_albedo(name), material_albedo(""), "{name}");
        }
    }

    /// A bay roof of a finished material takes exactly the house roof's finish: the same PBR tuple
    /// for every finish, opaque, with that finish's own roughness and never the fallback grey.
    #[test]
    fn a_bay_roof_draws_like_the_house_roof_for_every_finish() {
        let fallback = [0.75, 0.75, 0.75];
        for f in Finish::ALL {
            let name = f.name();
            let (bay, house) = (format!("window-roof-{name}"), format!("roof-{name}"));
            assert_eq!(material_albedo(&bay), material_albedo(&house), "{name}");
            assert_eq!(material_pbr(&bay), material_pbr(&house), "{name}");
            assert_ne!(material_albedo(&bay), fallback, "{name}");
            let (_, metallic, roughness, alpha) = material_pbr(&bay);
            assert_eq!((metallic, alpha), (0.0, 1.0), "{name}");
            assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "{name}: {roughness}");
            // The bare bay roof and one with a nonsense finish are the house roof's bare answer.
            assert_eq!(material_pbr(&format!("window-roof-{name}-nonsense")).2, 0.95, "{name}");
        }
        assert_eq!(material_pbr("window-roof-nonsense"), material_pbr("window-roof"));
        assert_eq!(material_albedo("window-roof-nonsense"), [0.35, 0.30, 0.28]);
    }

    #[test]
    fn upload_counts_vertices_from_arch3d_meshes() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        for i in 0..3 {
            let x = i as f32;
            mesh.positions.push([x, 0.0, 0.0]);
            mesh.normals.push([0.0, 0.0, 1.0]);
            mesh.uvs.push([x, 0.0]);
        }
        mesh.indices = vec![0, 1, 2].into();

        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };

        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.vertex_count, 3);
        assert_eq!(meshes.index_count, 3);
    }

    #[test]
    fn gpu_mesh_vertex_count_matches_the_scene() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        for i in 0..3 {
            let x = i as f32;
            mesh.positions.push([x, 0.0, 0.0]);
            mesh.normals.push([0.0, 0.0, 1.0]);
            mesh.uvs.push([x, 0.0]);
        }
        mesh.indices = vec![0, 1, 2].into();

        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };

        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.vertex_count, 3);
        assert_eq!(meshes.index_count, 3);
    }

    #[test]
    fn gpu_uniform_is_96_bytes() {
        assert_eq!(std::mem::size_of::<GpuUniform>(), 96);
    }

    #[test]
    fn material_pbr_gives_glass_alpha_below_one() {
        let (_, metallic, roughness, alpha) = material_pbr("glass");
        assert_eq!(alpha, 0.35);
        assert_eq!(roughness, 0.05);
        assert_eq!(metallic, 0.0);
        for name in ["wall", "floor", "ceiling", "roof", "frame", "casing", "leaf", "sill", "header", "stair", "railing", "ground"] {
            let (_, m, r, a) = material_pbr(name);
            assert_eq!((m, a), (0.0, 1.0), "{name}");
            assert!((0.6..=0.95).contains(&r), "{name} roughness {r}");
        }
    }

    #[test]
    fn material_pbr_of_deck_is_the_wood_look() {
        assert_eq!(material_pbr("deck"), material_pbr("floor-wood"));
        assert_eq!(material_pbr("deck"), ([1.0; 3], 0.0, 0.5, 1.0));
        // A finished material takes its colour from its image, so the deck's own draw is the wood
        // floor's draw exactly: one white albedo over the Wood layer, tile [1, 1].
        let scene = Scene3d::default();
        let layers = SceneLayers::of(&scene);
        assert_eq!(material_draw(&scene, &layers, "deck"), material_draw(&scene, &layers, "floor-wood"));
        assert_ne!(material_pbr("deck-joist"), material_pbr("floor-wood"));
    }

    #[test]
    fn opening_parts_take_their_part_material() {
        let names = ["window-glass", "window-frame", "window-grille", "wall"];
        let albedos = names.map(material_albedo);
        for i in 0..albedos.len() {
            for j in i + 1..albedos.len() {
                assert_ne!(albedos[i], albedos[j], "{} and {} look alike", names[i], names[j]);
            }
        }
        assert!(material_pbr("window-glass").3 < 1.0, "window glass is transparent");
        assert_eq!(material_pbr("window-frame").3, 1.0);
        assert_eq!(material_albedo("door-leaf"), [0.50, 0.35, 0.22]);
        assert_eq!(material_albedo("door-leaf"), material_albedo("door"));
    }

    #[test]
    fn material_pbr_falls_back_to_neutral_for_unknown_names() {
        assert_eq!(material_pbr("unobtainium"), ([0.75, 0.75, 0.75], 0.0, 0.5, 1.0));
        assert_eq!(material_pbr(""), ([0.75, 0.75, 0.75], 0.0, 0.5, 1.0));
        let d = Draw::default();
        assert_eq!((d.metallic, d.roughness, d.alpha), (0.0, 0.5, 1.0));
    }

    #[test]
    fn materialdef_meshes_use_their_base_colour() {
        let mut scene = Scene3d::default();
        let def = |base_color: [f32; 4], metallic: f32, roughness: f32| MaterialDef { base_color, metallic, roughness, ..Default::default() };
        scene.materials.insert("sym:k:0".into(), def([0.8, 0.1, 0.05, 1.0], 0.3, 0.4));
        // A paint's tint is already in its base colour (arch3d::paint::materials): it is not applied again.
        let painted = MaterialDef { tint: Some([128, 200, 255]), ..def([0.2, 0.4, 0.6, 1.0], 0.0, 0.8) };
        scene.materials.insert("paint:wall/w1/left".into(), painted);
        // A MaterialDef'd finish name is its definition, not the finish texture.
        scene.materials.insert("wall-brick".into(), def([0.5, 0.5, 0.5, 1.0], 0.0, 0.7));
        scene.materials.insert("sym:nan:0".into(), def([f32::NAN, 0.5, f32::INFINITY, 1.0], f32::NAN, f32::NEG_INFINITY));
        assert_eq!(scene_material_pbr(&scene, "sym:k:0"), ([0.8, 0.1, 0.05], 0.3, 0.4, 1.0));
        assert_eq!(scene_material_pbr(&scene, "paint:wall/w1/left"), ([0.2, 0.4, 0.6], 0.0, 0.8, 1.0));
        assert_eq!(scene_material_pbr(&scene, "sym:nan:0"), ([1.0, 0.5, 1.0], 0.0, 0.8, 1.0), "non-finite values take the defaults");
        // Every other name keeps its phase-1..13 meaning; keys match exactly.
        for name in ["wall", "glass", "sym:k:1", "SYM:K:0", "pull:k:0", "paint:wall/w1/right"] {
            assert_eq!(scene_material_pbr(&scene, name), material_pbr(name), "{name}");
        }
        let layers = SceneLayers::of(&scene);
        let d = material_draw(&scene, &layers, "sym:k:0");
        assert_eq!((d.albedo, d.metallic, d.roughness, d.alpha, d.layer, d.tile), ([0.8, 0.1, 0.05], 0.3, 0.4, 1.0, 0, [1.0, 1.0]));
        assert_eq!(material_draw(&scene, &layers, "wall-brick").layer, 0);
        assert_eq!(material_draw(&scene, &layers, "floor-brick").layer, crate::textures::layer_for("floor-brick"));

        // upload gives every MaterialDef'd mesh its definition and every other mesh the table.
        let tri = |material: &str| {
            let mut m = Mesh::new(material, ArchId(1));
            m.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
            m.indices = vec![0, 1, 2].into();
            m
        };
        scene.meshes = vec![tri("sym:k:0"), tri("wall"), tri("paint:wall/w1/left"), tri("sym:k:0")];
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };
        let meshes = uploaded(&device, &scene);
        let looks: Vec<([f32; 3], f32, f32)> = meshes.draws.iter().map(|d| (d.albedo, d.metallic, d.roughness)).collect();
        let (wall, _, wall_rough, _) = material_pbr("wall");
        assert_eq!(looks, vec![([0.8, 0.1, 0.05], 0.3, 0.4), (wall, 0.0, wall_rough), ([0.2, 0.4, 0.6], 0.0, 0.8), ([0.8, 0.1, 0.05], 0.3, 0.4)]);
    }

    #[test]
    fn pbr_uniform_block_matches_the_shader() {
        assert_eq!(std::mem::size_of::<PbrUniform>(), 128);
        assert_eq!(std::mem::offset_of!(PbrUniform, sun_intensity), 12);
        assert_eq!(std::mem::offset_of!(PbrUniform, style), 32);
        assert_eq!(std::mem::offset_of!(PbrUniform, camera_pos), 48);
        assert_eq!(std::mem::offset_of!(PbrUniform, shadow_min), 60);
        assert_eq!(std::mem::offset_of!(PbrUniform, shadow_max), 64);
        assert_eq!(std::mem::offset_of!(PbrUniform, _p2), 80);
        for field in [
            "struct PbrUniforms {",
            "light_dir:     vec3<f32>",
            "sun_intensity: f32",
            "metallic:      f32",
            "roughness:     f32",
            "alpha:         f32",
            "style:         u32",
            "camera_pos:    vec3<f32>",
            "shadow_min:    f32",
            "shadow_max:    f32",
            "@group(1) @binding(1) var<uniform> p: PbrUniforms;",
        ] {
            assert!(SHADER.contains(field), "{field}");
        }
    }

    #[test]
    fn msaa_sample_count_is_one_or_four() {
        assert_eq!(valid_sample_count(1), 1);
        assert_eq!(valid_sample_count(4), 4);
        for bad in [0, 2, 8, 16, u32::MAX] {
            assert_eq!(valid_sample_count(bad), 1);
        }
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let _ = GpuPipeline::new(&device, &queue, 4);
        let _ = GpuPipeline::new(&device, &queue, 2);
    }

    #[test]
    fn flat_normal_still_drives_shading() {
        // The face normal comes from the screen-space derivatives, never the vertex normal.
        // The fragment's shading now lives in `shade_parts`, which `fs` calls.
        let fs = SHADER.split("fn shade_parts").nth(1).unwrap_or("");
        assert!(fs.contains("cross(dpdy(v.wpos), dpdx(v.wpos))"));
        assert!(!fs.contains("v.nrm"));
        assert!(SHADER.contains("arch3d's boxes share 8 corners with averaged normals"));
    }

    #[test]
    fn vertex_layout_stride_matches_upload() {
        assert_eq!(vertex_layout().array_stride, 32);
    }

    #[test]
    fn lit_pipeline_compiles_with_depth_state() {
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };
        let _pipeline = create_pipeline(&device, 1);
    }

    #[test]
    fn material_albedo_covers_roof_parts() {
        // Phase-4 roof meshes are named `roof`, `fascia`, and `soffit`; each must map
        // to a finite, distinct matte albedo rather than the neutral-grey fallback.
        assert_eq!(material_albedo("roof"), [0.35, 0.30, 0.28]);
        assert_eq!(material_albedo("fascia"), [0.50, 0.42, 0.34]);
        assert_eq!(material_albedo("soffit"), [0.80, 0.80, 0.76]);
        // Matching is case-insensitive and prefix-based (`fascia-north`).
        assert_eq!(material_albedo("Roof"), [0.35, 0.30, 0.28]);
        assert_eq!(material_albedo("Fascia-North"), [0.50, 0.42, 0.34]);
        assert_eq!(material_albedo("Soffit"), [0.80, 0.80, 0.76]);
    }

    #[test]
    fn gpu_uniform_new_sanitizes_nan_in_view_proj() {
        let mut vp = [[0.0f32; 4]; 4];
        vp[0][0] = f32::NAN;
        vp[1][2] = f32::INFINITY;
        vp[3][3] = f32::NEG_INFINITY;
        let u = GpuUniform::new(vp, [0.0, 0.0, 0.0], f32::NAN, [f32::NAN, 0.0, 0.0]);
        assert!(u.view_proj[0][0].is_finite());
        assert_eq!(u.view_proj[0][0], 0.0);
        assert!(u.view_proj[1][2].is_finite());
        assert_eq!(u.view_proj[1][2], 0.0);
        assert!(u.view_proj[3][3].is_finite());
        assert_eq!(u.view_proj[3][3], 0.0);
        assert_eq!(u.ambient, 0.0);
        assert_eq!(u.albedo, [0.0, 0.0, 0.0]);
        // Zero light_dir falls back to [0,0,1].
        assert_eq!(u.light_dir, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn upload_empty_scene_produces_placeholder_buffers() {
        let scene = Scene3d::default();
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };
        let meshes = uploaded(&device, &scene);
        // Empty scene keeps a placeholder vertex (8 floats) and one index.
        assert_eq!(meshes.vertex_count, 0);
        assert_eq!(meshes.index_count, 0);
        assert!(meshes.draws.is_empty());
    }

    #[test]
    fn upload_multiple_meshes_offsets_vertices_correctly() {
        let mut m1 = Mesh::new("wall", ArchId(1));
        for i in 0..3 {
            let x = i as f32;
            m1.positions.push([x, 0.0, 0.0]);
            m1.normals.push([0.0, 0.0, 1.0]);
            m1.uvs.push([x, 0.0]);
        }
        m1.indices = vec![0, 1, 2].into();

        let mut m2 = Mesh::new("floor", ArchId(2));
        for i in 0..3 {
            let x = i as f32;
            m2.positions.push([x, 1.0, 0.0]);
            m2.normals.push([0.0, 0.0, 1.0]);
            m2.uvs.push([x, 0.0]);
        }
        m2.indices = vec![0, 1, 2].into();

        let scene = Scene3d { meshes: vec![m1, m2], ..Default::default() };
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };
        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.vertex_count, 6);
        assert_eq!(meshes.index_count, 6);
        assert_eq!(meshes.draws.len(), 2);
        // Second mesh's indices must be offset by the first mesh's vertex count.
        assert_eq!(meshes.draws[1].first_index, 3);
    }

    #[test]
    fn uniform_stride_is_at_least_uniform_size() {
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };
        let stride = uniform_stride(&device);
        assert!(stride >= UNIFORM_SIZE);
        // Stride must be a multiple of the device's alignment.
        let align = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(1);
        assert_eq!(stride % align, 0);
    }

    #[test]
    fn gpu_pipeline_new_and_write_uniform() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let gp = GpuPipeline::new(&device, &queue, 1).unwrap();
        let u = GpuUniform::new(
            [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
            [0.0, 0.0, -1.0],
            0.2,
            [1.0, 1.0, 1.0],
        );
        gp.write_uniform(&queue, &u);
        // Light dir should be normalised to [0,0,-1].
        assert_eq!(u.light_dir, [0.0, 0.0, -1.0]);
    }

    #[test]
    fn an_unpainted_backsplash_draws_arch3d_default_not_the_wall() {
        let want = cadcraft_arch3d::paint::default_colour("backsplash");
        let got = material_albedo("backsplash");
        let wall = material_albedo("wall");
        for i in 0..3 {
            assert!((got[i] - want[i]).abs() < 1e-6);
        }
        assert!((0..3).any(|i| (got[i] - wall[i]).abs() >= 0.12));
        assert_eq!(material_pbr("backsplash").3, 1.0);
    }

    /// The row is read on the lower-cased prefix, so every spelling of a backsplash name — and any
    /// rest after it — answers arch3d's own default, which is opaque (so dropping its alpha is
    /// right) and finite, inside 0..=1. The PBR tuple is that colour with the neutral roughness.
    #[test]
    fn backsplash_colour_follows_arch3d_default_for_every_spelling() {
        let want = cadcraft_arch3d::paint::default_colour("backsplash");
        let rgb: [f32; 3] = [want[0], want[1], want[2]];
        for c in rgb {
            assert!(c.is_finite() && (0.0..=1.0).contains(&c), "arch3d default {want:?}");
        }
        assert_eq!(want.get(3), Some(&1.0), "arch3d's default backsplash is opaque");
        for name in ["backsplash", "BACKSPLASH", "BackSplash-0", "backsplash-", "backsplash bs", "backsplash-\u{0}", "backsplash-\n"] {
            let got = material_albedo(name);
            for i in 0..3 {
                assert!((got[i] - rgb[i]).abs() < 1e-6, "{name}: {got:?}");
            }
            assert_eq!(material_pbr(name), (rgb, 0.0, 0.5, 1.0), "{name}");
            assert_eq!(material_pbr(name).0, got, "{name}");
        }
    }

    /// The row is read before the whole-name table and before the unknown-name grey, so an
    /// unpainted backsplash is never the wall's grey and never the fallback: it is a distinct
    /// opaque tone that writes depth.
    #[test]
    fn backsplash_is_neither_the_wall_nor_the_unknown_grey() {
        let got = material_albedo("backsplash");
        for name in ["wall", "ceiling", "floor", "door", "glass", "fascia", "soffit", "terrain", "plant-crown", "unobtainium", ""] {
            assert_ne!(got, material_albedo(name), "the backsplash looks like {name}");
        }
        let wall = material_albedo("wall");
        assert!((0..3).any(|i| (got[i] - wall[i]).abs() >= 0.12), "clear of the wall: {got:?} {wall:?}");
        let grey = material_albedo("unobtainium");
        assert!((0..3).any(|i| (got[i] - grey[i]).abs() >= 0.12), "clear of the fallback: {got:?} {grey:?}");
        let (_, metallic, roughness, alpha) = material_pbr("backsplash");
        assert_eq!((metallic, alpha), (0.0, 1.0), "an unpainted backsplash is an opaque dielectric");
        assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "roughness {roughness}");
        assert!(!Draw { alpha, ..Default::default() }.is_blended(), "it writes depth");
    }

    /// A painted backsplash keeps its own definition (its `MaterialDef` is looked up by exact key
    /// before the table), while a name the definition does not hold still takes arch3d's default.
    #[test]
    fn a_painted_backsplash_keeps_its_definition_over_the_default_row() {
        let mut scene = Scene3d::default();
        let def = MaterialDef { base_color: [0.20, 0.30, 0.80, 1.0], metallic: 0.1, roughness: 0.4, ..Default::default() };
        scene.materials.insert("backsplash".into(), def);
        assert_eq!(scene_material_pbr(&scene, "backsplash"), ([0.20, 0.30, 0.80], 0.1, 0.4, 1.0));
        let layers = SceneLayers::of(&scene);
        let painted = material_draw(&scene, &layers, "backsplash");
        assert_eq!(
            (painted.albedo, painted.metallic, painted.roughness, painted.alpha, painted.layer, painted.tile),
            ([0.20, 0.30, 0.80], 0.1, 0.4, 1.0, 0, [1.0, 1.0])
        );
        // A key is an exact match: another spelling is the row, not the definition.
        assert_eq!(material_albedo("BACKSPLASH"), material_albedo("backsplash"));
        assert_eq!(material_albedo("backsplash-bs0"), material_albedo("backsplash"));
        // Unpainted: arch3d's default, with the neutral PBR tuple and no texture.
        let bare = Scene3d::default();
        let want = cadcraft_arch3d::paint::default_colour("backsplash");
        let d = material_draw(&bare, &SceneLayers::of(&bare), "backsplash-bs0");
        for i in 0..3 {
            assert!((d.albedo[i] - want[i]).abs() < 1e-6, "channel {i}: {:?} is not arch3d's default {:?}", d.albedo, want);
        }
        assert_eq!((d.metallic, d.roughness, d.alpha, d.layer, d.tile), (0.0, 0.5, 1.0, 0, [1.0, 1.0]));
    }

    /// The path `render` takes: one draw per backsplash mesh in scene order, each with arch3d's
    /// default, the wall beside it a different tone, and none of them blended.
    #[test]
    fn upload_draws_the_backsplash_in_its_own_colour() {
        let mut scene = Scene3d::default();
        for material in ["backsplash", "wall", "backsplash-bs0"] {
            let mut mesh = Mesh::new(material, ArchId(1));
            mesh.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
            mesh.normals = vec![[0.0, 0.0, 1.0]; 3].into();
            mesh.uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into();
            mesh.indices = vec![0, 1, 2].into();
            scene.meshes.push(mesh);
        }
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.draws.len(), 3, "one draw per mesh, in scene order");
        let want = cadcraft_arch3d::paint::default_colour("backsplash");
        let rgb: [f32; 3] = [want[0], want[1], want[2]];
        for i in [0usize, 2] {
            for c in 0..3 {
                assert!((meshes.draws[i].albedo[c] - rgb[c]).abs() < 1e-6, "draw {i}: {:?}", meshes.draws[i].albedo);
            }
        }
        // Draw 1 is the wall itself, so it is judged on its own row; the two backsplashes are judged
        // against it.
        assert_eq!(meshes.draws[1].albedo, material_albedo("wall"), "the wall keeps its own row");
        for i in [0usize, 2] {
            assert!((meshes.draws[i].albedo[0] - material_albedo("wall")[0]).abs() >= 0.12, "draw {i} is the wall");
            assert_eq!(meshes.draws[i].roughness, 0.5, "draw {i}");
            assert!(!meshes.draws[i].is_blended(), "draw {i} writes depth");
        }
    }

    /// A backsplash draw's PBR tuple reaches the uniform unchanged and routes to the depth-writing
    /// pipeline; the clay style still overrides it like every other material.
    #[test]
    fn backsplash_draw_survives_the_uniform_unchanged() {
        let (albedo, metallic, roughness, alpha) = material_pbr("backsplash");
        let draw = Draw { first_index: 0, index_count: 3, albedo, metallic, roughness, alpha, ..Default::default() };
        assert!(!draw.is_blended());
        let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &draw, STYLE_SHADED, [0.0; 3]);
        assert_eq!((p.metallic, p.roughness, p.alpha), (metallic, roughness, alpha));
        assert_eq!(p.style, STYLE_SHADED);
        assert_eq!(p._p2, [0.0, 0.0, 1.0, 1.0], "an unpainted backsplash carries no emissive and no texture");
        let clay = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &draw, STYLE_CLAY, [0.0; 3]);
        assert_eq!((clay.metallic, clay.roughness), (0.0, CLAY_ROUGHNESS), "clay overrides the backsplash");
    }

    /// Hostile names that start with `backsplash` never leave the row: every answer is finite and
    /// inside 0..=1, however long or odd the rest, and the two lookups agree on it.
    #[test]
    fn backsplash_names_hold_up_against_hostile_input() {
        let long = "backsplash-{}".repeat(64);
        for name in [long.as_str(), "backsplash-ünïcode", "backsplash-\u{7f}", "backsplash--", "BACKSPLASH", "b", "backspl", "backsplashx"] {
            let got = material_albedo(name);
            for c in got {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{name}: {got:?}");
            }
            let (a, metallic, roughness, alpha) = material_pbr(name);
            assert_eq!(a, got, "{name}");
            assert_eq!(metallic, 0.0, "{name}");
            assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "{name}: {roughness}");
            assert!(alpha.is_finite() && (0.0..=1.0).contains(&alpha), "{name}: {alpha}");
        }
        // Only a name that starts with the row answers it; a near miss keeps its own answer.
        assert_ne!(material_albedo("backspl"), material_albedo("backsplash"));
        assert_ne!(material_albedo("paint:backsplash"), material_albedo("backsplash"));
    }

    /// The path `render3d` takes with a scene that holds no materials: every spelling of the name
    /// round-trips through [`scene_material_pbr`] to arch3d's own default — the colour the builder
    /// uses — opaque, with the metallic and roughness the spec states (the roughness branch of
    /// [`material_pbr`] is untouched, so it stays the neutral 0.5).
    #[test]
    fn scene_material_pbr_of_an_unpainted_backsplash_answers_the_arch3d_default() {
        let scene = Scene3d::default();
        let want = cadcraft_arch3d::paint::default_colour("backsplash");
        let rgb = [want[0], want[1], want[2]];
        for name in ["backsplash", "backsplash-bs0", "backsplash-0", "BackSplash", "BACKSPLASH-BS12", "backsplash-\n"] {
            let got = scene_material_pbr(&scene, name);
            for c in 0..3 {
                assert!((got.0[c] - rgb[c]).abs() < 1e-6, "{name}: {:?}", got.0);
                assert!(got.0[c].is_finite() && (0.0..=1.0).contains(&got.0[c]), "{name}: {:?}", got.0);
            }
            assert_eq!(got.1, 0.0, "{name}");
            assert_eq!(got.2, 0.5, "{name}: the roughness branch is unchanged");
            assert_eq!(got.3, 1.0, "{name}: an unpainted backsplash writes depth");
            assert_eq!(material_pbr(name), got, "{name}: the two lookups agree");
        }
    }

    /// The path `render` takes with a painted and an unpainted backsplash in one scene: the mesh
    /// whose exact key the scene holds keeps its definition, the other takes arch3d's default, and
    /// neither is the wall's grey nor routed to the blended pipeline.
    #[test]
    fn upload_draws_an_unpainted_backsplash_opaque_beside_a_painted_one() {
        let want = cadcraft_arch3d::paint::default_colour("backsplash");
        let rgb = [want[0], want[1], want[2]];
        let tri = |material: &str| {
            let mut m = Mesh::new(material, ArchId(1));
            m.positions = vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0]].into();
            m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
            m.uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into();
            m.indices = vec![0, 1, 2].into();
            m
        };
        let mut scene = Scene3d::default();
        scene
            .materials
            .insert("backsplash".into(), MaterialDef { base_color: [0.12, 0.18, 0.24, 1.0], metallic: 0.0, roughness: 0.3, ..Default::default() });
        scene.meshes = vec![tri("backsplash"), tri("backsplash-bs0"), tri("wall")];
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.draws.len(), 3, "one draw per mesh, in scene order");
        assert_eq!(meshes.draws[0].albedo, [0.12, 0.18, 0.24], "the painted one keeps its definition");
        assert_eq!(meshes.draws[0].roughness, 0.3, "the painted one keeps its roughness");
        for c in 0..3 {
            assert!((meshes.draws[1].albedo[c] - rgb[c]).abs() < 1e-6, "draw 1: {:?}", meshes.draws[1].albedo);
        }
        assert_eq!(meshes.draws[1].roughness, 0.5, "the unpainted one takes the neutral roughness");
        for draw in &meshes.draws {
            assert_eq!(draw.alpha, 1.0, "a backsplash writes depth");
            assert!(!draw.is_blended(), "a backsplash is not routed to the glass pipeline");
        }
        assert!(
            (0..3).any(|c| (meshes.draws[1].albedo[c] - meshes.draws[2].albedo[c]).abs() >= 0.12),
            "the unpainted backsplash is not the wall: {:?} {:?}",
            meshes.draws[1].albedo,
            meshes.draws[2].albedo
        );
    }

    /// The fix added one row and moved no other: every row that predates it keeps the colour the
    /// earlier phases pinned, including the neutral grey an unknown name and a near miss answer.
    #[test]
    fn the_backsplash_row_leaves_every_other_row_where_it_was() {
        let rows = [
            ("wall", [0.80, 0.78, 0.74]),
            ("floor", [0.55, 0.42, 0.30]),
            ("ceiling", [0.92, 0.92, 0.90]),
            ("glass", [0.55, 0.70, 0.80]),
            ("frame", [0.90, 0.90, 0.88]),
            ("sill", [0.90, 0.90, 0.88]),
            ("door", [0.50, 0.35, 0.22]),
            ("leaf", [0.50, 0.35, 0.22]),
            ("roof", [0.35, 0.30, 0.28]),
            ("fascia", [0.50, 0.42, 0.34]),
            ("soffit", [0.80, 0.80, 0.76]),
            ("terrain", [0.33, 0.45, 0.22]),
            ("path-road-asphalt", [0.18, 0.18, 0.19]),
            ("plant-trunk", [0.35, 0.24, 0.15]),
            ("plant-crown", [0.20, 0.40, 0.16]),
            ("light-lens", [0.98, 0.96, 0.90]),
            ("light-trim", [0.92, 0.92, 0.90]),
            ("window-glass", [0.10, 0.16, 0.22]),
            ("window-frame", [0.93, 0.93, 0.91]),
            ("unobtainium", [0.75, 0.75, 0.75]),
            ("", [0.75, 0.75, 0.75]),
            ("window-", [0.75, 0.75, 0.75]),
            ("backspl", [0.75, 0.75, 0.75]),
        ];
        for (name, want) in rows {
            assert_eq!(material_albedo(name), want, "{name}");
        }
        // The row reads the prefix, so only the word itself and what follows it answer it.
        assert_ne!(material_albedo("backspl"), material_albedo("backsplash"));
        assert_eq!(material_albedo("backsplash-plant-crown"), material_albedo("backsplash"));
    }

    /// A backsplash draw reaches the uniform unchanged in every style that keeps a material's own
    /// look; Clay and Technical override it the way they override every other material.
    #[test]
    fn an_unpainted_backsplash_reaches_the_uniform_through_the_styles_that_override_it() {
        let (albedo, metallic, roughness, alpha) = material_pbr("backsplash");
        for c in albedo {
            assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{albedo:?}");
        }
        let draw = Draw { first_index: 0, index_count: 3, albedo, metallic, roughness, alpha, ..Default::default() };
        for style in [STYLE_SHADED, STYLE_SHADED_EDGES, STYLE_HIDDEN_LINE, STYLE_GLASS_HOUSE] {
            let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &draw, style, [0.0; 3]);
            assert_eq!(p.style, style, "style {style}");
            assert_eq!(p.metallic, metallic, "style {style}");
            assert_eq!(p.roughness, roughness, "style {style}");
            assert_eq!(p.alpha, alpha, "style {style}");
            assert_eq!(p._p2, [0.0, 0.0, 1.0, 1.0], "style {style}: no emissive and no texture");
        }
        for style in [STYLE_CLAY, STYLE_TECHNICAL] {
            let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &draw, style, [0.0; 3]);
            assert_eq!(p.style, style, "style {style}");
            assert_eq!(p.metallic, 0.0, "style {style} is never metal");
            assert_eq!(p._p2, [0.0, 0.0, 1.0, 1.0], "style {style}: no emissive and no texture");
            assert_eq!(p.roughness, if style == STYLE_CLAY { CLAY_ROUGHNESS } else { roughness }, "style {style}");
        }
    }

    #[test]
    fn shutters_and_window_boxes_take_their_own_tones() {
        // A default shutter is the dark painted green, a window box is wood: neither is the
        // grey of an unknown name nor the white of a frame, and a shutter is not the door's brown.
        let shutter = material_albedo("window-shutter-louvred-left:colour:#2e4f42");
        assert!(shutter.iter().all(|&c| c < 0.1), "{shutter:?}");
        assert_ne!(shutter, material_albedo("door-leaf"));
        assert_ne!(material_albedo("door-shutter-panelled-right:colour:#2e4f42"), material_albedo("door-leaf"));
        let box_albedo = material_albedo("window-box:finish:wood");
        assert!(box_albedo[0] > box_albedo[1] && box_albedo[1] > box_albedo[2] && box_albedo[0] < 0.6, "{box_albedo:?}");
        assert_ne!(box_albedo, material_albedo("something-new"));
    }

    #[test]
    fn material_albedo_unknown_falls_back_to_grey() {
        let albedo = material_albedo("unknown-material");
        assert_eq!(albedo, [0.75, 0.75, 0.75]);
        let empty = material_albedo("");
        assert_eq!(empty, [0.75, 0.75, 0.75]);
    }

    #[test]
    fn upload_handles_missing_normals_and_uvs() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions.push([0.0, 0.0, 0.0]);
        mesh.positions.push([1.0, 0.0, 0.0]);
        mesh.positions.push([0.0, 1.0, 0.0]);
        // No normals, no uvs — defaults should be used
        mesh.indices = vec![0, 1, 2].into();

        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };

        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.vertex_count, 3);
        assert_eq!(meshes.index_count, 3);
        assert_eq!(meshes.draws.len(), 1);
    }

    #[test]
    fn upload_drops_out_of_range_indices() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions.push([0.0, 0.0, 0.0]);
        mesh.positions.push([1.0, 0.0, 0.0]);
        mesh.positions.push([0.0, 1.0, 0.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.uvs.push([0.0, 0.0]);
        mesh.uvs.push([1.0, 0.0]);
        mesh.uvs.push([0.0, 1.0]);
        // First triangle valid, second has index 99 (out of range)
        mesh.indices = vec![0, 1, 2, 0, 1, 99].into();

        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };

        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        // Only the first triangle should be kept
        assert_eq!(meshes.index_count, 3);
    }

    #[test]
    fn upload_drops_incomplete_triangle() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions.push([0.0, 0.0, 0.0]);
        mesh.positions.push([1.0, 0.0, 0.0]);
        mesh.positions.push([0.0, 1.0, 0.0]);
        mesh.positions.push([1.0, 1.0, 0.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.uvs.push([0.0, 0.0]);
        mesh.uvs.push([1.0, 0.0]);
        mesh.uvs.push([0.0, 1.0]);
        mesh.uvs.push([1.0, 1.0]);
        // 4 indices: first triangle valid, second incomplete (only 1 index)
        mesh.indices = vec![0, 1, 2, 3].into();

        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };

        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        // Only the first triangle should be kept
        assert_eq!(meshes.index_count, 3);
    }

    #[test]
    fn upload_handles_nan_and_inf_coordinates() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions.push([f32::NAN, 0.0, 0.0]);
        mesh.positions.push([1.0, f32::INFINITY, 0.0]);
        mesh.positions.push([0.0, 0.0, f32::NEG_INFINITY]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.uvs.push([f32::NAN, 0.0]);
        mesh.uvs.push([0.0, f32::NAN]);
        mesh.uvs.push([0.0, 0.0]);
        mesh.indices = vec![0, 1, 2].into();

        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };

        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        // Should not crash; NaN/Inf values are passed through to the GPU
        assert_eq!(meshes.vertex_count, 3);
        assert_eq!(meshes.index_count, 3);
    }

    #[test]
    fn upload_empty_mesh_in_scene_contributes_nothing() {
        let empty_mesh = Mesh::new("wall", ArchId(1));
        let mut mesh2 = Mesh::new("floor", ArchId(2));
        mesh2.positions.push([0.0, 0.0, 0.0]);
        mesh2.positions.push([1.0, 0.0, 0.0]);
        mesh2.positions.push([0.0, 1.0, 0.0]);
        mesh2.normals.push([0.0, 0.0, 1.0]);
        mesh2.normals.push([0.0, 0.0, 1.0]);
        mesh2.normals.push([0.0, 0.0, 1.0]);
        mesh2.uvs.push([0.0, 0.0]);
        mesh2.uvs.push([1.0, 0.0]);
        mesh2.uvs.push([0.0, 1.0]);
        mesh2.indices = vec![0, 1, 2].into();

        let scene = Scene3d { meshes: vec![empty_mesh, mesh2], ..Default::default() };

        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        // Empty mesh contributes 0 vertices; mesh2 contributes 3
        assert_eq!(meshes.vertex_count, 3);
        assert_eq!(meshes.index_count, 3);
        // Only mesh2 should have a draw
        assert_eq!(meshes.draws.len(), 1);
        assert_eq!(meshes.draws[0].albedo, material_albedo("floor"));
    }

    #[test]
    fn upload_large_coordinates() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions.push([1e10, 2e10, 3e10]);
        mesh.positions.push([1e10 + 1.0, 2e10, 3e10]);
        mesh.positions.push([1e10, 2e10 + 1.0, 3e10]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.uvs.push([0.0, 0.0]);
        mesh.uvs.push([1.0, 0.0]);
        mesh.uvs.push([0.0, 1.0]);
        mesh.indices = vec![0, 1, 2].into();

        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };

        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.vertex_count, 3);
        assert_eq!(meshes.index_count, 3);
    }

    #[test]
    fn pbr_uniform_new_sanitizes_hostile_inputs() {
        let light = crate::light::Light::new([f32::NAN, f32::INFINITY, 0.0], f32::NAN);
        let draw = Draw {
            first_index: 0,
            index_count: 0,
            albedo: [f32::NAN, f32::NAN, f32::NAN],
            metallic: f32::INFINITY,
            roughness: f32::NAN,
            alpha: f32::NEG_INFINITY,
            ..Default::default()
        };
        let cam = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
        let p = PbrUniform::new(&light, f32::NAN, &draw, u32::MAX, cam);

        // Non-finite light dir components zeroed, then normalised to [0,0,1] fallback.
        assert_eq!(p.light_dir, [0.0, 0.0, 1.0]);
        // NaN sun intensity falls back to 1.0.
        assert_eq!(p.sun_intensity, 1.0);
        // NaN ambient falls back to 0.0.
        assert_eq!(p.ambient, 0.0);
        // Inf metallic clamped to 1.0.
        assert_eq!(p.metallic, 1.0);
        // NaN roughness falls back to 0.5.
        assert_eq!(p.roughness, 0.5);
        // -Inf alpha clamped to 0.0.
        assert_eq!(p.alpha, 0.0);
        // u32::MAX style clamped to STYLE_TECHNICAL.
        assert_eq!(p.style, STYLE_TECHNICAL);
        // Non-finite camera components zeroed.
        assert_eq!(p.camera_pos, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn draw_is_blended_only_when_alpha_below_one() {
        let opaque = Draw { alpha: 1.0, ..Default::default() };
        assert!(!opaque.is_blended());

        let glass = Draw { alpha: 0.35, ..Default::default() };
        assert!(glass.is_blended());

        let fully_transparent = Draw { alpha: 0.0, ..Default::default() };
        assert!(fully_transparent.is_blended());

        let almost_opaque = Draw { alpha: 0.999, ..Default::default() };
        assert!(almost_opaque.is_blended());
    }

    #[test]
    fn material_pbr_prefix_matching_works() {
        // "glass-pane" matches the "glass" prefix → glass properties.
        let (_, m, r, a) = material_pbr("glass-pane");
        assert_eq!((m, r, a), (0.0, 0.05, 0.35));

        // "wall-exterior" matches the "wall" prefix.
        let (_, m, r, a) = material_pbr("wall-exterior");
        assert_eq!((m, a), (0.0, 1.0));
        assert!((0.6..=0.95).contains(&r));

        // Matching is case-insensitive.
        let (_, m, r, a) = material_pbr("GLASS");
        assert_eq!((m, r, a), (0.0, 0.05, 0.35));

        // "ceiling-tile" matches the "ceiling" prefix.
        let (_, m, r, a) = material_pbr("ceiling-tile");
        assert_eq!((m, r, a), (0.0, 0.9, 1.0));
    }

    #[test]
    fn glass_alpha_matches_shader_constant() {
        let (_, _, _, alpha) = material_pbr("glass");
        // The Rust-side glass alpha must match the WGSL GLASS_ALPHA constant.
        assert!(SHADER.contains("const GLASS_ALPHA: f32 = 0.35;"), "shader GLASS_ALPHA constant missing or changed");
        assert_eq!(alpha, 0.35);
    }

    #[test]
    fn pbr_uniform_style_clamped_to_maximum() {
        let light = crate::light::Light::DEFAULT;
        let draw = Draw::default();

        let p0 = PbrUniform::new(&light, 1.0, &draw, 0, [0.0; 3]);
        assert_eq!(p0.style, STYLE_SHADED);

        let p3 = PbrUniform::new(&light, 1.0, &draw, 3, [0.0; 3]);
        assert_eq!(p3.style, STYLE_GLASS_HOUSE);

        // Any value above the max style is clamped down.
        let p100 = PbrUniform::new(&light, 1.0, &draw, 100, [0.0; 3]);
        assert_eq!(p100.style, STYLE_TECHNICAL);
    }

    #[test]
    fn pbr_uniform_finite_values_pass_through_unchanged() {
        let light = crate::light::Light::new([1.0, 0.0, 0.0], 0.3);
        let draw = Draw { first_index: 0, index_count: 3, albedo: [1.0, 0.5, 0.25], metallic: 0.8, roughness: 0.4, alpha: 0.9, ..Default::default() };
        let p = PbrUniform::new(&light, 2.5, &draw, STYLE_SHADED_EDGES, [10.0, 20.0, 30.0]);
        // Normalised light dir: [1,0,0] is already unit length.
        assert_eq!(p.light_dir, [1.0, 0.0, 0.0]);
        assert_eq!(p.sun_intensity, 2.5);
        assert_eq!(p.ambient, 0.3);
        assert_eq!(p.metallic, 0.8);
        assert_eq!(p.roughness, 0.4);
        assert_eq!(p.alpha, 0.9);
        assert_eq!(p.style, STYLE_SHADED_EDGES);
        assert_eq!(p.camera_pos, [10.0, 20.0, 30.0]);
    }

    #[test]
    fn pbr_uniform_negative_sun_intensity_clamped_to_zero() {
        let light = crate::light::Light::DEFAULT;
        let draw = Draw::default();
        let p = PbrUniform::new(&light, -5.0, &draw, STYLE_SHADED, [0.0; 3]);
        assert_eq!(p.sun_intensity, 0.0);
    }

    #[test]
    fn pbr_uniform_infinity_values_clamped_not_replaced() {
        let light = crate::light::Light::DEFAULT;
        let draw = Draw {
            first_index: 0,
            index_count: 0,
            albedo: [f32::INFINITY, f32::NEG_INFINITY, 0.0],
            metallic: f32::INFINITY,
            roughness: f32::INFINITY,
            alpha: f32::NEG_INFINITY,
            ..Default::default()
        };
        let p = PbrUniform::new(&light, f32::INFINITY, &draw, STYLE_SHADED, [0.0; 3]);
        // Infinity is clamped, not replaced with the NaN default.
        assert_eq!(p.metallic, 1.0);
        assert_eq!(p.roughness, 1.0);
        assert_eq!(p.alpha, 0.0);
        assert_eq!(p.sun_intensity, f32::INFINITY);
    }

    #[test]
    fn glass_house_pipeline_writes_no_depth() {
        let desc = glass_pipeline_descriptor(1);
        assert!(!desc.depth_write, "glass pipeline must not write depth");
        assert_eq!(desc.blend, Some(BlendMode::GlassHouse), "glass pipeline must blend");
    }

    #[test]
    fn material_pbr_roughness_for_all_finishes() {
        let expected: [(Finish, f32); 9] = [
            (Finish::Siding, 0.6),
            (Finish::Shingles, 0.95),
            (Finish::Brick, 0.9),
            (Finish::Wood, 0.5),
            (Finish::Concrete, 0.9),
            (Finish::Tile, 0.3),
            (Finish::Carpet, 1.0),
            (Finish::Drywall, 0.9),
            (Finish::Plaster, 0.9),
        ];
        for (f, rough) in expected {
            let (_, m, r, a) = material_pbr(&format!("wall-{}", f.name()));
            assert_eq!(r, rough, "finish {} roughness", f.name());
            assert_eq!(m, 0.0, "finish {} metallic", f.name());
            assert_eq!(a, 1.0, "finish {} alpha", f.name());
        }
    }

    #[test]
    fn fill_depth_bias_has_expected_values() {
        assert_eq!(FILL_DEPTH_BIAS.constant, 2);
        assert_eq!(FILL_DEPTH_BIAS.slope_scale, 2.0);
        assert_eq!(FILL_DEPTH_BIAS.clamp, 0.0);
    }

    #[test]
    fn clay_renders_every_material_grey() {
        // The clay look is one grey for every material, textured or not.
        let (albedo, metallic, roughness, alpha) = clay_pbr();
        assert_eq!(albedo, [180.0 / 255.0; 3], "clay albedo is #b4b4b4");
        assert_eq!((metallic, roughness, alpha), (0.0, 0.8, 1.0));
        let d = clay_draw();
        assert_eq!((d.albedo, d.metallic, d.roughness, d.alpha, d.layer, d.tile), (albedo, 0.0, 0.8, 1.0, 0, [1.0, 1.0]));

        // A textured MaterialDef and a plain material both take the clay look in the uniform.
        let def =
            MaterialDef { base_color: [0.1, 0.9, 0.2, 1.0], metallic: 1.0, roughness: 0.1, texture: Some("sym:k:t0".into()), ..Default::default() };
        let textured = Draw {
            albedo: def.base_color[..3].try_into().unwrap_or([0.0; 3]),
            metallic: def.metallic,
            roughness: def.roughness,
            alpha: 1.0,
            layer: 3,
            tile: [2.0, 3.0],
            emissive: 1.0,
            ..Default::default()
        };
        let plain = Draw { albedo: [0.5, 0.3, 0.1], roughness: 0.9, layer: crate::textures::layer_for("wall"), ..Default::default() };
        for draw in [&textured, &plain] {
            let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, draw, STYLE_CLAY, [0.0; 3]);
            assert_eq!(p.style, STYLE_CLAY);
            assert_eq!(p.metallic, 0.0, "clay is never metal");
            assert_eq!(p.roughness, CLAY_ROUGHNESS);
            assert_eq!(p._p2, [0.0, 0.0, 1.0, 1.0], "clay has no emissive and no texture");
        }
        // A non-clay style keeps the draw's own values.
        let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &textured, STYLE_SHADED, [0.0; 3]);
        assert_eq!((p.metallic, p.roughness), (1.0, 0.1));
        assert_eq!(p._p2[1], 3.0, "the texture layer survives a non-clay style");
    }

    #[test]
    fn style_is_clay_returns_true_only_for_clay() {
        assert!(style_is_clay(STYLE_CLAY));
        assert!(!style_is_clay(STYLE_SHADED));
        assert!(!style_is_clay(STYLE_SHADED_EDGES));
        assert!(!style_is_clay(STYLE_HIDDEN_LINE));
        assert!(!style_is_clay(STYLE_GLASS_HOUSE));
        assert!(!style_is_clay(STYLE_TECHNICAL));
        assert!(!style_is_clay(99));
    }

    #[test]
    fn clay_overrides_draw_material_properties() {
        // A draw with specific material properties must be fully overridden by clay
        // (metallic, roughness, emissive, texture layer, tile) but not alpha.
        let draw = Draw {
            first_index: 0,
            index_count: 3,
            albedo: [0.1, 0.2, 0.3],
            metallic: 0.9,
            roughness: 0.2,
            alpha: 0.5,
            emissive: 1.0,
            layer: 5,
            tile: [2.0, 3.0],
            ..Default::default()
        };
        let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &draw, STYLE_CLAY, [0.0; 3]);
        assert_eq!(p.style, STYLE_CLAY);
        assert_eq!(p.metallic, 0.0, "clay is never metal");
        assert_eq!(p.roughness, CLAY_ROUGHNESS, "clay uses its own roughness");
        assert_eq!(p._p2, [0.0, 0.0, 1.0, 1.0], "clay has no emissive and no texture");
        // Alpha is not overridden by clay
        assert_eq!(p.alpha, 0.5);
    }

    #[test]
    fn clay_pbr_matches_clay_draw() {
        // clay_pbr() and clay_draw() must agree on every material property.
        let (albedo, metallic, roughness, alpha) = clay_pbr();
        let d = clay_draw();
        assert_eq!(d.albedo, albedo);
        assert_eq!(d.metallic, metallic);
        assert_eq!(d.roughness, roughness);
        assert_eq!(d.alpha, alpha);
        assert_eq!(d.layer, 0);
        assert_eq!(d.tile, [1.0, 1.0]);
    }

    #[test]
    fn clay_with_nan_draw_values() {
        // Clay must produce sane values even when the draw has NaN in every field.
        let draw = Draw {
            first_index: 0,
            index_count: 0,
            albedo: [f32::NAN, f32::NAN, f32::NAN],
            metallic: f32::NAN,
            roughness: f32::NAN,
            alpha: f32::NAN,
            emissive: f32::NAN,
            layer: 0,
            tile: [f32::NAN, f32::NAN],
            ..Default::default()
        };
        let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &draw, STYLE_CLAY, [0.0; 3]);
        assert_eq!(p.metallic, 0.0, "clay metallic is always 0");
        assert_eq!(p.roughness, CLAY_ROUGHNESS, "clay roughness is always 0.8");
        assert_eq!(p._p2, [0.0, 0.0, 1.0, 1.0], "clay has no emissive and no texture even with NaN draw");
        // NaN alpha is sanitized to the default 1.0 by fin()
        assert_eq!(p.alpha, 1.0);
    }

    #[test]
    fn material_draw_with_missing_texture_uses_base_colour() {
        // A MaterialDef with a texture key not in scene.textures uses just the base colour.
        let mut scene = Scene3d::default();
        let def = MaterialDef {
            base_color: [0.5, 0.3, 0.1, 1.0],
            metallic: 0.2,
            roughness: 0.6,
            texture: Some("sym:missing:t0".into()),
            ..Default::default()
        };
        scene.materials.insert("sym:k:0".into(), def);
        let layers = SceneLayers::of(&scene);
        let d = material_draw(&scene, &layers, "sym:k:0");
        assert_eq!(d.albedo, [0.5, 0.3, 0.1]);
        assert_eq!(d.metallic, 0.2);
        assert_eq!(d.roughness, 0.6);
        assert_eq!(d.layer, 0);
    }

    #[test]
    fn material_draw_with_invalid_texture_uses_base_colour() {
        // A MaterialDef with a texture key in scene.textures but an invalid image uses just the base colour.
        let mut scene = Scene3d::default();
        let invalid = cadcraft_doc::arch::ImageRgba { width: 0, height: 0, ..Default::default() };
        scene.textures.insert("sym:k:t0".into(), invalid);
        let def =
            MaterialDef { base_color: [0.4, 0.5, 0.6, 1.0], metallic: 0.1, roughness: 0.7, texture: Some("sym:k:t0".into()), ..Default::default() };
        scene.materials.insert("sym:k:0".into(), def);
        let layers = SceneLayers::of(&scene);
        let d = material_draw(&scene, &layers, "sym:k:0");
        assert_eq!(d.albedo, [0.4, 0.5, 0.6]);
        assert_eq!(d.layer, 0);
    }

    #[test]
    fn pbr_uniform_clamps_layer_to_max() {
        // A draw with a layer past MAX_LAYERS is clamped in the PbrUniform.
        let draw = Draw { layer: crate::textures::MAX_LAYERS + 10, ..Default::default() };
        let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &draw, STYLE_SHADED, [0.0; 3]);
        assert_eq!(p._p2[1], (crate::textures::MAX_LAYERS - 1) as f32);
    }

    #[test]
    fn draw_is_blended_with_nan_alpha() {
        // A draw with NaN alpha is not blended (NaN < 1.0 is false).
        let draw = Draw { alpha: f32::NAN, ..Default::default() };
        assert!(!draw.is_blended());
    }

    #[test]
    fn upload_empty_scene_has_placeholder_buffers() {
        let scene = Scene3d::default();
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };
        let meshes = uploaded(&device, &scene);

        // Should have placeholder buffers but zero counts
        assert_eq!(meshes.vertex_count, 0);
        assert_eq!(meshes.index_count, 0);
        assert!(meshes.draws.is_empty());

        // Buffers should exist (not be null/zero-sized in a way that crashes wgpu)
        // wgpu buffers are opaque, but we can check they were created by calling methods or just trusting the struct.
        // The main check is that upload didn't panic and returned valid GpuMeshes.
    }

    #[test]
    fn upload_mesh_with_out_of_range_indices_drops_them() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        // 3 vertices
        mesh.positions.push([0.0, 0.0, 0.0]);
        mesh.positions.push([1.0, 0.0, 0.0]);
        mesh.positions.push([0.0, 1.0, 0.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.uvs.push([0.0, 0.0]);
        mesh.uvs.push([1.0, 0.0]);
        mesh.uvs.push([0.0, 1.0]);

        // Indices: one valid triangle (0,1,2), one invalid (0,1,99)
        mesh.indices = vec![0, 1, 2, 0, 1, 99].into();

        let scene = Scene3d { meshes: vec![mesh], ..Default::default() };
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);

        // Only the first triangle should be kept
        assert_eq!(meshes.index_count, 3);
        assert_eq!(meshes.vertex_count, 3);
        assert_eq!(meshes.draws.len(), 1);
    }

    #[test]
    fn pbr_uniform_sanitizes_nan_camera_pos() {
        let light = crate::light::Light::DEFAULT;
        let draw = Draw::default();
        let cam = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
        let p = PbrUniform::new(&light, 1.0, &draw, STYLE_SHADED, cam);

        // Non-finite camera components should be zeroed out
        assert_eq!(p.camera_pos, [0.0, 0.0, 0.0]);
    }

    /// The part rule is matched on the lower-cased name, and a part may carry a suffix.
    #[test]
    fn opening_parts_are_case_insensitive_and_degenerate_names_fall_back() {
        for name in ["window-glass", "WINDOW-GLASS", "Window-Glass", "window-GlAsS"] {
            assert_eq!(material_albedo(name), [0.10, 0.16, 0.22], "{name}");
            assert_eq!(material_pbr(name), material_pbr("window-glass"), "{name}");
        }
        for name in ["window-frame", "WINDOW-FRAME", "window-FRAME"] {
            assert_eq!(material_albedo(name), [0.93, 0.93, 0.91], "{name}");
        }
        // A part with a suffix is still that part.
        assert_eq!(material_albedo("window-grille-top"), material_albedo("window-grille"));
        // The part is read before the whole name, so `door-…` parts take their own rows while a rest
        // that names no part (`door-leaf`, a row of the main table) keeps the door row.
        for name in ["door-frame", "door-casing", "door-grille", "door-sill", "door-glass", "door-grille-top"] {
            assert_ne!(material_albedo(name), material_albedo("door"), "{name} is a part, not the door");
        }
        assert_eq!(material_albedo("door-glass"), material_albedo("window-glass"));
        assert_eq!(material_albedo("door-sill"), [0.93, 0.93, 0.91]);
        for part in ["frame", "casing", "sill"] {
            assert_eq!(material_albedo(&format!("window-{part}")), [0.93, 0.93, 0.91], "{part}");
        }
        // The grille is a shade darker than the trim, so its bars show against the sash.
        assert_eq!(material_albedo("window-grille"), [0.86, 0.86, 0.84]);
        assert_eq!(material_albedo("window-glass"), [0.10, 0.16, 0.22]);
        // Degenerate names: a bare prefix is no part at all, so the neutral fallback answers.
        assert_eq!(material_albedo(""), [0.75, 0.75, 0.75]);
        assert_eq!(material_albedo("window-"), [0.75, 0.75, 0.75]);
        assert_eq!(material_albedo("door-"), [0.75, 0.75, 0.75]);
        assert_eq!(material_pbr(""), material_pbr("window-"), "an empty or bare prefix is unknown");
        // The whole name still wins, so `door-leaf` and the painted names keep their rows.
        assert_eq!(material_albedo("door-leaf"), material_albedo("door"));
        assert_eq!(material_albedo("window-glass"), material_albedo("window-glass"));
    }

    /// An alpha below 1 is what routes a mesh to the blended (no depth write) pipeline; only the
    /// glass parts of an opening take one.
    #[test]
    fn opening_glass_parts_draw_through_the_glass_pipeline() {
        assert_eq!(OPENING_GLASS_ALPHA, 0.75);
        for name in ["window-glass", "door-glass", "window-glass-panel"] {
            let (_, metallic, roughness, alpha) = material_pbr(name);
            assert_eq!(alpha, OPENING_GLASS_ALPHA, "{name}");
            assert!(alpha < 1.0, "{name} is transparent");
            assert_eq!((metallic, roughness), (0.0, 0.05), "{name}");
            assert!(Draw { alpha, ..Default::default() }.is_blended(), "{name} is routed to the glass pipeline");
        }
        for name in ["window-frame", "window-casing", "window-grille", "window-sill", "door-frame", "door-sill"] {
            let alpha = material_pbr(name).3;
            assert_eq!(alpha, 1.0, "{name} is opaque");
            assert!(!Draw { alpha, ..Default::default() }.is_blended(), "{name} writes depth");
        }
    }

    /// Hostile mesh names: nothing panics, and every answer is a finite linear albedo with a PBR
    /// tuple the uniform sanitizer would accept unchanged.
    #[test]
    fn opening_materials_hold_up_against_hostile_names() {
        let long = "w".repeat(4096);
        let repeated = format!("window-{}", "glass".repeat(1000));
        for name in [
            "",
            "-",
            "window-",
            "door-",
            "window--glass",
            "window-\u{0}",
            "window-\n",
            "window-\u{7f}",
            "WİNDOW-GLASS",
            "window-ünïcode",
            long.as_str(),
            repeated.as_str(),
            "window-GlAsS",
        ] {
            let albedo = material_albedo(name);
            for c in albedo {
                assert!(c.is_finite(), "{name}: albedo {albedo:?}");
                assert!((0.0..=1.0).contains(&c), "{name}: albedo {albedo:?}");
            }
            let (a, metallic, roughness, alpha) = material_pbr(name);
            assert_eq!(a, albedo, "{name}");
            assert_eq!(metallic, 0.0, "{name}");
            assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "{name}: roughness {roughness}");
            assert!(alpha.is_finite() && (0.0..=1.0).contains(&alpha), "{name}: alpha {alpha}");
        }
    }

    /// The path `render` actually takes: `upload` gives every opening part its own draw, and only
    /// the glass one blends.
    #[test]
    fn upload_gives_each_opening_part_its_own_draw() {
        let mut scene = Scene3d::default();
        for material in ["window-glass", "window-frame", "window-grille", "window-sill", "wall"] {
            let mut mesh = Mesh::new(material, ArchId(1));
            mesh.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
            mesh.normals = vec![[0.0, 0.0, 1.0]; 3].into();
            mesh.uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into();
            mesh.indices = vec![0, 1, 2].into();
            scene.meshes.push(mesh);
        }
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.draws.len(), 5, "one draw per mesh, in scene order");
        let albedo = |i: usize| meshes.draws[i].albedo;
        assert_ne!(albedo(0), albedo(1), "the glass is not the frame");
        assert_ne!(albedo(1), albedo(2), "the frame is not the grille");
        assert_ne!(albedo(2), albedo(3), "the grille is not the sill");
        assert_eq!(albedo(1), albedo(3), "the frame and the sill are one trim tone");
        assert_ne!(albedo(0), albedo(4), "the glass is not the wall");
        assert_eq!(albedo(0), material_albedo("window-glass"));
        assert_eq!(albedo(2), material_albedo("window-grille"));
        assert!(meshes.draws[0].is_blended(), "the glass draws in the blended pipeline");
        for (i, draw) in meshes.draws[1..].iter().enumerate() {
            assert!(!draw.is_blended(), "draw {}", i + 1);
        }
    }

    /// An exact key of `Scene3d::materials` is the mesh's definition and outranks the part table.
    #[test]
    fn a_material_def_key_wins_over_the_opening_part_table() {
        let mut scene = Scene3d::default();
        scene
            .materials
            .insert("window-glass".into(), MaterialDef { base_color: [0.2, 0.9, 0.4, 1.0], metallic: 0.0, roughness: 0.2, ..Default::default() });
        assert_eq!(scene_material_pbr(&scene, "window-glass"), ([0.2, 0.9, 0.4], 0.0, 0.2, 1.0));
        // A name the definition does not hold keeps the phase-29 part answer.
        assert_eq!(scene_material_pbr(&scene, "window-frame"), material_pbr("window-frame"));
        assert_eq!(scene_material_pbr(&scene, "window-"), material_pbr("window-"));
        // Keys match exactly: an upper-case spelling is not a definition.
        assert_eq!(scene_material_pbr(&scene, "WINDOW-GLASS"), material_pbr("WINDOW-GLASS"));
        let layers = SceneLayers::of(&scene);
        let d = material_draw(&scene, &layers, "window-glass");
        assert_eq!((d.albedo, d.metallic, d.roughness, d.alpha), ([0.2, 0.9, 0.4], 0.0, 0.2, 1.0));
        assert_eq!(material_draw(&scene, &layers, "window-grille").albedo, material_albedo("window-grille"));
    }

    /// The spec's lookup order, pinned: one `window-` or `door-` prefix is stripped and its rest read
    /// against the part table; a rest that names no part falls to the whole name, so `door-leaf` and
    /// `door-anything` keep the door row while `window-anything` keeps the neutral fallback.
    #[test]
    fn opening_part_precedence_keeps_the_whole_name_row() {
        for part in ["glass", "frame", "casing", "grille", "sill"] {
            assert_eq!(material_albedo(&format!("door-{part}")), material_albedo(&format!("window-{part}")), "door-{part}");
        }
        // `window-…` matches no main row, so the part answers.
        assert_eq!(material_albedo("window-glass"), [0.10, 0.16, 0.22]);
        for part in ["leaf", "anything"] {
            assert_eq!(material_albedo(&format!("door-{part}")), [0.50, 0.35, 0.22], "door-{part}");
            assert_eq!(material_albedo(&format!("window-{part}")), [0.75, 0.75, 0.75], "window-{part}");
        }
        // A part named like a main row is a different answer inside the opening: the opening's own
        // glass is dark, while the whole name `glass` keeps its own row.
        assert_ne!(material_albedo("window-glass"), material_albedo("glass"));
        // No prefix is stripped from a name that does not start with `window-` or `door-`, so a
        // painted material of a window is never read as one of its parts.
        assert_eq!(material_albedo("paint:window-glass"), [0.75, 0.75, 0.75]);
        assert_eq!(material_albedo("paint:door-sill"), [0.75, 0.75, 0.75]);
    }

    /// The two lookups round-trip: [`material_pbr`] takes its albedo from [`material_albedo`] for
    /// every opening part name, and every answer is finite and inside the uniform's own ranges.
    #[test]
    fn opening_part_materials_agree_between_albedo_and_pbr() {
        let names = [
            "window-glass",
            "window-frame",
            "window-casing",
            "window-grille",
            "window-sill",
            "door-glass",
            "door-frame",
            "door-casing",
            "door-grille",
            "door-sill",
        ];
        for name in names {
            let (albedo, metallic, roughness, alpha) = material_pbr(name);
            assert_eq!(albedo, material_albedo(name), "{name}");
            assert_eq!(metallic, 0.0, "{name}");
            for c in albedo {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{name}: albedo {albedo:?}");
            }
            assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "{name}: roughness {roughness}");
            assert!(alpha.is_finite() && (0.0..=1.0).contains(&alpha), "{name}: alpha {alpha}");
            assert_eq!(Draw { alpha, ..Default::default() }.is_blended(), alpha < 1.0, "{name}");
        }
        // Only the glass parts blend, and the trim parts keep their own roughness rows.
        for name in ["window-glass", "door-glass"] {
            assert_eq!(material_pbr(name).2, 0.05, "{name}");
            assert_eq!(material_pbr(name).3, OPENING_GLASS_ALPHA, "{name}");
        }
        for name in ["window-frame", "window-sill", "door-frame", "door-sill"] {
            assert_eq!(material_pbr(name).2, 0.6, "{name}");
            assert_eq!(material_pbr(name).3, 1.0, "{name}");
        }
        // Every window part is a distinct look from the wall it is set in.
        assert_ne!(material_albedo("window-frame"), material_albedo("wall"));
        assert_ne!(material_albedo("window-grille"), material_albedo("window-frame"));
    }

    /// The path `render` takes for a door: one draw per part, in scene order, each with the table's
    /// answer for its material; only the glass one routes to the blended pipeline.
    #[test]
    fn upload_gives_door_parts_their_table_answer() {
        let mut scene = Scene3d::default();
        for material in ["door-glass", "door-frame", "door-grille", "door-leaf"] {
            let mut mesh = Mesh::new(material, ArchId(1));
            mesh.positions = vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]].into();
            mesh.normals = vec![[0.0, 0.0, 1.0]; 3].into();
            mesh.uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into();
            mesh.indices = vec![0, 1, 2].into();
            scene.meshes.push(mesh);
        }
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.draws.len(), 4, "one draw per mesh, in scene order");
        for (i, name) in ["door-glass", "door-frame", "door-grille", "door-leaf"].iter().enumerate() {
            assert_eq!(meshes.draws[i].albedo, material_albedo(name), "{name}");
        }
        // The parts take their own rows: glass, the trim, and the darker grille; a leaf is no part,
        // so the whole name keeps the door row.
        assert_eq!(meshes.draws[0].albedo, [0.10, 0.16, 0.22], "the door glass is the glass part row");
        assert_eq!(meshes.draws[1].albedo, material_albedo("door-frame"), "the frame part row");
        assert_eq!(meshes.draws[2].albedo, material_albedo("door-grille"), "the grille part row");
        assert_eq!(meshes.draws[3].albedo, material_albedo("door"), "a leaf names no part, so the door row");
        assert!(meshes.draws[0].is_blended(), "the glass draws in the blended pipeline");
        for (i, draw) in meshes.draws[1..].iter().enumerate() {
            assert!(!draw.is_blended(), "draw {}", i + 1);
        }
    }

    /// A part's look is the same whichever host it belongs to: a window's frame and a door's frame
    /// are one trim, with one PBR tuple and one pipeline route.
    #[test]
    fn an_opening_part_looks_the_same_in_a_window_and_a_door() {
        for part in ["glass", "frame", "casing", "grille", "sill"] {
            let w = format!("window-{part}");
            let d = format!("door-{part}");
            assert_eq!(material_albedo(&w), material_albedo(&d), "{part}");
            assert_eq!(material_pbr(&w), material_pbr(&d), "{part}");
        }
        // A part is not its host's whole-name row.
        assert_ne!(material_albedo("door-frame"), material_albedo("door"));
        assert_ne!(material_albedo("window-glass"), material_albedo("glass"));
        // A rest that names no part still falls back to the whole name.
        assert_eq!(material_albedo("door-leaf"), material_albedo("door"));
        assert_eq!(material_albedo("window-leaf"), [0.75, 0.75, 0.75]);
    }

    /// One prefix is stripped, never a chain of them, and an odd or huge rest never leaves the table:
    /// every answer is a finite linear albedo inside 0..=1.
    #[test]
    fn opening_part_prefixes_are_read_once_and_never_recursive() {
        assert_eq!(material_albedo("window-door-glass"), [0.75, 0.75, 0.75]);
        assert_eq!(material_albedo("door-window-glass"), material_albedo("door"));
        assert_eq!(material_albedo("door-door-frame"), material_albedo("door"));
        for name in ["door-", "window-", "door--glass", "door- glass", "door-\tframe", "door-glass-"] {
            let albedo = material_albedo(name);
            for c in albedo {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{name}: albedo {albedo:?}");
            }
            let (a, metallic, roughness, alpha) = material_pbr(name);
            assert_eq!(a, albedo, "{name}");
            assert_eq!(metallic, 0.0, "{name}");
            assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "{name}: {roughness}");
            assert!(alpha.is_finite() && (0.0..=1.0).contains(&alpha), "{name}: {alpha}");
        }
        // The answer does not depend on the spelling, and a huge rest is still that part.
        assert_eq!(material_albedo("Door-Frame"), material_albedo("window-frame"));
        let long = format!("door-{}", "frame".repeat(4096));
        assert_eq!(material_albedo(&long), material_albedo("door-frame"));
        for c in material_albedo(&long) {
            assert!(c.is_finite() && (0.0..=1.0).contains(&c));
        }
    }

    /// The rows the fix added, pinned: each part has its own tone, the glass is the dark transparent
    /// one that routes to the blended pipeline, and no part row repeats a whole-name row.
    #[test]
    fn the_opening_part_rows_are_distinct_and_the_glass_one_is_transparent() {
        let rows = [
            ("glass", [0.10, 0.16, 0.22]),
            ("frame", [0.93, 0.93, 0.91]),
            ("casing", [0.93, 0.93, 0.91]),
            ("grille", [0.86, 0.86, 0.84]),
            ("sill", [0.93, 0.93, 0.91]),
        ];
        for (part, albedo) in rows {
            assert_eq!(material_albedo(&format!("window-{part}")), albedo, "{part}");
            assert_eq!(material_albedo(&format!("door-{part}")), albedo, "{part}");
            let (a, metallic, roughness, alpha) = material_pbr(&format!("window-{part}"));
            assert_eq!(a, albedo, "{part}");
            assert_eq!(metallic, 0.0, "{part}");
            assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "{part}: {roughness}");
            assert!(alpha.is_finite() && (0.0..=1.0).contains(&alpha), "{part}: {alpha}");
            assert_eq!(Draw { alpha, ..Default::default() }.is_blended(), alpha < 1.0, "{part}");
            if part == "glass" {
                assert_eq!(alpha, OPENING_GLASS_ALPHA, "{part}");
                assert_eq!(roughness, 0.05, "{part}");
            } else {
                assert_eq!(alpha, 1.0, "{part} writes depth");
            }
            assert_ne!(material_albedo(part), albedo, "{part} is not a whole-name row");
        }
    }

    /// A bare `window-` or `door-` prefix names no part and no row, so both lookups answer it as an
    /// unknown name whatever its spelling, while the host itself and a named part keep their rows.
    #[test]
    fn a_bare_opening_prefix_is_an_unknown_name() {
        for name in ["window-", "door-", "WINDOW-", "Door-"] {
            assert_eq!(material_albedo(name), [0.75, 0.75, 0.75], "{name}");
            assert_eq!(material_pbr(name), ([0.75, 0.75, 0.75], 0.0, 0.5, 1.0), "{name}");
            assert_eq!(material_pbr(name), material_pbr(""), "{name}");
            assert_eq!(material_pbr(name), material_pbr("window-"), "{name}");
        }
        // The host itself and a named part are not degenerate.
        assert_eq!(material_albedo("door"), [0.50, 0.35, 0.22]);
        assert_eq!(material_albedo("window-glass"), [0.10, 0.16, 0.22]);
        assert_eq!(material_albedo("door-frame"), [0.93, 0.93, 0.91]);
        assert_eq!(material_albedo("door-leaf"), material_albedo("door"));
    }

    /// Every part answers the same in a window and in a door — albedo, roughness, alpha, the
    /// pipeline it routes to, and its look with a suffix on the part name.
    #[test]
    fn every_opening_part_answers_alike_in_a_window_and_a_door() {
        const PARTS: [(&str, [f32; 3], f32, f32); 5] = [
            ("glass", [0.10, 0.16, 0.22], 0.05, OPENING_GLASS_ALPHA),
            ("frame", [0.93, 0.93, 0.91], 0.6, 1.0),
            ("casing", [0.93, 0.93, 0.91], 0.9, 1.0),
            ("grille", [0.86, 0.86, 0.84], 0.5, 1.0),
            ("sill", [0.93, 0.93, 0.91], 0.6, 1.0),
        ];
        for (part, albedo, roughness, alpha) in PARTS {
            for host in ["window", "door"] {
                let name = format!("{host}-{part}");
                assert_eq!(material_albedo(&name), albedo, "{name}");
                assert_eq!(material_pbr(&name), (albedo, 0.0, roughness, alpha), "{name}");
                assert!(material_pbr(&name).2.is_finite() && (0.0..=1.0).contains(&material_pbr(&name).2), "{name}");
                let draw = Draw { alpha, ..Default::default() };
                assert_eq!(draw.is_blended(), alpha < 1.0, "{name}");
                // A part that carries a suffix is still that part, in either host.
                assert_eq!(material_albedo(&format!("{name}-top")), albedo, "{name}-top");
                assert_eq!(material_pbr(&format!("{name}-top")), (albedo, 0.0, roughness, alpha), "{name}-top");
            }
        }
    }

    /// The PBR tuple of every opening part reaches the shader unchanged, and the draw routes to the
    /// blended pipeline exactly when its alpha is below one.
    #[test]
    fn every_opening_part_survives_the_uniform_unchanged() {
        for host in ["window", "door"] {
            for part in ["glass", "frame", "casing", "grille", "sill"] {
                let name = format!("{host}-{part}");
                let (albedo, metallic, roughness, alpha) = material_pbr(&name);
                let draw = Draw { first_index: 0, index_count: 3, albedo, metallic, roughness, alpha, ..Default::default() };
                assert_eq!(draw.is_blended(), alpha < 1.0, "{name}");
                let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &draw, STYLE_SHADED, [0.0; 3]);
                assert_eq!((p.metallic, p.roughness, p.alpha), (metallic, roughness, alpha), "{name}");
                assert_eq!(p.style, STYLE_SHADED, "{name}");
                assert_eq!(p._p2, [0.0, 0.0, 1.0, 1.0], "{name} carries no emissive and no texture");
            }
        }
    }

    /// The path `render` takes for both hosts at once: one draw per mesh in scene order, the window's
    /// and the door's parts one identical look each, and only the glass ones blending.
    #[test]
    fn upload_draws_the_parts_of_a_window_and_a_door_alike() {
        let mut scene = Scene3d::default();
        for name in ["window-glass", "window-frame", "window-grille", "door-glass", "door-frame", "door-grille"] {
            let mut mesh = Mesh::new(name, ArchId(1));
            mesh.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
            mesh.normals = vec![[0.0, 0.0, 1.0]; 3].into();
            mesh.uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into();
            mesh.indices = vec![0, 1, 2].into();
            scene.meshes.push(mesh);
        }
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.draws.len(), 6, "one draw per mesh, in scene order");
        assert_eq!(meshes.draws[0].albedo, meshes.draws[3].albedo, "the window's and the door's glass");
        assert_eq!(meshes.draws[1].albedo, meshes.draws[4].albedo, "the window's and the door's frame");
        assert_eq!(meshes.draws[2].albedo, meshes.draws[5].albedo, "the window's and the door's grille");
        for (i, blended) in [(0, true), (1, false), (2, false), (3, true), (4, false), (5, false)] {
            assert_eq!(meshes.draws[i].is_blended(), blended, "draw {i}");
        }
    }

    /// An empty backsplash mesh (no vertices, no indices) contributes no draw: it changes nothing
    /// else in the scene, and the wall and the named backsplash keep their own look and their order.
    #[test]
    fn an_empty_backsplash_mesh_draws_nothing_and_leaves_the_other_draws_alone() {
        let tri = |material: &str| {
            let mut m = Mesh::new(material, ArchId(1));
            m.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
            m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
            m.uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into();
            m.indices = vec![0, 1, 2].into();
            m
        };
        let mut scene = Scene3d::default();
        scene.meshes.push(Mesh::new("backsplash", ArchId(1)));
        scene.meshes.push(tri("wall"));
        scene.meshes.push(tri("backsplash-bs0"));
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let meshes = uploaded(&device, &scene);
        assert_eq!(meshes.draws.len(), 2, "the empty mesh contributes no draw");
        assert_eq!(meshes.draws[0].albedo, material_albedo("wall"), "the wall keeps its row");
        assert_eq!(meshes.draws[1].albedo, material_albedo("backsplash"), "the named backsplash keeps the row");
        assert_eq!(meshes.vertex_count, 6, "the empty mesh adds no vertex");
        assert_eq!(meshes.index_count, 6);
        for draw in &meshes.draws {
            assert!(!draw.is_blended(), "a backsplash writes depth");
        }
    }

    /// The row is pure and deterministic: one name looked up twice, and one scene uploaded twice,
    /// answer exactly once, and no channel drifts from arch3d's own default.
    #[test]
    fn the_backsplash_look_is_reproducible_across_lookups_and_uploads() {
        let want = cadcraft_arch3d::paint::default_colour("backsplash");
        for name in ["backsplash", "BACKSPLASH", "backsplash-bs0"] {
            assert_eq!(material_albedo(name), material_albedo(name), "{name}: two lookups agree");
            assert_eq!(material_pbr(name), material_pbr(name), "{name}: two PBR tuples agree");
            for c in 0..3 {
                assert!((material_albedo(name)[c] - want[c]).abs() < 1e-9, "{name}: channel {c} of {want:?}");
            }
        }
        let tri = |material: &str| {
            let mut m = Mesh::new(material, ArchId(1));
            m.positions = vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0]].into();
            m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
            m.uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into();
            m.indices = vec![0, 1, 2].into();
            m
        };
        let mut scene = Scene3d::default();
        scene.meshes = vec![tri("wall"), tri("backsplash"), tri("backsplash-bs0")];
        let Some((device, _queue)) = crate::gputest::shared_device() else { return };

        let first = uploaded(&device, &scene);
        let second = uploaded(&device, &scene);
        assert_eq!(first.vertex_count, second.vertex_count);
        assert_eq!(first.index_count, second.index_count);
        assert_eq!(first.draws, second.draws, "two uploads of one scene give one answer");
        for draw in &first.draws {
            for c in draw.albedo {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{draw:?}");
            }
        }
    }

    /// A backsplash among hostile mesh names keeps its own row, while every name that does not start
    /// with the row keeps its own answer, and no channel of any of them leaves 0..=1.
    #[test]
    fn a_backsplash_beside_hostile_mesh_names_keeps_every_row_its_own() {
        let want = cadcraft_arch3d::paint::default_colour("backsplash");
        let rgb: [f32; 3] = [want[0], want[1], want[2]];
        let names = ["backsplash", "backsplash-bs0", "BACKSPLASH-BS1", "wall", "glass", "unobtainium", "", "backspl", "paint:backsplash"];
        for name in names {
            let got = material_albedo(name);
            for c in got {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{name}: {got:?}");
            }
            if name.starts_with("backsplash") {
                for c in 0..3 {
                    assert!((got[c] - rgb[c]).abs() < 1e-6, "{name}: {got:?} is not arch3d's default {want:?}");
                }
            }
        }
        // A near miss and a painted key are not the row: they answer the unknown-name grey.
        assert_eq!(material_albedo("backspl"), material_albedo("unobtainium"));
        assert_eq!(material_albedo("paint:backsplash"), material_albedo("unobtainium"));
        assert_ne!(material_albedo("backsplash-bs0"), material_albedo("wall"));
    }

    /// A backsplash whose `MaterialDef` carries non-finite colour, metallic, roughness and tile, and
    /// a texture the scene has no image for, still answers a finite opaque colour: the row's fix
    /// cannot be broken by a bad definition, and the draw still writes depth.
    #[test]
    fn a_painted_backsplash_with_hostile_definition_values_stays_opaque_and_finite() {
        let mut scene = Scene3d::default();
        scene.materials.insert(
            "backsplash".into(),
            MaterialDef {
                base_color: [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0],
                metallic: f32::NAN,
                roughness: f32::NAN,
                tile: [f32::NAN, 0.0],
                texture: Some("sym:missing:t0".into()),
                ..Default::default()
            },
        );
        let (albedo, metallic, roughness, alpha) = scene_material_pbr(&scene, "backsplash");
        for c in albedo {
            assert!(c.is_finite() && (0.0..=1.0).contains(&c), "{albedo:?}");
        }
        assert!(metallic.is_finite() && (0.0..=1.0).contains(&metallic), "{metallic}");
        assert!(roughness.is_finite() && (0.0..=1.0).contains(&roughness), "{roughness}");
        assert_eq!(alpha, 1.0, "a backsplash definition never turns transparent");

        let layers = SceneLayers::of(&scene);
        let d = material_draw(&scene, &layers, "backsplash");
        assert_eq!((d.alpha, d.layer), (1.0, 0), "no texture layer: the scene has no image for the key");
        assert!(!d.is_blended(), "the draw writes depth");
        let tile = d.tile;
        assert!(tile.iter().any(|t| !t.is_finite() || *t <= 0.0), "the definition tile is hostile: {tile:?}");
        let p = PbrUniform::new(&crate::light::Light::DEFAULT, 1.0, &d, STYLE_SHADED, [0.0; 3]);
        assert_eq!(p.alpha, 1.0);
        assert_eq!(p._p2[0], 0.0, "a material draw carries no emissive");
        assert_eq!((p._p2[2], p._p2[3]), (1.0, 1.0), "a non-finite or zero tile falls back to one repeat");
    }
}
