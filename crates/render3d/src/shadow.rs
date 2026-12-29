//! One sun shadow map and the ground plane that receives it.
//!
//! [`build`] renders the scene's depth from the sun into a `Depth32Float` map with an orthographic
//! camera fitted to the scene bounds, or ([`Fitted`]) to what casts a shadow, with texels of about a
//! centimetre up to [`MOST_TEXELS`] a side. A map larger than a texture may be on WebGL2 lies in the
//! layers of an array, as tiles. The main pass binds the map in group 2
//! (uniform in binding 0, depth texture in binding 1, comparison sampler in binding 2) and shades
//! fragments that lie behind the stored depth with ambient light only. The map is read with
//! `textureSampleCompareLevel`, because GLSL ES 3.00 (WebGL2) cannot load a depth texture.

use crate::faults::Filled;
use crate::pipeline::{DEPTH_FORMAT, Draw, GpuMeshes, GpuPipeline, place_layout, vertex_layout};
use crate::shadow_atlas::ShadowAtlas;
use crate::types::{ArchId, Bounds3, Mesh, Scene3d};

/// Edge length of the smallest shadow map in texels.
pub const SHADOW_SIZE: u32 = 1024;

/// Edge length of the largest.
pub const MOST_TEXELS: u32 = 4096;

/// The width a texel should have at most, in metres.
const TEXEL: f64 = 0.0125;

/// The largest layer: what every WebGL2 device has.
const LARGEST_LAYER: u32 = 2048;

/// Margin applied to the light-space extent of the bounds. Of what casts shadows only things the map was not
/// fitted to lie in the rim it leaves; their shadows fade there (lit.wgsl `sun_share`).
const FIT_MARGIN: f64 = 1.2;

/// Depth bias in world units (metres), converted to normalised depth per map.
const BIAS_METRES: f64 = 0.05;

/// The object id of the ground quad; no real arch object uses it.
pub const GROUND_OBJECT: ArchId = ArchId(u32::MAX);

/// WGSL of the depth-only pass.
pub(crate) const DEPTH_SHADER: &str = "
struct Light { vp: mat4x4<f32> };
@group(0) @binding(0) var<uniform> light: Light;
// Where the draw stands (pipeline.rs `place_layout`): the rows of a map to the scene.
struct Place { @location(3) x: vec4<f32>, @location(4) y: vec4<f32>, @location(5) z: vec4<f32> };
fn standing(at: Place, v: vec3<f32>) -> vec3<f32> {
    let q = vec4<f32>(v, 1.0);
    return vec3<f32>(dot(at.x, q), dot(at.y, q), dot(at.z, q));
}
@vertex fn vs(@location(0) own: vec3<f32>, at: Place) -> @builtin(position) vec4<f32> {
    let pos = standing(at, own);
    return light.vp * vec4<f32>(pos, 1.0);
}
";

/// WGSL of the clipped depth-only pass: the vertex stage passes the world position and the
/// fragment stage discards outside the view's clip box, so clipped geometry casts nothing.
pub(crate) const DEPTH_CLIP_SHADER: &str = "
struct Light { vp: mat4x4<f32>, clip_min: vec4<f32>, clip_max: vec4<f32> };
@group(0) @binding(0) var<uniform> light: Light;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) wpos: vec3<f32> };
// Where the draw stands (pipeline.rs `place_layout`): the rows of a map to the scene.
struct Place { @location(3) x: vec4<f32>, @location(4) y: vec4<f32>, @location(5) z: vec4<f32> };
fn standing(at: Place, v: vec3<f32>) -> vec3<f32> {
    let q = vec4<f32>(v, 1.0);
    return vec3<f32>(dot(at.x, q), dot(at.y, q), dot(at.z, q));
}
@vertex fn vs(@location(0) own: vec3<f32>, at: Place) -> VOut {
    let pos = standing(at, own);
    var o: VOut;
    o.pos = light.vp * vec4<f32>(pos, 1.0);
    o.wpos = pos;
    return o;
}
@fragment fn fs(v: VOut) {
    if (any(v.wpos < light.clip_min.xyz) || any(v.wpos > light.clip_max.xyz)) {
        discard;
    }
}
";

/// WGSL of the depth pass of the draws with holes ([`Holes`]): the clipped pass, and a fragment of a
/// hole (its colour layer under half alpha) is discarded too, so light falls through.
pub(crate) const DEPTH_HOLES_SHADER: &str = "
struct Light { vp: mat4x4<f32>, clip_min: vec4<f32>, clip_max: vec4<f32> };
// x and y = repeats per UV unit, z = the layer of the colour array.
struct Holes { place: vec4<f32> };
@group(0) @binding(0) var<uniform> light: Light;
@group(1) @binding(0) var mat_tex: texture_2d_array<f32>;
@group(1) @binding(1) var mat_samp: sampler;
@group(2) @binding(0) var<uniform> holes: Holes;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) wpos: vec3<f32>, @location(1) uv: vec2<f32> };
// Where the draw stands (pipeline.rs `place_layout`): the rows of a map to the scene.
struct Place { @location(3) x: vec4<f32>, @location(4) y: vec4<f32>, @location(5) z: vec4<f32> };
fn standing(at: Place, v: vec3<f32>) -> vec3<f32> {
    let q = vec4<f32>(v, 1.0);
    return vec3<f32>(dot(at.x, q), dot(at.y, q), dot(at.z, q));
}
@vertex fn vs(@location(0) own: vec3<f32>, at: Place, @location(2) uv: vec2<f32>) -> VOut {
    let pos = standing(at, own);
    var o: VOut;
    o.pos = light.vp * vec4<f32>(pos, 1.0);
    o.wpos = pos;
    o.uv = uv * holes.place.xy;
    return o;
}
@fragment fn fs(v: VOut) {
    let alpha = textureSample(mat_tex, mat_samp, v.uv, i32(holes.place.z)).a;
    if (alpha < 0.5 || any(v.wpos < light.clip_min.xyz) || any(v.wpos > light.clip_max.xyz)) {
        discard;
    }
}
";

/// The uniform of a clipped depth pass: the light matrix, then the clip box (96 bytes).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ClipPassUniform {
    light_view_proj: [[f32; 4]; 4],
    clip_min: [f32; 4],
    clip_max: [f32; 4],
}

/// Bytes of a depth pass's uniform: the 64-byte light matrix, or with a clip box the 96-byte
/// matrix plus box (the clipped pipeline's layout).
pub(crate) fn pass_bytes(matrix: &[[f32; 4]; 4], clip: Option<[[f32; 3]; 2]>) -> Vec<u8> {
    match clip {
        None => bytemuck::bytes_of(matrix).to_vec(),
        Some([lo, hi]) => bytemuck::bytes_of(&ClipPassUniform {
            light_view_proj: *matrix,
            clip_min: [lo[0], lo[1], lo[2], 0.0],
            clip_max: [hi[0], hi[1], hi[2], 0.0],
        })
        .to_vec(),
    }
}

/// A depth-only pass: its uniform layout (group 0) and pipeline. The default is fragment-free with a
/// 64-byte light-matrix uniform; `clipped` is the second pipeline with a fragment stage that
/// discards outside the clip box and a 96-byte uniform ([`pass_bytes`]).
pub(crate) struct DepthPass {
    pub bgl: wgpu::BindGroupLayout,
    pub pipeline: wgpu::RenderPipeline,
    /// The pipeline of the draws with holes.
    pub holes: Option<wgpu::RenderPipeline>,
    /// Size in bytes of the uniform the pass reads.
    pub uniform_size: u64,
}

/// What a depth pass needs to draw the meshes whose texture has holes: the material textures and,
/// per such draw, where its texels are.
pub(crate) struct Holes {
    texture_layout: wgpu::BindGroupLayout,
    textures: wgpu::BindGroup,
    place_layout: wgpu::BindGroupLayout,
    places: wgpu::BindGroup,
    stride: u32,
}

impl Holes {
    /// The holes of `draws`, whose layers are in `gpu`'s arrays; `None` when no draw has any.
    pub fn of(device: &wgpu::Device, gpu: &GpuPipeline, draws: &[Draw]) -> Option<Holes> {
        const SIZE: u64 = 16;
        let stride = crate::pipeline::stride_for(u64::from(device.limits().min_uniform_buffer_offset_alignment));
        let mut bytes = Vec::new();
        for d in draws.iter().filter(|d| d.cutout) {
            let per = d.tile.map(|t| if t.is_finite() && t > 0.0 && (1.0 / t).is_finite() { 1.0 / t } else { 1.0 });
            let at = bytes.len();
            bytes.extend_from_slice(bytemuck::bytes_of(&[per[0], per[1], d.layer as f32, 0.0]));
            bytes.resize(at + stride as usize, 0u8);
        }
        if bytes.is_empty() {
            return None;
        }
        let place_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render3d shadow holes"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: std::num::NonZero::new(SIZE),
                },
                count: None,
            }],
        });
        let buffer = device.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("render3d shadow holes"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let places = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d shadow holes"),
            layout: &place_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buffer, offset: 0, size: std::num::NonZero::new(SIZE) }),
            }],
        });
        Some(Holes {
            texture_layout: gpu.tex_bgl.clone(),
            textures: gpu.tex_bind_group.clone(),
            place_layout,
            places,
            stride: u32::try_from(stride).ok()?,
        })
    }
}

/// The clip box a depth pass over `meshes` runs with: the view's, or, when some draws have holes
/// (their pipeline always clips), one that keeps everything.
pub(crate) fn pass_clip(meshes: &GpuMeshes, clip: Option<[[f32; 3]; 2]>) -> Option<[[f32; 3]; 2]> {
    clip.or_else(|| meshes.holes.as_ref().map(|_| [[f32::MIN; 3], [f32::MAX; 3]]))
}

/// Draw the meshes of `meshes` that `casts` picks into a depth pass whose group 0 is `group`.
pub(crate) fn draw_casters(
    pass: &mut wgpu::RenderPass<'_>,
    depth: &DepthPass,
    group: &wgpu::BindGroup,
    meshes: &GpuMeshes,
    casts: impl Fn(&Draw) -> bool,
) {
    if meshes.draws.is_empty() {
        return;
    }
    pass.set_pipeline(&depth.pipeline);
    pass.set_bind_group(0, group, &[]);
    let mut bound = None;
    let with_holes = depth.holes.as_ref().zip(meshes.holes.as_ref());
    for d in meshes.draws.iter().filter(|d| casts(d) && !(d.cutout && with_holes.is_some())) {
        meshes.draw(pass, d, &mut bound);
    }
    let Some((pipeline, holes)) = with_holes else { return };
    pass.set_pipeline(pipeline);
    pass.set_bind_group(1, &holes.textures, &[]);
    for (i, d) in (0u32..).zip(meshes.draws.iter().filter(|d| d.cutout)).filter(|(_, d)| casts(d)) {
        pass.set_bind_group(2, &holes.places, &[i * holes.stride]);
        meshes.draw(pass, d, &mut bound);
    }
}

/// Build the depth pass `label` (clipped or not) and, for `holes`, the pipeline of the draws that
/// have them (which needs `clipped`); `None` when its shader cannot be made.
pub(crate) fn depth_pass(device: &wgpu::Device, label: &str, clipped: bool, holes: Option<&Holes>) -> Option<DepthPass> {
    let uniform_size: u64 = if clipped { 96 } else { 64 };
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: if clipped { wgpu::ShaderStages::VERTEX_FRAGMENT } else { wgpu::ShaderStages::VERTEX },
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: std::num::NonZero::new(uniform_size),
            },
            count: None,
        }],
    });
    let pipeline = depth_pipeline(device, label, if clipped { "shadow-depth-clip" } else { "shadow-depth" }, &[Some(&bgl)], clipped)?;
    let holes = match holes.filter(|_| clipped) {
        Some(h) => {
            let groups = [Some(&bgl), Some(&h.texture_layout), Some(&h.place_layout)];
            Some(depth_pipeline(device, label, "shadow-depth-holes", &groups, true)?)
        }
        None => None,
    };
    Some(DepthPass { bgl, pipeline, holes, uniform_size })
}

/// A depth-only pipeline of the registry's shader `shader`, with its fragment stage when `fragment`.
fn depth_pipeline(
    device: &wgpu::Device,
    label: &str,
    shader: &str,
    groups: &[Option<&wgpu::BindGroupLayout>],
    fragment: bool,
) -> Option<wgpu::RenderPipeline> {
    let module = crate::shader_registry::module(device, shader)?;
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: groups, immediate_size: 0 });
    Some(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            buffers: &[Some(vertex_layout()), Some(place_layout())],
            compilation_options: Default::default(),
        },
        // No culling: arch3d's winding is not consistent, and front faces must cast too.
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState { count: 1, mask: !0, alpha_to_coverage_enabled: false },
        fragment: fragment.then(|| wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    }))
}

/// Shadow lookup appended to the mesh shader, cut before the mesh `fs` (so `shade_parts` and the
/// hook functions are in scope). The new `fs` returns the lit colour, or ambient only when the
/// fragment is behind the stored depth.
pub(crate) const LOOKUP_WGSL: &str = "
// params: x = the depth bias, y = how many layers the map has along a side.
struct ShadowU { vp: mat4x4<f32>, params: vec4<f32> };
@group(2) @binding(0) var<uniform> sh: ShadowU;
@group(2) @binding(1) var shadow_tex: texture_depth_2d_array;
@group(2) @binding(2) var shadow_cmp: sampler_comparison;

@fragment fn fs(v: VOut) -> @location(0) vec4<f32> {
    let s = shade_parts(v);
    if (s.keep != 0u) {
        return vec4<f32>(s.direct, s.alpha);
    }
    var direct = s.direct;
    let at = off_the_face(sh.vp, f32(textureDimensions(shadow_tex).x) * sh.params.y, sh.params.x, v.wpos, face_normal(v.wpos));
    let lc = sh.vp * vec4<f32>(at, 1.0);
    let ndc = lc.xyz / lc.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x >= 0.0 && uv.x < 1.0 && uv.y >= 0.0 && uv.y < 1.0 && ndc.z >= 0.0 && ndc.z <= 1.0) {
        // Lit when ndc.z - bias <= stored; the Nearest, ClampToEdge sampler picks the texel.
        let tile = floor(uv * sh.params.y);
        let layer = i32(tile.y * sh.params.y + tile.x);
        if (textureSampleCompareLevel(shadow_tex, shadow_cmp, uv * sh.params.y - tile, layer, ndc.z - sh.params.x) < 0.5) {
            direct = vec3<f32>(0.0);
        }
    }
    if (glass_on()) {
        return clear_glass(direct, plain_sky(), s.n, v.wpos);
    }
    return vec4<f32>(finish_color(direct + base_ambient(s.albedo, s.metallic, s.n) * s.occlusion), s.alpha);
}
";

/// Uniform of the main pass: the light matrix, `params.x` = depth bias (normalised), `params.y` = the map's
/// layers along a side.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadowUniform {
    light_view_proj: [[f32; 4]; 4],
    params: [f32; 4],
}

/// A built shadow map and the bind group (group 2) that lets the main pass sample it.
pub struct ShadowMap {
    /// The depth the sun pass rendered: `tiles` x `tiles` layers, row by row.
    pub view: wgpu::TextureView,
    /// Group 2 of the shadowed main pipelines: uniform (binding 0) and depth view (binding 1).
    pub bind_group: wgpu::BindGroup,
    /// Column-major light view·projection (`clip = M · [p, 1]`, depth 0..1).
    pub light_view_proj: [[f32; 4]; 4],
    /// Edge length of all of it in texels.
    pub size: u32,
    /// How many layers lie along a side.
    pub tiles: u32,
    /// Depth bias in normalised depth (the lit pipelines' `FrameU.sun.x`).
    pub bias: f32,
    #[cfg(test)]
    pub(crate) texture: wgpu::Texture,
}

/// Layout of group 2 of the shadowed main pass.
pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("render3d shadow bind group layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZero::new(std::mem::size_of::<ShadowUniform>() as u64),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
        ],
    })
}

/// The comparison sampler every shadow lookup uses: compare `LessEqual` (the reference is lit when
/// it is at most the stored depth), Nearest, ClampToEdge. Depth textures cannot be loaded on WebGL2,
/// so the lit shaders read them through it.
pub(crate) fn comparison_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("render3d shadow comparison sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        compare: Some(wgpu::CompareFunction::LessEqual),
        ..Default::default()
    })
}

/// The shadowed mesh shader: `mesh.wgsl` cut before its `fs`, then [`LOOKUP_WGSL`]; `None` when the
/// mesh shader has no such `fs`.
pub(crate) fn mesh_shadow_source() -> Option<String> {
    let (before, _) = crate::pipeline::SHADER.split_once(crate::lit::MESH_FRAGMENT)?;
    Some(format!("{before}\n{LOOKUP_WGSL}"))
}

/// The shadowed variants of the main-pass pipelines (opaque and glass).
pub(crate) struct ShadowPipelines {
    pub opaque: wgpu::RenderPipeline,
    pub glass: wgpu::RenderPipeline,
}

impl ShadowPipelines {
    /// Build the pipelines over `gpu`'s group 0/1 layouts plus the shadow layout.
    pub fn new(device: &wgpu::Device, gpu: &GpuPipeline) -> Option<Self> {
        let module = crate::shader_registry::module(device, "mesh-shadow")?;
        let shadow_bgl = bind_group_layout(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("render3d shadowed pipeline layout"),
            bind_group_layouts: &[Some(&gpu.bgl), Some(&gpu.pbr_bgl), Some(&shadow_bgl), Some(&gpu.tex_bgl)],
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
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: crate::pipeline::FILL_DEPTH_BIAS,
                }),
                multisample: wgpu::MultisampleState { count: 1, mask: !0, alpha_to_coverage_enabled: false },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState { format: crate::pipeline::COLOR_FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Some(ShadowPipelines {
            opaque: make("render3d shadowed pipeline", true, None),
            glass: make("render3d shadowed glass pipeline", false, Some(wgpu::BlendState::ALPHA_BLENDING)),
        })
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(a, a).sqrt();
    (len.is_finite() && len > 1e-12).then(|| [a[0] / len, a[1] / len, a[2] / len])
}

/// Whether `bounds` is a finite box with a positive extent in at least one axis.
fn bounds_usable(b: &Bounds3) -> bool {
    let finite = b.min.iter().chain(b.max.iter()).all(|v| v.is_finite());
    finite && (0..3).all(|i| b.max[i] >= b.min[i]) && (0..3).any(|i| b.max[i] > b.min[i])
}

/// The sun's orthographic view·projection fitted to `bounds` (×[`FIT_MARGIN`]), and the
/// light-space depth range in world units. `None` for an unusable light or bounds.
#[cfg(test)]
fn fit(light_dir: [f32; 3], bounds: &Bounds3) -> Option<([[f32; 4]; 4], f64)> {
    fit_to(light_dir, bounds, bounds).map(|f| (f.0, f.1))
}

/// The sun's orthographic view·projection that takes in all that `casters` shade in `bounds`, the
/// light-space depth range and how wide it is, in world units.
fn fit_to(light_dir: [f32; 3], bounds: &Bounds3, casters: &Bounds3) -> Option<([[f32; 4]; 4], f64, f64)> {
    if !light_dir.iter().all(|v| v.is_finite()) || !bounds_usable(bounds) || !bounds_usable(casters) {
        return None;
    }
    // Reject suns at or below the horizon. We check the unnormalized Z component to catch
    // low-elevation suns even if they are not unit vectors (e.g. [1, 0, 0.01]).
    // A Z of 0.01 or less is considered too low for a shadow map.
    if f64::from(light_dir[2]) <= 0.01 {
        return None;
    }
    let d = norm([f64::from(light_dir[0]), f64::from(light_dir[1]), f64::from(light_dir[2])])?;
    if d[2] <= 0.01 {
        return None;
    }
    // The light looks from the sun toward the scene.
    let f = [-d[0], -d[1], -d[2]];
    let up = if d[2] > 0.99 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let r = norm(cross(f, up))?;
    let u = cross(r, f);
    let c = [(bounds.min[0] + bounds.max[0]) * 0.5, (bounds.min[1] + bounds.max[1]) * 0.5, (bounds.min[2] + bounds.max[2]) * 0.5];
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    // Across, what casts shadows; in depth, all that receives them.
    for (k, (axis, b)) in [(r, casters), (u, casters), (f, bounds)].into_iter().enumerate() {
        for corner in 0..8u32 {
            let q = [0, 1, 2].map(|i| if corner >> i & 1 == 0 { b.min[i] } else { b.max[i] } - c[i]);
            let v = dot(axis, q);
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    let half_x = ((hi[0] - lo[0]) * 0.5 * FIT_MARGIN).max(1e-6);
    let half_y = ((hi[1] - lo[1]) * 0.5 * FIT_MARGIN).max(1e-6);
    let mid_x = (hi[0] + lo[0]) * 0.5;
    let mid_y = (hi[1] + lo[1]) * 0.5;
    // Pad depth so geometry just outside the box (the ground ring) still lands in range.
    let pad = ((hi[2] - lo[2]) * 0.1).max(1e-3);
    let near = lo[2] - pad;
    let range = (hi[2] - lo[2]) + 2.0 * pad;
    // clip = M · [p - c, 1]; fold the centre into the translation column.
    let row =
        |axis: [f64; 3], scale: f64, offset: f64| -> [f64; 4] { [axis[0] * scale, axis[1] * scale, axis[2] * scale, -dot(axis, c) * scale - offset] };
    let rows = [row(r, 1.0 / half_x, mid_x / half_x), row(u, 1.0 / half_y, mid_y / half_y), row(f, 1.0 / range, near / range), [0.0, 0.0, 0.0, 1.0]];
    let mut m = [[0.0f32; 4]; 4];
    for (ri, rw) in rows.iter().enumerate() {
        for (ci, v) in rw.iter().enumerate() {
            let v = *v as f32;
            if !v.is_finite() {
                return None;
            }
            m[ci][ri] = v;
        }
    }
    Some((m, range, 2.0 * half_x.max(half_y)))
}

/// Render the depth of `meshes` from the sun into a [`ShadowMap`]. `light_dir` points from the
/// surface toward the sun. `None` when it is non-finite, at or below the horizon (`z <= 0.01`
/// after normalising) or `bounds` is empty or non-finite. Blended (glass) draws cast nothing.
pub fn build(device: &wgpu::Device, queue: &wgpu::Queue, meshes: &GpuMeshes, light_dir: [f32; 3], bounds: &Bounds3) -> Option<ShadowMap> {
    build_clipped(device, queue, meshes, light_dir, bounds, None)
}

/// [`build`] for a view with a clip box `[min, max]`: geometry outside the box casts nothing (the
/// second, fragment-discarding depth pipeline). `None` is [`build`] exactly.
pub fn build_clipped(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    meshes: &GpuMeshes,
    light_dir: [f32; 3],
    bounds: &Bounds3,
    clip: Option<[[f32; 3]; 2]>,
) -> Option<ShadowMap> {
    let (light_view_proj, range, _) = fit_to(light_dir, bounds, bounds)?;
    Fitted { light_view_proj, range, size: SHADOW_SIZE }.build(device, queue, meshes, clip)
}

/// The box around nothing: any other box added to it is what it becomes.
const NOTHING: Bounds3 = Bounds3::new([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);

/// How many texels of the largest map the side of a path must be high for the map to take the path in: a driveway
/// 10 cm thick counts as long as all of it and the house are less than 57 m wide. A lower one would cost the
/// shadows of the house more than its own is worth.
const PATH_TEXELS: f64 = 6.0;

/// What of a scene can shade something wherever the sun is: all but the terrain and the paths on it.
pub(crate) struct Standing {
    bounds: Bounds3,
    /// The meshes of the ground: the terrain, and paths.
    terrain: Vec<usize>,
    paths: Vec<usize>,
}

impl Standing {
    pub fn of(scene: &Scene3d) -> Standing {
        let mut out = Standing { bounds: NOTHING, terrain: Vec::new(), paths: Vec::new() };
        for (i, m) in scene.meshes.iter().enumerate() {
            match cadcraft_arch3d::probe::part_of(m) {
                "terrain" => out.terrain.push(i),
                "path" => out.paths.push(i),
                _ if m.positions.is_empty() => {}
                _ => {
                    let [min, max] = m.positions.reach().map(|p| p.map(f64::from));
                    out.bounds.extend(&Bounds3::new(min, max));
                }
            }
        }
        out
    }

    /// The box around what casts shadows in `scene` under a sun in direction `sun`: what stands in it, the
    /// sides of the ground turned away from the sun, and the paths whose shadows a map can show. All of the
    /// scene where that is nothing.
    pub fn casters(&self, scene: &Scene3d, sun: [f32; 3]) -> Bounds3 {
        let meshes = |of: &[usize]| of.iter().filter_map(|i| scene.meshes.get(*i)).collect::<Vec<_>>();
        let mut found = self.bounds;
        for m in meshes(&self.terrain) {
            if let Some(shaded) = shaded_sides(m, sun, true) {
                found.extend(&shaded.bounds);
            }
        }
        let mut paths: Vec<Sides> = meshes(&self.paths).into_iter().filter_map(|m| shaded_sides(m, sun, false)).collect();
        paths.sort_by(|a, b| b.height.total_cmp(&a.height));
        for path in paths {
            let mut both = found;
            both.extend(&path.bounds);
            if fit_to(sun, &both, &both).is_some_and(|(_, _, width)| path.height * f64::from(MOST_TEXELS) >= PATH_TEXELS * width) {
                found = both;
            }
        }
        if bounds_usable(&found) { found } else { scene.bounds }
    }
}

/// Some sides of a mesh.
struct Sides {
    /// The box around them.
    bounds: Bounds3,
    /// The longest upright edge of one.
    height: f64,
}

/// The sides of the ground `m` that are turned away from the sun or upright: whatever the ground shades is behind
/// one of them. Its underside is not among them, nor, of a `solid` ground, the skirt around it, which reaches
/// down to its lowest place.
fn shaded_sides(m: &Mesh, sun: [f32; 3], solid: bool) -> Option<Sides> {
    let at = |i: &u32| m.positions.get(*i as usize).map(|p| p.map(f64::from));
    let lowest = if solid { m.positions.iter().map(|p| f64::from(p[2])).fold(f64::INFINITY, f64::min) } else { f64::NEG_INFINITY };
    let sun = sun.map(f64::from);
    let mut found: Option<Sides> = None;
    for t in m.indices.chunks_exact(3) {
        let (Some(a), Some(b), Some(c)) = (at(&t[0]), at(&t[1]), at(&t[2])) else { continue };
        if [a, b, c].iter().any(|p| p[2] <= lowest + 1e-6) {
            continue;
        }
        let side = |p: [f64; 3]| [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
        let n = cross(side(b), side(c));
        // The underside of a path lies on the terrain.
        let faces_down = !solid && n[2] < 0.0;
        if dot(n, sun) * n[2] > 0.0 || faces_down || dot(n, n) <= 0.0 {
            continue;
        }
        let s = found.get_or_insert(Sides { bounds: NOTHING, height: 0.0 });
        for (p, q) in [(a, b), (b, c), (c, a)] {
            s.bounds.extend(&Bounds3::new(p, p));
            if p[0] == q[0] && p[1] == q[1] {
                s.height = s.height.max((p[2] - q[2]).abs());
            }
        }
    }
    found
}

/// [`Standing::casters`] of a scene looked at once.
#[cfg(test)]
fn casters(scene: &Scene3d, sun: [f32; 3]) -> Bounds3 {
    Standing::of(scene).casters(scene, sun)
}

/// Whether a draw within the box `reach` can leave something in the map of the light matrix `m`.
fn in_map(m: &[[f32; 4]; 4], [lo, hi]: &[[f32; 3]; 2]) -> bool {
    (0..2).all(|r| {
        let row = [m[0][r], m[1][r], m[2][r]];
        let end = |far: bool| (0..3).map(|k| if (row[k] > 0.0) == far { row[k] * hi[k] } else { row[k] * lo[k] }).sum::<f32>() + m[3][r];
        // Nearly out is in, and so is what is no number.
        !(end(true) < -1.001 || end(false) > 1.001)
    })
}

/// A sun map to be built: its matrix, its depth range in metres and its texels along a side.
pub(crate) struct Fitted {
    light_view_proj: [[f32; 4]; 4],
    range: f64,
    size: u32,
}

impl Fitted {
    /// The map of the shadows that `casters` throw in `bounds`, as fine as a map may be.
    pub fn new(light_dir: [f32; 3], bounds: &Bounds3, casters: &Bounds3) -> Option<Fitted> {
        let (light_view_proj, range, width) = fit_to(light_dir, bounds, casters)?;
        let mut size = SHADOW_SIZE;
        while size < MOST_TEXELS && width / f64::from(size) > TEXEL {
            size *= 2;
        }
        Some(Fitted { light_view_proj, range, size })
    }

    pub fn build(self, device: &wgpu::Device, queue: &wgpu::Queue, meshes: &GpuMeshes, clip: Option<[[f32; 3]; 2]>) -> Option<ShadowMap> {
        let Fitted { light_view_proj, range, size } = self;
        let tiles = size.div_ceil(device.limits().max_texture_dimension_2d.clamp(1, LARGEST_LAYER));
        let edge = size / tiles;

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render3d shadow map"),
            size: wgpu::Extent3d { width: edge, height: edge, depth_or_array_layers: ShadowAtlas::texture_layers(tiles * tiles) },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            #[cfg(test)]
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            #[cfg(not(test))]
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });

        let uniform = ShadowUniform { light_view_proj, params: [(BIAS_METRES / range) as f32, tiles as f32, 0.0, 0.0] };
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render3d shadow uniform"),
            size: std::mem::size_of::<ShadowUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&uniform));
        let sampler = comparison_sampler(device);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d shadow bind group"),
            layout: &bind_group_layout(device),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });

        // The depth pass has its own group so the map is never bound while it is the attachment.
        let clip = pass_clip(meshes, clip);
        let depth = depth_pass(device, "render3d shadow depth", clip.is_some(), meshes.holes.as_ref())?;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("render3d shadow") });
        for layer in 0..tiles * tiles {
            let tile = tile_of(&light_view_proj, tiles, layer);
            let pass_buffer = device.filled(&wgpu::util::BufferInitDescriptor {
                label: Some("render3d shadow pass uniform"),
                contents: &pass_bytes(&tile, clip),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let pass_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("render3d shadow pass bind group"),
                layout: &depth.bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: pass_buffer.as_entire_binding() }],
            });
            let target = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render3d shadow depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            draw_casters(&mut pass, &depth, &pass_group, meshes, |d| !d.is_blended() && in_map(&tile, &d.reach));
        }
        queue.submit([encoder.finish()]);

        Some(ShadowMap {
            view,
            bind_group,
            light_view_proj,
            size,
            tiles,
            bias: uniform.params[0],
            #[cfg(test)]
            texture,
        })
    }
}

/// The part of the light matrix `m` that fills layer `layer` of `tiles` x `tiles`, row by row from the top.
fn tile_of(m: &[[f32; 4]; 4], tiles: u32, layer: u32) -> [[f32; 4]; 4] {
    let n = tiles as f32;
    let (x, y) = ((layer % tiles) as f32, (layer / tiles) as f32);
    m.map(|c| [n * c[0] + (n - 1.0 - 2.0 * x) * c[3], n * c[1] + (2.0 * y - n + 1.0) * c[3], c[2], c[3]])
}

/// The bounds that receive shadows: `scene`, joined with the extent of the
/// [`ground_mesh`] quad when `ground` is drawn. Fit the sun's frustum to this so ground beyond
/// the scene's own box (where a low sun throws long shadows) lands inside the shadow map.
/// Non-finite `scene` bounds are returned unchanged.
pub(crate) fn receiver_bounds(scene: &Bounds3, ground: bool) -> Bounds3 {
    let mut b = Bounds3::new(scene.min, scene.max);
    if !ground {
        return b;
    }
    for p in ground_mesh(scene).positions {
        let q = Bounds3::new([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])], [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
        b.extend(&q);
    }
    b
}

/// One upward-facing quad at `z = bounds.min[2]` spanning `bounds` expanded by twice its largest
/// side on every edge, material `"ground"`, object [`GROUND_OBJECT`]. Empty for non-finite bounds.
///
/// This mesh is drawn by the renderer when `ground: true` but is not part of `Scene3d::meshes`, so
/// picking against the scene alone misses it. The CLI's sample visibility check adds it to a
/// temporary scene clone when `ground` is on.
pub fn ground_mesh(bounds: &Bounds3) -> Mesh {
    let mut m = Mesh::new("ground", GROUND_OBJECT);
    if !bounds.min.iter().chain(bounds.max.iter()).all(|v| v.is_finite()) {
        return m;
    }
    let side = (0..3).map(|i| (bounds.max[i] - bounds.min[i]).abs()).fold(0.0f64, f64::max).max(1.0);
    let grow = 2.0 * side;
    let (x0, x1) = (bounds.min[0].min(bounds.max[0]) - grow, bounds.min[0].max(bounds.max[0]) + grow);
    let (y0, y1) = (bounds.min[1].min(bounds.max[1]) - grow, bounds.min[1].max(bounds.max[1]) + grow);
    let z = bounds.min[2] as f32;
    for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
        let (x, y) = (x as f32, y as f32);
        m.positions.push([x, y, z]);
        m.normals.push([0.0, 0.0, 1.0]);
        m.uvs.push([x, y]);
    }
    m.indices = vec![0, 1, 2, 0, 2, 3].into();
    m.level_elevation = bounds.min[2];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offscreen::Offscreen;

    fn cuboid(material: &str, min: [f32; 3], max: [f32; 3]) -> Mesh {
        let mut m = Mesh::new(material, ArchId(1));
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        let faces: [[[f32; 3]; 4]; 6] = [
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
            [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
            [[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]],
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]],
        ];
        for quad in faces {
            let base = m.positions.len() as u32;
            for p in quad {
                m.positions.push(p);
                m.normals.push([0.0, 0.0, 1.0]);
                m.uvs.push([p[0], p[2]]);
            }
            m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        m
    }

    /// A 12 m slab with a 2 m × 2 m × 3 m block in the middle.
    fn block_scene() -> Scene3d {
        let mut s = Scene3d::default();
        s.meshes.push(cuboid("floor", [-6.0, -6.0, -0.1], [6.0, 6.0, 0.0]));
        s.meshes.push(cuboid("wall", [-1.0, -1.0, 0.0], [1.0, 1.0, 3.0]));
        s.bounds = Bounds3::new([-6.0, -6.0, -0.1], [6.0, 6.0, 3.0]);
        s
    }

    fn sun_from_south() -> [f32; 3] {
        [0.0, -0.5, 0.8]
    }

    /// Read the whole shadow map back as depths.
    fn read_depth(device: &wgpu::Device, queue: &wgpu::Queue, sm: &ShadowMap) -> Vec<f32> {
        read_layer(device, queue, sm, 0)
    }

    /// Read one layer of the map back.
    fn read_layer(device: &wgpu::Device, queue: &wgpu::Queue, sm: &ShadowMap, layer: u32) -> Vec<f32> {
        let size = sm.size / sm.tiles;
        let row = size * 4;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow readback"),
            size: u64::from(row) * u64::from(size),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &sm.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                aspect: wgpu::TextureAspect::DepthOnly,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(size) },
            },
            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        );
        let idx = queue.submit([enc.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::Wait { submission_index: Some(idx), timeout: Some(std::time::Duration::from_secs(20)) });
        let data = slice.get_mapped_range().map(|r| bytemuck::cast_slice::<u8, f32>(&r).to_vec()).unwrap_or_default();
        buffer.unmap();
        data
    }

    fn depth_at(sm: &ShadowMap, depths: &[f32], p: [f32; 3]) -> f32 {
        let m = &sm.light_view_proj;
        let mut c = [0.0f32; 4];
        for (i, v) in c.iter_mut().enumerate() {
            *v = m[0][i] * p[0] + m[1][i] * p[1] + m[2][i] * p[2] + m[3][i];
        }
        let x = ((c[0] / c[3]) * 0.5 + 0.5) * sm.size as f32;
        let y = (0.5 - (c[1] / c[3]) * 0.5) * sm.size as f32;
        let xi = x.clamp(0.0, sm.size as f32 - 1.0) as usize;
        let yi = y.clamp(0.0, sm.size as f32 - 1.0) as usize;
        depths.get(yi * sm.size as usize + xi).copied().unwrap_or(1.0)
    }

    /// Level ground around a house takes no texel from it, a hill that shades its own far side does.
    #[test]
    fn the_map_is_fitted_to_what_casts_shadows() {
        let ground = |top: f32| {
            let mut m = Mesh::new("terrain", ArchId(9));
            m.positions =
                vec![[-40.0, -40.0, 0.0], [40.0, -40.0, 0.0], [40.0, 40.0, 0.0], [-40.0, 40.0, 0.0], [0.0, 0.0, top], [0.0, 0.0, -1.0]].into();
            m.indices = vec![0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4, 0, 1, 5, 1, 2, 5, 2, 3, 5, 3, 0, 5].into();
            m
        };
        let scene = |top: f32| {
            let mut s = block_scene();
            s.meshes.push(ground(top));
            s.bounds = Bounds3::new([-40.0, -40.0, -1.0], [40.0, 40.0, 100.0]);
            s
        };
        let sun = crate::light::Light::new(sun_from_south(), 0.1).normalized().dir;
        let house = Bounds3::new([-6.0, -6.0, -0.1], [6.0, 6.0, 3.0]);
        // A path to the end of the lot lies on the ground as well.
        let mut with_path = scene(4.0);
        with_path.meshes.push(cuboid("path-road-asphalt", [-40.0, 10.0, 0.0], [40.0, 14.0, 0.1]));
        let close = |a: Bounds3, b: Bounds3| (0..3).all(|i| (a.min[i] - b.min[i]).abs() < 1e-6 && (a.max[i] - b.max[i]).abs() < 1e-6);
        assert!(close(casters(&scene(0.0), sun), house));
        assert!(close(casters(&with_path, sun), house));
        assert!(close(casters(&scene(4.0), sun), house), "a gentle slope lies in the sun all over");
        assert!(close(casters(&scene(100.0), sun), Bounds3::new([-40.0, -6.0, -0.1], [40.0, 40.0, 100.0])), "the far side of a steep hill");
        let s = scene(0.0);
        let fine = Fitted::new(sun, &s.bounds, &casters(&s, sun)).expect("a fit");
        let coarse = Fitted::new(sun, &s.bounds, &s.bounds).expect("a fit");
        assert_eq!((fine.size, coarse.size), (2048, MOST_TEXELS));
        assert!((fine.range - coarse.range).abs() < 1e-9, "all of the ground is in the depth of the map");
    }

    /// A house sits in a shallow cut on a large lot: the cut's sides count, the lot does not. Paths count where
    /// their shadow is worth the finer texels it costs.
    #[test]
    fn a_cut_and_a_path_count_for_themselves() {
        let mut lot = Mesh::new("terrain", ArchId(9));
        let mut quad = |corners: [[f32; 3]; 4]| {
            let base = lot.positions.len() as u32;
            lot.positions.extend(corners);
            lot.indices.extend([0, 1, 2, 0, 2, 3].map(|k| base + k));
        };
        let far = 120.0;
        quad([[-far, -far, 0.0], [far, -far, 0.0], [far, far, 0.0], [-far, far, 0.0]]);
        quad([[-far, -far, -1.0], [far, -far, -1.0], [far, far, -1.0], [-far, far, -1.0]]);
        for [a, b] in [[[-7.0, -7.0], [7.0, -7.0]], [[7.0, -7.0], [7.0, 7.0]], [[7.0, 7.0], [-7.0, 7.0]], [[-7.0, 7.0], [-7.0, -7.0]]] {
            quad([[a[0], a[1], -0.3], [b[0], b[1], -0.3], [b[0], b[1], 0.0], [a[0], a[1], 0.0]]);
        }
        let mut scene = block_scene();
        scene.meshes.push(lot);
        scene.bounds = Bounds3::new([-120.0, -120.0, -1.0], [120.0, 120.0, 3.0]);
        let sun = crate::light::Light::new(sun_from_south(), 0.1).normalized().dir;
        let close = |a: Bounds3, b: Bounds3| (0..3).all(|i| (a.min[i] - b.min[i]).abs() < 1e-6 && (a.max[i] - b.max[i]).abs() < 1e-6);
        let house = Bounds3::new([-7.0, -7.0, -0.3], [7.0, 7.0, 3.0]);
        assert!(close(casters(&scene, sun), house), "{:?}", casters(&scene, sun));
        assert_eq!(Fitted::new(sun, &scene.bounds, &casters(&scene, sun)).expect("a fit").size, 2048);
        for (thick, to, counts) in [(0.1, 15.0, true), (0.1, 40.0, true), (0.1, 60.0, false), (0.25, 110.0, true), (0.05, 40.0, false)] {
            let mut with_path = scene.clone();
            with_path.meshes.push(cuboid("path-road-asphalt", [8.0, -7.0, 0.0], [to, -4.0, thick]));
            let want = if counts { Bounds3::new(house.min, [f64::from(to), 7.0, 3.0]) } else { house };
            assert!(close(casters(&with_path, sun), want), "{thick} m thick, to {to}: {:?}", casters(&with_path, sun));
        }
        // Wherever the house stands, the map lies around it and not around the origin as well.
        scene.meshes = vec![cuboid("wall", [500.0, 700.0, 10.0], [508.0, 706.0, 13.0]), cuboid("terrain", [480.0, 680.0, 9.0], [520.0, 720.0, 10.0])];
        assert!(close(casters(&scene, sun), Bounds3::new([500.0, 700.0, 10.0], [508.0, 706.0, 13.0])));
        // On a lot with nothing else the path is what the map is for.
        let path = cuboid("path-road-asphalt", [8.0, -7.0, 0.0], [12.0, -4.0, 0.6]);
        let bare = Scene3d { meshes: vec![path], bounds: scene.bounds, ..Default::default() };
        assert!(close(casters(&bare, sun), Bounds3::new([8.0, -7.0, 0.0], [12.0, -4.0, f64::from(0.6f32)])));
    }

    /// Each layer of a map is drawn from the meshes that reach into it: what is left out leaves no gap, whether a
    /// geometry is one mesh's own or shared by turned and mirrored copies.
    #[test]
    fn meshes_left_out_of_a_layer_are_not_missed() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let mut scene = crate::copies_tests::garden(60);
        scene.meshes.push(cuboid("wall", [-30.0, 3.0, 0.0], [30.0, 3.2, 4.0]));
        let reach = scene.meshes.iter().fold(Bounds3::empty(), |mut b, m| {
            b.extend(&m.bounds());
            b
        });
        for worth in [1, usize::MAX] {
            let copies = cadcraft_arch3d::copies::Copies::of(&scene, worth);
            assert_eq!(copies.sources.is_empty(), worth > 1);
            let mut meshes = crate::pipeline::upload(&device, &scene, &[], &copies).expect("room for the scene");
            let boxes: Vec<_> = scene.meshes.iter().filter(|m| m.triangle_count() > 0).map(Mesh::bounds).collect();
            assert_eq!(boxes.len(), meshes.draws.len());
            for (b, d) in boxes.iter().zip(&meshes.draws) {
                let holds = (0..3).all(|k| f64::from(d.reach[0][k]) < b.min[k] + 1e-4 && f64::from(d.reach[1][k]) > b.max[k] - 1e-4);
                assert!(holds, "{:?} is not around {b:?}", d.reach);
            }
            let sun = crate::light::Light::new([0.6, -0.5, 0.5], 0.1).normalized().dir;
            let layers = |meshes: &GpuMeshes| {
                let map = Fitted::new(sun, &reach, &reach).expect("a fit").build(&device, &queue, meshes, None).expect("a map");
                assert_eq!((map.size, map.tiles), (MOST_TEXELS, 2));
                (0..4).map(|k| read_layer(&device, &queue, &map, k)).collect::<Vec<_>>()
            };
            let some = layers(&meshes);
            let all_reach = |d: &Draw| (0..4).all(|k| in_map(&tile_of(&fit(sun, &reach).expect("a fit").0, 2, k), &d.reach));
            assert!(!meshes.draws.iter().all(all_reach), "some meshes are left out of some layers");
            meshes.draws.iter_mut().for_each(|d| d.reach = Draw::default().reach);
            assert!(some == layers(&meshes), "a layer changed");
            assert!(some.iter().all(|l| l.iter().any(|v| *v < 1.0)), "there is something in every layer");
        }
    }

    /// The layers of a map together show what one would.
    #[test]
    fn the_layers_of_a_large_map_are_its_tiles() {
        let m = fit(sun_from_south(), &block_scene().bounds).expect("a fit").0;
        assert_eq!(tile_of(&m, 1, 0), m);
        let at = |m: &[[f32; 4]; 4], p: [f32; 3]| [0, 1, 2].map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r]);
        for p in [[0.0, 0.0, 0.0], [5.0, -4.0, 1.0], [-3.0, 5.0, 2.0], [4.0, 3.0, 0.0], [-5.0, -5.0, 0.5]] {
            let whole = at(&m, p);
            let (u, v) = (whole[0] + 1.0, 1.0 - whole[1]);
            let layer = v as u32 * 2 + u as u32;
            let part = at(&tile_of(&m, 2, layer), p);
            // The same place in halves of the picture.
            assert!((part[0] - (u.fract() * 2.0 - 1.0)).abs() < 1e-4, "{p:?}: {part:?}, {whole:?}");
            assert!((part[1] - (1.0 - v.fract() * 2.0)).abs() < 1e-4, "{p:?}: {part:?}, {whole:?}");
            assert_eq!(part[2], whole[2]);
        }
    }

    #[test]
    fn shadow_map_is_built_for_a_sun_above_the_horizon() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let scene = block_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let sm = build(&device, &queue, &meshes, sun_from_south(), &scene.bounds).expect("shadow map");
        assert_eq!(sm.size, 1024);
        assert!(sm.light_view_proj.iter().flatten().all(|v| v.is_finite()));
    }

    #[test]
    fn no_shadow_map_when_the_sun_is_at_or_below_the_horizon() {
        let b = Bounds3::new([0.0; 3], [4.0; 3]);
        for dir in [[1.0, 0.0, 0.0], [1.0, 1.0, -1.0], [1.0, 0.0, 0.01], [f32::NAN, 0.0, 1.0], [0.0, f32::INFINITY, 1.0], [0.0; 3]] {
            assert!(fit(dir, &b).is_none(), "{dir:?}");
        }
        assert!(fit([0.0, 0.0, 1.0], &b).is_some());
        assert!(fit([0.0, 0.0, 1.0], &Bounds3::empty()).is_none());
        assert!(fit([0.0, 0.0, 1.0], &Bounds3::new([f64::NAN; 3], [1.0; 3])).is_none());
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let scene = block_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        assert!(build(&device, &queue, &meshes, [1.0, 0.0, 0.0], &scene.bounds).is_none());
        assert!(build(&device, &queue, &meshes, [0.3, 0.3, -0.5], &scene.bounds).is_none());
        assert!(build(&device, &queue, &meshes, sun_from_south(), &Bounds3::empty()).is_none());
    }

    #[test]
    fn clipped_geometry_casts_no_raster_shadow() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        // A floor with a roof slab 2 m above it; the sun is nearly overhead.
        let mut scene = Scene3d::default();
        scene.meshes.push(cuboid("floor", [-6.0, -6.0, -0.1], [6.0, 6.0, 0.0]));
        scene.meshes.push(cuboid("ceiling", [-3.0, -3.0, 2.0], [3.0, 3.0, 2.1]));
        scene.bounds = Bounds3::new([-6.0, -6.0, -0.1], [6.0, 6.0, 2.1]);
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let sun = [0.0, -0.1, 1.0];
        let probe = [0.0, 0.0, 0.0];
        let depth = |clip: Option<[[f32; 3]; 2]>| {
            let sm = build_clipped(&device, &queue, &meshes, sun, &scene.bounds, clip).expect("shadow map");
            depth_at(&sm, &read_depth(&device, &queue, &sm), probe)
        };
        let open = depth(None);
        // Above z = 1 is clipped: the roof casts nothing, the floor point sees the floor's own depth.
        let clipped = depth(Some([[-10.0, -10.0, -10.0], [10.0, 10.0, 1.0]]));
        assert!(open < clipped - 0.01, "the roof shadows the floor without a clip: {open} vs {clipped}");
        // A box that holds everything changes nothing (the fragment pipeline keeps what is inside).
        let all = depth(Some([[-10.0, -10.0, -10.0], [10.0, 10.0, 10.0]]));
        assert!((all - open).abs() < 1e-4, "{all} vs {open}");
        // The default map is the fragment-free 64-byte pass; the clipped one is 96 bytes.
        let m = [[0.0f32; 4]; 4];
        assert_eq!((pass_bytes(&m, None).len(), pass_bytes(&m, Some([[0.0; 3], [1.0; 3]])).len()), (64, 96));

        // The fixture atlas keys on the clip box too: a new box renders the maps again.
        let lights = [cadcraft_arch3d::light::SceneLight {
            id: ArchId(1),
            kind: cadcraft_arch3d::light::LightKind::Spot,
            position: cadcraft_geom::Vec3::new(0.0, 0.0, 1.5),
            direction: cadcraft_geom::Vec3::new(0.0, 0.0, -1.0),
            intensity: 900.0,
            color: [1.0; 3],
            cos_inner: 30f64.to_radians().cos(),
            cos_outer: 35f64.to_radians().cos(),
            ..Default::default()
        }];
        let key = crate::shadow_atlas::occluder_key(&scene);
        let mut atlas = crate::shadow_atlas::ShadowAtlas::new(&device, 64);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0], 20.0);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0], 20.0);
        assert_eq!(atlas.maps_built(), 1, "an unchanged clip reuses the map");
        atlas.set_clip(Some([[-10.0, -10.0, -10.0], [10.0, 10.0, 1.0]]));
        atlas.update(&device, &queue, &meshes, key, &lights, &[0], 20.0);
        assert_eq!(atlas.maps_built(), 2, "a new clip box renders it again");
        atlas.update(&device, &queue, &meshes, key, &lights, &[0], 20.0);
        assert_eq!(atlas.maps_built(), 2);
        atlas.set_clip(None);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0], 20.0);
        assert_eq!(atlas.maps_built(), 3);
    }

    #[test]
    fn shadow_depth_differs_between_the_north_and_south_ground() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let scene = block_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let sm = build(&device, &queue, &meshes, sun_from_south(), &scene.bounds).expect("shadow map");
        let depths = read_depth(&device, &queue, &sm);
        assert_eq!(depths.len(), (sm.size * sm.size) as usize);
        // The sun is in the south: the block shades the ground just north of it, not the south.
        let north = depth_at(&sm, &depths, [0.0, 2.5, 0.0]);
        let south = depth_at(&sm, &depths, [0.0, -2.5, 0.0]);
        assert!(north.is_finite() && south.is_finite());
        assert!(north < south - 0.01, "north {north} should hold nearer (blocker) depth than south {south}");
    }

    #[test]
    fn ground_mesh_is_one_quad_below_the_scene() {
        let b = Bounds3::new([0.0, 0.0, 0.5], [10.0, 4.0, 3.0]);
        let g = ground_mesh(&b);
        assert_eq!(g.material, "ground");
        assert_eq!(g.object, GROUND_OBJECT);
        assert_eq!((g.positions.len(), g.indices.len()), (4, 6));
        assert!(g.positions.iter().all(|p| p[2] == 0.5));
        let xs: Vec<f32> = g.positions.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = g.positions.iter().map(|p| p[1]).collect();
        // Largest side is 10 (x): grown by 20 on every edge.
        assert_eq!((xs.iter().cloned().fold(f32::MAX, f32::min), xs.iter().cloned().fold(f32::MIN, f32::max)), (-20.0, 30.0));
        assert_eq!((ys.iter().cloned().fold(f32::MAX, f32::min), ys.iter().cloned().fold(f32::MIN, f32::max)), (-20.0, 24.0));
        assert!(ground_mesh(&Bounds3::new([f64::NAN; 3], [1.0; 3])).positions.is_empty());
    }

    #[test]
    fn a_shadowed_render_with_a_ground_plane_darkens_the_shadow() {
        use crate::camera::{Camera, Orbit};
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let mut off = Offscreen::with_device(device, queue, (96, 96));
        let scene = block_scene();
        let light = crate::light::Light::new(sun_from_south(), 0.25);
        let camera = Camera::Orbit(Orbit::at_origin(0.0, 80.0, 30.0, 45.0));
        let map = off.build_shadow(&scene, 1, &light, true).expect("shadow map");
        let opts = crate::offscreen::RenderOptions { shadow: Some(&map), ground: true, ..Default::default() };
        off.render_with(&scene, 1, &camera, &light, &opts);
        let lit = off.read_rgba().expect("readback");
        off.render_with(&scene, 1, &camera, &light, &crate::offscreen::RenderOptions { ground: true, ..Default::default() });
        let plain = off.read_rgba().expect("readback");
        let sum = |p: &[u8]| p.iter().map(|&b| u64::from(b)).sum::<u64>();
        assert!(sum(&lit) < sum(&plain), "the shadow must darken the image");
    }

    #[test]
    fn receiver_bounds_include_the_ground_quad() {
        let b = Bounds3::new([0.0, 0.0, 0.5], [10.0, 4.0, 3.0]);
        let plain = receiver_bounds(&b, false);
        assert_eq!((plain.min, plain.max), (b.min, b.max));
        let r = receiver_bounds(&b, true);
        assert_eq!((r.min, r.max), ([-20.0, -20.0, 0.5], [30.0, 24.0, 3.0]));
        let nan = Bounds3::new([f64::NAN; 3], [1.0; 3]);
        assert!(receiver_bounds(&nan, true).min[0].is_nan());
    }

    /// Mean brightness of the pixels covering the world rectangle `x0..x1`, `y0..y1` at z = 0.
    fn mean_brightness(rgba: &[u8], camera: &crate::camera::Camera, size: (u32, u32), x: (f64, f64), y: (f64, f64)) -> f64 {
        let px = |wx: f64, wy: f64| crate::camera::project_point(camera, size, [wx, wy, 0.0]).expect("on screen");
        let (a, b) = (px(x.0, y.0), px(x.1, y.1));
        let (u0, u1) = (a[0].min(b[0]) as u32, a[0].max(b[0]) as u32);
        let (v0, v1) = (a[1].min(b[1]) as u32, a[1].max(b[1]) as u32);
        let (mut sum, mut n) = (0.0f64, 0.0f64);
        for v in v0..=v1 {
            for u in u0..=u1 {
                let i = (v * size.0 + u) as usize * 4;
                if let Some(p) = rgba.get(i..i + 3) {
                    sum += p.iter().map(|&c| f64::from(c)).sum::<f64>() / 3.0;
                    n += 1.0;
                }
            }
        }
        sum / n.max(1.0)
    }

    /// The check-03 house: 10 × 8 m, 2.4 m walls, as one block on the ground.
    fn house_scene() -> Scene3d {
        let mut s = Scene3d::default();
        s.meshes.push(cuboid("wall", [0.0, 0.0, 0.0], [10.0, 8.0, 2.4]));
        s.bounds = Bounds3::new([0.0, 0.0, 0.0], [10.0, 8.0, 2.4]);
        s
    }

    /// A post on wide ground, its two sunny faces seen from the front: no spot of them is in the post's own
    /// shadow, however large the texels of a map that takes in all the ground.
    #[test]
    fn a_post_on_wide_ground_casts_no_shadow_on_its_own_sunny_side() {
        use crate::camera::{Camera, Orbit};
        use cadcraft_geom::Vec3;
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let mut s = Scene3d::default();
        s.meshes.push(cuboid("wall", [-0.4, -0.4, 0.0], [0.4, 0.4, 2.0]));
        s.meshes.push(cuboid("wall", [-45.0, -45.0, -0.4], [45.0, 45.0, -0.2]));
        s.bounds = Bounds3::new([-45.0, -45.0, -0.4], [45.0, 45.0, 2.0]);
        let size = (128, 128);
        let mut off = Offscreen::with_device(device, queue, size);
        for elevation in [20.0f32, 40.0, 65.0] {
            for azimuth in [-60.0f32, -25.0, 10.0, 45.0] {
                let (e, a) = (elevation.to_radians(), azimuth.to_radians());
                let light = crate::light::Light::new([a.sin() * e.cos(), -a.cos() * e.cos(), e.sin()], 0.1);
                // Only the south face, from close by.
                let camera = Camera::Orbit(Orbit::new(Vec3::new(0.0, -0.4, 1.0), 180.0, 0.0, 0.9, 40.0));
                let mut draw = |shadow: bool| {
                    let map = shadow.then(|| off.build_shadow(&s, 1, &light, false).expect("shadow map"));
                    off.render_with(&s, 1, &camera, &light, &crate::offscreen::RenderOptions { shadow: map.as_ref(), ..Default::default() });
                    off.read_rgba().expect("readback")
                };
                let (with, without) = (draw(true), draw(false));
                // The face fills the picture's middle and the sun is on it.
                let middle = without[(size.0 as usize * 64 + 64) * 4];
                assert!(middle > 60, "sun {elevation} up, {azimuth} round: {middle}");
                let darker = with.chunks_exact(4).zip(without.chunks_exact(4)).filter(|(a, b)| a[0] < b[0].saturating_sub(4)).count();
                assert_eq!(darker, 0, "sun {elevation} up, {azimuth} round: spots of shadow");
            }
        }
    }

    /// Mean ground brightness (north, south) of the house, top-down, for a sun due south at
    /// `elevation` degrees.
    fn house_ground_brightness(device: wgpu::Device, queue: wgpu::Queue, elevation: f32) -> (f64, f64) {
        use crate::camera::{Camera, Orbit};
        use cadcraft_geom::Vec3;
        let size = (256, 256);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = house_scene();
        let e = elevation.to_radians();
        // A low ambient: a shadow only removes the direct term, and a 15 degree sun's is small.
        let light = crate::light::Light::new([0.0, -e.cos(), e.sin()], 0.1);
        let camera = Camera::Orbit(Orbit::new(Vec3::new(5.0, 4.0, 0.0), 0.0, 89.0, 60.0, 45.0));
        let map = off.build_shadow(&scene, 1, &light, true).expect("shadow map");
        off.render_with(&scene, 1, &camera, &light, &crate::offscreen::RenderOptions { shadow: Some(&map), ground: true, ..Default::default() });
        let rgba = off.read_rgba().expect("readback");
        let north = mean_brightness(&rgba, &camera, size, (2.0, 8.0), (9.0, 10.0));
        let south = mean_brightness(&rgba, &camera, size, (2.0, 8.0), (-2.0, -1.0));
        (north, south)
    }

    #[test]
    fn shadow_depth_is_one_where_nothing_is_drawn() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        // A small block far from the origin; most of the map should be empty (depth 1.0).
        let mut s = Scene3d::default();
        s.meshes.push(cuboid("wall", [100.0, 100.0, 0.0], [102.0, 102.0, 2.0]));
        s.bounds = Bounds3::new([100.0, 100.0, 0.0], [102.0, 102.0, 2.0]);
        let meshes = crate::pipeline::uploaded(&device, &s);
        let sm = build(&device, &queue, &meshes, sun_from_south(), &s.bounds).expect("shadow map");
        let depths = read_depth(&device, &queue, &sm);
        // Sample a point well outside the fitted region (1.2x margin on the 2 m block
        // gives ~2.4 m half-extent in light space; 3 m south is safely outside).
        let far = depth_at(&sm, &depths, [101.0, 97.0, 1.0]);
        assert!(far.is_finite(), "far point should be finite");
        // Outside the fitted region the depth is the clear value 1.0.
        assert!((far - 1.0).abs() < 0.01, "far point depth should be ~1.0, got {far}");
    }

    #[test]
    fn shadow_map_with_empty_meshes() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let s = Scene3d::default();
        let meshes = crate::pipeline::uploaded(&device, &s);
        // Empty meshes: the map should still be built (all clear depth).
        let sm = build(&device, &queue, &meshes, sun_from_south(), &s.bounds);
        // With empty bounds, fit returns None, so build returns None.
        assert!(sm.is_none(), "empty bounds should yield no shadow map");
        // With non-empty bounds but no meshes, the map should be built.
        let b = Bounds3::new([0.0; 3], [4.0; 3]);
        let sm2 = build(&device, &queue, &meshes, sun_from_south(), &b);
        assert!(sm2.is_some(), "non-empty bounds with no meshes should still build a map");
        let depths = read_depth(&device, &queue, &sm2.unwrap());
        // All depths should be the clear value 1.0.
        for d in depths.iter().take(100) {
            assert!((d - 1.0).abs() < 0.01, "empty map should be clear depth 1.0, got {d}");
        }
    }

    #[test]
    fn a_low_winter_sun_shadows_the_ground_north_of_the_house() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        // Lat 51.05, 21 December, solar noon: about 15.5 degrees above the south horizon.
        let (north, south) = house_ground_brightness(device, queue, 15.5);
        assert!(north < 0.75 * south, "north {north} should be well under south {south}");
    }

    #[test]
    fn a_high_sun_still_shadows_inside_the_house_bounds() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let mut off = Offscreen::with_device(device.clone(), queue.clone(), (96, 96));
        let scene = block_scene();
        let light = crate::light::Light::new(sun_from_south(), 0.25);
        let map = off.build_shadow(&scene, 1, &light, true).expect("shadow map");
        let depths = read_depth(&device, &queue, &map);
        let north = depth_at(&map, &depths, [0.0, 2.5, 0.0]);
        let south = depth_at(&map, &depths, [0.0, -2.5, 0.0]);
        assert!(north < south - 0.01, "north {north} should hold nearer (blocker) depth than south {south}");
    }

    #[test]
    fn shadow_maps_built_counts_builds() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let mut off = Offscreen::with_device(device, queue, (32, 32));
        let scene = block_scene();
        assert_eq!(off.shadow_maps_built(), 0);
        let light = crate::light::Light::new(sun_from_south(), 0.25);
        assert!(off.build_shadow(&scene, 1, &light, false).is_some());
        assert_eq!(off.shadow_maps_built(), 1);
        let low = crate::light::Light::new([1.0, 0.0, 0.0], 0.25);
        assert!(off.build_shadow(&scene, 1, &low, false).is_none());
        assert_eq!(off.shadow_maps_built(), 1);
        assert!(off.build_shadow(&scene, 1, &light, true).is_some());
        assert_eq!(off.shadow_maps_built(), 2);
    }

    #[test]
    fn ground_mesh_with_coincident_bounds() {
        let b = Bounds3::new([5.0, 3.0, 2.0], [5.0, 3.0, 2.0]);
        let g = ground_mesh(&b);
        assert_eq!(g.positions.len(), 4);
        assert_eq!(g.indices.len(), 6);
        // side = 0, max(1.0) = 1.0, grow = 2.0
        let xs: Vec<f32> = g.positions.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = g.positions.iter().map(|p| p[1]).collect();
        assert_eq!(xs.iter().cloned().fold(f32::MAX, f32::min), 3.0);
        assert_eq!(xs.iter().cloned().fold(f32::MIN, f32::max), 7.0);
        assert_eq!(ys.iter().cloned().fold(f32::MAX, f32::min), 1.0);
        assert_eq!(ys.iter().cloned().fold(f32::MIN, f32::max), 5.0);
        assert!(g.positions.iter().all(|p| p[2] == 2.0));
    }

    #[test]
    fn ground_mesh_with_negative_bounds() {
        let b = Bounds3::new([-10.0, -5.0, -2.0], [-2.0, 3.0, 1.0]);
        let g = ground_mesh(&b);
        assert_eq!(g.positions.len(), 4);
        // Largest side is 8 (x: -10 to -2), grow = 16
        let xs: Vec<f32> = g.positions.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = g.positions.iter().map(|p| p[1]).collect();
        assert_eq!(xs.iter().cloned().fold(f32::MAX, f32::min), -26.0);
        assert_eq!(xs.iter().cloned().fold(f32::MIN, f32::max), 14.0);
        assert_eq!(ys.iter().cloned().fold(f32::MAX, f32::min), -21.0);
        assert_eq!(ys.iter().cloned().fold(f32::MIN, f32::max), 19.0);
        assert!(g.positions.iter().all(|p| p[2] == -2.0));
    }

    #[test]
    fn fit_with_very_elongated_bounds() {
        let b = Bounds3::new([0.0, 0.0, 0.0], [1000.0, 1.0, 1.0]);
        let (m, range) = fit([0.0, -0.5, 0.8], &b).expect("fit should succeed");
        assert!(m.iter().flatten().all(|v| v.is_finite()));
        assert!(range > 0.0);
    }

    #[test]
    fn fit_with_sun_directly_overhead() {
        let b = Bounds3::new([0.0; 3], [4.0; 3]);
        let (m, range) = fit([0.0, 0.0, 1.0], &b).expect("fit should succeed for overhead sun");
        assert!(m.iter().flatten().all(|v| v.is_finite()));
        assert!(range > 0.0);
    }

    #[test]
    fn ground_mesh_with_zero_extent_in_one_axis() {
        // A flat plane: zero extent in z
        let b = Bounds3::new([0.0, 0.0, 0.0], [10.0, 5.0, 0.0]);
        let g = ground_mesh(&b);
        assert_eq!(g.positions.len(), 4);
        assert_eq!(g.indices.len(), 6);
        // Largest side is 10 (x), grow = 20
        let xs: Vec<f32> = g.positions.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = g.positions.iter().map(|p| p[1]).collect();
        assert_eq!(xs.iter().cloned().fold(f32::MAX, f32::min), -20.0);
        assert_eq!(xs.iter().cloned().fold(f32::MIN, f32::max), 30.0);
        assert_eq!(ys.iter().cloned().fold(f32::MAX, f32::min), -20.0);
        assert_eq!(ys.iter().cloned().fold(f32::MIN, f32::max), 25.0);
        assert!(g.positions.iter().all(|p| p[2] == 0.0));
    }

    #[test]
    fn receiver_bounds_grows_with_largest_side() {
        // A long thin scene: the ground quad should grow by twice the largest side (x).
        let b = Bounds3::new([0.0, 0.0, 0.0], [100.0, 2.0, 1.0]);
        let r = receiver_bounds(&b, true);
        // Largest side is 100 (x), grow = 200.
        assert_eq!(r.min[0], -200.0);
        assert_eq!(r.max[0], 300.0);
        // y side is 2, but grow is based on largest side, so y also grows by 200.
        assert_eq!(r.min[1], -200.0);
        assert_eq!(r.max[1], 202.0);
        // z unchanged.
        assert_eq!(r.min[2], 0.0);
        assert_eq!(r.max[2], 1.0);
    }

    #[test]
    fn receiver_bounds_with_tall_scene_grows_by_height() {
        // A tall thin scene: the ground quad should grow by twice the height.
        let b = Bounds3::new([0.0, 0.0, 0.0], [2.0, 2.0, 50.0]);
        let r = receiver_bounds(&b, true);
        // Largest side is 50 (z), grow = 100.
        assert_eq!(r.min[0], -100.0);
        assert_eq!(r.max[0], 102.0);
        assert_eq!(r.min[1], -100.0);
        assert_eq!(r.max[1], 102.0);
        // z unchanged.
        assert_eq!(r.min[2], 0.0);
        assert_eq!(r.max[2], 50.0);
    }

    #[test]
    fn depth_at_clamps_to_texture_bounds() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let scene = block_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let sm = build(&device, &queue, &meshes, sun_from_south(), &scene.bounds).expect("shadow map");
        let depths = read_depth(&device, &queue, &sm);
        // A point far outside the fitted region should clamp to the texture edge and return 1.0.
        let far = depth_at(&sm, &depths, [1000.0, 1000.0, 1000.0]);
        assert!(far.is_finite(), "clamped depth should be finite");
        assert!((far - 1.0).abs() < 0.01, "clamped depth should be ~1.0, got {far}");
        // A point far in the negative direction.
        let far_neg = depth_at(&sm, &depths, [-1000.0, -1000.0, -1000.0]);
        assert!(far_neg.is_finite(), "clamped depth should be finite");
        assert!((far_neg - 1.0).abs() < 0.01, "clamped depth should be ~1.0, got {far_neg}");
    }

    #[test]
    fn shadow_light_view_proj_projects_center_to_origin() {
        let b = Bounds3::new([-2.0, -2.0, 0.0], [2.0, 2.0, 4.0]);
        let (m, _range) = fit([0.0, -0.5, 0.8], &b).expect("fit should succeed");
        let c = [0.0f32, 0.0f32, 2.0f32];
        let mut clip = [0.0f32; 4];
        for (i, v) in clip.iter_mut().enumerate() {
            *v = m[0][i] * c[0] + m[1][i] * c[1] + m[2][i] * c[2] + m[3][i];
        }
        assert!((clip[0] / clip[3]).abs() < 0.1, "center x should be near 0, got {}", clip[0] / clip[3]);
        assert!((clip[1] / clip[3]).abs() < 0.1, "center y should be near 0, got {}", clip[1] / clip[3]);
        let z = clip[2] / clip[3];
        assert!(z >= 0.0 && z <= 1.0, "center z should be in [0,1], got {}", z);
    }

    #[test]
    fn fit_with_tiny_bounds() {
        let b = Bounds3::new([0.0, 0.0, 0.0], [0.001, 0.001, 0.001]);
        let (m, range) = fit([0.0, -0.5, 0.8], &b).expect("fit should succeed for tiny bounds");
        assert!(m.iter().flatten().all(|v| v.is_finite()));
        assert!(range > 0.0);
    }

    #[test]
    fn bounds_usable_edge_cases() {
        assert!(bounds_usable(&Bounds3::new([0.0; 3], [1.0; 3])));
        assert!(!bounds_usable(&Bounds3::new([f64::NAN; 3], [1.0; 3])));
        assert!(!bounds_usable(&Bounds3::new([0.0; 3], [f64::NAN; 3])));
        assert!(!bounds_usable(&Bounds3::new([1.0; 3], [0.0; 3])));
        // Zero extent in two axes but positive in one is usable.
        assert!(bounds_usable(&Bounds3::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0])));
        assert!(bounds_usable(&Bounds3::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0])));
    }

    /// `pass_bytes` with a clip box whose corners are at the f32 extremes writes them exactly
    /// (no clamp, no NaN).
    #[test]
    fn pass_bytes_with_extreme_clip() {
        let m = [[0.0f32; 4]; 4];
        let clip = [[-f32::MAX, -f32::MAX, -f32::MAX], [f32::MAX, f32::MAX, f32::MAX]];
        let bytes = pass_bytes(&m, Some(clip));
        assert_eq!(bytes.len(), 96);
        // The clip_min starts at byte 64; read it back.
        let clip_min: [f32; 3] = *bytemuck::from_bytes(&bytes[64..76]);
        let clip_max: [f32; 3] = *bytemuck::from_bytes(&bytes[80..92]);
        assert_eq!(clip_min, [-f32::MAX, -f32::MAX, -f32::MAX]);
        assert_eq!(clip_max, [f32::MAX, f32::MAX, f32::MAX]);
    }

    /// `pass_bytes` with a clip box of zero extent (a point) writes the same value in min and max.
    #[test]
    fn pass_bytes_with_zero_extent_clip() {
        let m = [[0.0f32; 4]; 4];
        let clip = [[1.0, 2.0, 3.0], [1.0, 2.0, 3.0]];
        let bytes = pass_bytes(&m, Some(clip));
        assert_eq!(bytes.len(), 96);
        let clip_min: [f32; 3] = *bytemuck::from_bytes(&bytes[64..76]);
        let clip_max: [f32; 3] = *bytemuck::from_bytes(&bytes[80..92]);
        assert_eq!(clip_min, [1.0, 2.0, 3.0]);
        assert_eq!(clip_max, [1.0, 2.0, 3.0]);
    }

    /// `receiver_bounds` with a scene whose bounds are a single point and ground on: the ground
    /// quad grows by twice the largest side (at least 1 m), so the receiver box is wider than the
    /// point.
    #[test]
    fn receiver_bounds_with_point_scene_and_ground() {
        let b = Bounds3::new([5.0, 3.0, 2.0], [5.0, 3.0, 2.0]);
        let r = receiver_bounds(&b, true);
        // Largest side is 0, max(1.0) = 1.0, grow = 2.0.
        assert_eq!(r.min[0], 3.0);
        assert_eq!(r.max[0], 7.0);
        assert_eq!(r.min[1], 1.0);
        assert_eq!(r.max[1], 5.0);
        assert_eq!(r.min[2], 2.0);
        assert_eq!(r.max[2], 2.0);
    }

    /// `fit` with a sun direction that is exactly horizontal (z = 0.01, the threshold) is rejected.
    #[test]
    fn fit_rejects_sun_at_threshold() {
        let b = Bounds3::new([0.0; 3], [4.0; 3]);
        assert!(fit([0.0, 0.0, 0.01], &b).is_none(), "z = 0.01 is at or below the horizon threshold");
        assert!(fit([0.0, 0.0, 0.011], &b).is_some(), "just above the threshold is accepted");
    }

    /// An enormous but finite light direction is either rejected or gives a finite matrix and a
    /// positive range: no NaN or infinity may reach a uniform.
    #[test]
    fn fit_stays_finite_for_huge_and_degenerate_light_directions() {
        let b = Bounds3::new([0.0; 3], [4.0; 3]);
        let dirs =
            [[1e30f32; 3], [f32::MAX, f32::MAX, f32::MAX], [1e-30, 1e-30, 1.0], [0.0, 0.0, 1e30], [f32::MIN_POSITIVE, 0.0, 1.0], [1.0, 0.0, 0.011]];
        for dir in dirs {
            match fit(dir, &b) {
                Some((m, range)) => {
                    assert!(m.iter().flatten().all(|v| v.is_finite()), "{dir:?} gave a non-finite matrix");
                    assert!(range.is_finite() && range > 0.0, "{dir:?} gave range {range}");
                }
                None => {}
            }
        }
    }

    /// Infinite bounds are not usable: no shadow map, no ground mesh, and no infinity folded into a
    /// receiver box that a later fit would take for a real one.
    #[test]
    fn infinite_bounds_are_rejected_and_grow_no_mesh() {
        let inf = f64::INFINITY;
        let b = Bounds3::new([inf, -inf, 0.0], [1.0, 1.0, 2.0]);
        assert!(!bounds_usable(&b));
        assert!(fit([0.0, -0.5, 0.8], &b).is_none());
        assert!(ground_mesh(&b).positions.is_empty(), "an infinite box grows no ground quad");
        let r = receiver_bounds(&b, true);
        assert!(!r.min.iter().chain(r.max.iter()).all(|v| v.is_finite()), "the receiver box stays non-finite");
        assert!(fit([0.0, -0.5, 0.8], &r).is_none(), "a non-finite receiver box casts nothing");
    }

    /// `pass_bytes` is a straight copy: NaN, -0.0 and the f32 extremes survive it bit for bit, in
    /// the light matrix and in the clip box, so the shader sees exactly what the CPU wrote.
    #[test]
    fn pass_bytes_copies_the_matrix_and_box_bit_for_bit() {
        let m = [[1.0f32, 2.0, 3.0, 4.0], [5.0, -0.0, f32::NAN, 7.0], [8.0, 9.0, 10.0, 11.0], [0.0, 0.0, 0.0, 1.0]];
        for (clip, len) in [(None, 64usize), (Some([[f32::NAN, -f32::MAX, 0.0], [1.0, f32::MAX, -0.0]]), 96)] {
            let bytes = pass_bytes(&m, clip);
            assert_eq!(bytes.len(), len);
            // The first 64 bytes are the light matrix, copied with no arithmetic: compare bits.
            let back: [[f32; 4]; 4] = *bytemuck::from_bytes(&bytes[0..64]);
            for (got, want) in back.iter().flatten().zip(m.iter().flatten()) {
                assert_eq!(got.to_bits(), want.to_bits(), "every matrix entry survives the copy");
            }
            if let Some(clip) = clip {
                let lo: [f32; 4] = *bytemuck::from_bytes(&bytes[64..80]);
                let hi: [f32; 4] = *bytemuck::from_bytes(&bytes[80..96]);
                assert_eq!(lo[0].to_bits(), clip[0][0].to_bits(), "clip min x");
                assert_eq!(lo[1].to_bits(), clip[0][1].to_bits(), "clip min y");
                assert_eq!(lo[2].to_bits(), clip[0][2].to_bits(), "clip min z");
                assert_eq!(lo[3].to_bits(), 0.0f32.to_bits(), "clip min w is padded");
                assert_eq!(hi[0].to_bits(), clip[1][0].to_bits(), "clip max x");
                assert_eq!(hi[1].to_bits(), clip[1][1].to_bits(), "clip max y");
                assert_eq!(hi[2].to_bits(), clip[1][2].to_bits(), "clip max z");
                assert_eq!(hi[3].to_bits(), 0.0f32.to_bits(), "clip max w is padded");
            }
        }
    }

    /// `ground_mesh` with bounds that have a very large extent (1e6 m) still produces a valid quad
    /// with finite positions.
    #[test]
    fn ground_mesh_with_huge_bounds() {
        let b = Bounds3::new([0.0, 0.0, 0.0], [1e6, 1e6, 1.0]);
        let g = ground_mesh(&b);
        assert_eq!(g.positions.len(), 4);
        assert!(g.positions.iter().all(|p| p.iter().all(|v| v.is_finite())));
        // grow = 2 * 1e6 = 2e6
        let xs: Vec<f32> = g.positions.iter().map(|p| p[0]).collect();
        assert_eq!(xs.iter().cloned().fold(f32::MAX, f32::min), -2e6);
        assert_eq!(xs.iter().cloned().fold(f32::MIN, f32::max), 3e6);
    }
}
