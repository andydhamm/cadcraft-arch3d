//! The lit pipelines (phase 10): the mesh shader plus the sun's shadow and every fixture light
//! (spot cones, cube and spot shadow maps from `shadow_atlas`), with tone mapping for Finalize.
//! Used when `RenderOptions::lit` is set; without it the phase-6 pipelines draw exactly as before.
//!
//! Group 2 is described in `crate::lights`. Filled here: [`bind_group_layout`],
//! [`frame_uniform`], [`LitFrame::new`], the placeholder sun map. Stub filled by
//! `p10-r3d-lit-pipeline`: [`LitPipelines::new`] (and `shaders/lit.wgsl`).

use crate::lights::{FRAME_UNIFORM_SIZE, LIGHTS_UNIFORM_SIZE};
use crate::pipeline::{COLOR_FORMAT, DEPTH_FORMAT, GpuPipeline, place_layout, vertex_layout};
use crate::shadow::ShadowMap;

/// How a lit frame shades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LitParams {
    /// The sun lights the scene (false = night: no sun, `lights::NIGHT_AMBIENT`).
    pub sun_on: bool,
    /// Sun radiance scale when on (1 = the phase-6 sun).
    pub sun_intensity: f32,
    /// Ambient level.
    pub ambient: f32,
    /// Display units per lux of fixture light (`lights::DEFAULT_EXPOSURE`).
    pub exposure: f32,
    /// Tone-map the result (Finalize Render); the interactive view writes linear colour.
    pub tonemap: bool,
    /// PCF radius in texels for fixture and sun shadows (0 = one tap; Finalize uses 2).
    pub pcf_radius: u32,
    /// Ambient illuminance in lux (0 = unset); written to `FrameU.ext.x`.
    pub ambient_lux: f32,
    /// Second-order spherical-harmonic ambient (nine rgb coefficients), when there is one.
    pub sh: Option<[[f32; 3]; 9]>,
    /// Where the texels of the sky's picture are, when the frame has one ([`SkyMirror::turn`]).
    pub sky: Option<[f32; 4]>,
    /// The probe grids are on (the look's `bounceLight`): the shaded styles read binding 7.
    pub bounce: bool,
    /// The sun map was built only for the probe grids (no `sun_shadow`): the shader shadows
    /// indoors only, and only the shaded styles.
    pub sun_indoors_only: bool,
}

impl Default for LitParams {
    fn default() -> Self {
        LitParams {
            sun_on: true,
            sun_intensity: 1.0,
            ambient: 0.25,
            exposure: crate::lights::DEFAULT_EXPOSURE,
            tonemap: false,
            pcf_radius: 0,
            ambient_lux: 0.0,
            sh: None,
            sky: None,
            bounce: false,
            sun_indoors_only: false,
        }
    }
}

/// Group 2 of the lit pipelines: the frame uniform, the sun map, the lights uniform, the
/// fixture shadow atlas, the comparison sampler that reads both maps, the rooms and the sky's picture (see
/// `crate::lights`).
pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let uniform = |binding: u32, size: u64| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: std::num::NonZero::new(size),
        },
        count: None,
    };
    let depth = |binding: u32, view_dimension: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension, multisampled: false },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("render3d lit group 2"),
        entries: &[
            uniform(0, FRAME_UNIFORM_SIZE),
            depth(1, wgpu::TextureViewDimension::D2Array),
            uniform(2, LIGHTS_UNIFORM_SIZE),
            depth(3, wgpu::TextureViewDimension::D2Array),
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
            uniform(5, crate::indoors::ROOMS_UNIFORM_SIZE),
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            // The probe grids (probes.rs): non-filterable, read only with textureLoad.
            wgpu::BindGroupLayoutEntry {
                binding: 7,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// Upload `tex` as an `Rgba32Float` 2D texture for binding 7, under a [`crate::faults::Watch`]:
/// a card fault while writing it comes back as a fault, not as a whole-frame refusal, so the
/// caller draws without the probe grids and the house stays.
pub fn try_upload_probe_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &crate::probes::ProbeTexture,
) -> Result<wgpu::TextureView, crate::faults::Fault> {
    crate::faults::attempt(device, || Ok(upload_probe_texture(device, queue, tex).create_view(&Default::default())))
}

/// Upload `tex` as an `Rgba32Float` 2D texture for binding 7.
pub fn upload_probe_texture(device: &wgpu::Device, queue: &wgpu::Queue, tex: &crate::probes::ProbeTexture) -> wgpu::Texture {
    let bytes: Vec<u8> = tex.data.iter().flat_map(|t| t.iter().flat_map(|v| v.to_le_bytes())).collect();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("render3d probe grids"),
        size: wgpu::Extent3d { width: tex.width, height: tex.height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        &bytes,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(tex.width * 16), rows_per_image: Some(tex.height) },
        wgpu::Extent3d { width: tex.width, height: tex.height, depth_or_array_layers: 1 },
    );
    texture
}

/// A 1x1 `Rgba32Float` view standing in for an absent probe texture (bounce off).
fn probe_stand_in(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("render3d lit probe placeholder"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// The `FrameU` bytes: the sun map's matrix and bias when there is one, the sun flags and the
/// shading parameters; `atlas_size` is the fixture atlas's layer edge.
pub fn frame_uniform(sun: Option<&ShadowMap>, params: &LitParams, atlas_size: u32) -> Vec<u8> {
    let mut words: Vec<f32> = Vec::with_capacity(24);
    let vp = sun.map(|m| m.light_view_proj).unwrap_or([[0.0; 4]; 4]);
    for col in vp {
        words.extend_from_slice(&col);
    }
    let finite = |v: f32, d: f32| if v.is_finite() { v } else { d };
    let bias = finite(sun.map(|m| m.bias).unwrap_or(0.0), 0.0);
    words.extend_from_slice(&[
        bias,
        if sun.is_some() { 1.0 } else { 0.0 },
        if params.sun_on { 1.0 } else { 0.0 },
        sun.map_or(1.0, |m| m.tiles as f32),
    ]);
    words.extend_from_slice(&[
        finite(params.exposure, crate::lights::DEFAULT_EXPOSURE).max(0.0),
        if params.tonemap { 1.0 } else { 0.0 },
        params.pcf_radius.min(8) as f32,
        atlas_size as f32,
    ]);
    // ext: x ambient lux, y = 1 when the SH is valid, z = 1 when the probe grids are on,
    // w = 1 when the sun map shadows indoors only; then nine SH vec4s.
    let sh_valid = params.sh.is_some_and(|sh| sh.iter().flatten().all(|c| c.is_finite()));
    words.extend_from_slice(&[
        finite(params.ambient_lux, 0.0).max(0.0),
        if sh_valid { 1.0 } else { 0.0 },
        if params.bounce { 1.0 } else { 0.0 },
        if params.sun_indoors_only { 1.0 } else { 0.0 },
    ]);
    let sh = if sh_valid { params.sh.unwrap_or([[0.0; 3]; 9]) } else { [[0.0; 3]; 9] };
    let sky = params.sky.filter(|s| sh_valid && s.iter().all(|v| v.is_finite())).unwrap_or_default();
    for (c, w) in sh.iter().zip(sky.into_iter().chain(std::iter::repeat(0.0))) {
        words.extend_from_slice(&[c[0], c[1], c[2], w]);
    }
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    debug_assert_eq!(bytes.len() as u64, FRAME_UNIFORM_SIZE);
    bytes
}

/// One frame's group 2 and the sun values the per-draw PBR block takes.
pub struct LitFrame {
    pub bind_group: wgpu::BindGroup,
    /// `PbrUniform` sun intensity for this frame (0 at night).
    pub sun_intensity: f32,
    /// `PbrUniform` ambient for this frame.
    pub ambient: f32,
    /// Lights drawn and lights shadowed in this frame.
    pub lights: usize,
    pub shadowed: usize,
    /// What the frame was lit with (set by `Offscreen::lit_frame`; the default from
    /// [`LitFrame::new`]); the per-frame `frame_look` reads it.
    pub lighting: crate::lit_frame::Lighting,
    /// The probe grids of its rooms, which the exposure meter reads as the shader does.
    pub grids: Option<std::sync::Arc<Vec<crate::probes::RoomGrid>>>,
}

impl LitFrame {
    /// Upload the uniforms and bind them with the fixture atlas view, the sun map (`None`: the atlas in its
    /// place, never read) and the sky's picture (`None`: a 1×1 placeholder).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        frame: &[u8],
        sun: Option<&wgpu::TextureView>,
        lights: &[u8],
        atlas: &wgpu::TextureView,
        params: &LitParams,
        rooms: &crate::indoors::Indoors,
        sky: Option<&SkyMirror>,
        probes: Option<&wgpu::TextureView>,
        counts: (usize, usize),
    ) -> Self {
        use crate::faults::Filled;
        let buf = |label: &str, bytes: &[u8], size: u64| {
            let mut data = bytes.to_vec();
            data.resize(size as usize, 0);
            device.filled(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: &data, usage: wgpu::BufferUsages::UNIFORM })
        };
        let frame_buf = buf("render3d lit frame", frame, FRAME_UNIFORM_SIZE);
        let lights_buf = buf("render3d lit lights", lights, LIGHTS_UNIFORM_SIZE);
        let rooms: Vec<u8> = rooms.words().iter().flat_map(|w| w.to_le_bytes()).collect();
        let rooms_buf = buf("render3d lit rooms", &rooms, crate::indoors::ROOMS_UNIFORM_SIZE);
        let no_sky = sky.is_none().then(|| stand_in(device));
        let sky_view = sky.map(|s| &s.texture.view).or(no_sky.as_ref()).unwrap_or(atlas);
        let no_probe = probes.is_none().then(|| probe_stand_in(device));
        let probes_view = probes.or_else(|| no_probe.as_ref()).unwrap_or(atlas);
        let sun_view = sun.unwrap_or(atlas);
        let sampler = crate::shadow::comparison_sampler(device);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d lit group 2"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: frame_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(sun_view) },
                wgpu::BindGroupEntry { binding: 2, resource: lights_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(atlas) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 5, resource: rooms_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(sky_view) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(probes_view) },
            ],
        });
        let finite = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let (sun_intensity, ambient) = if params.sun_on {
            (finite(params.sun_intensity, 1.0), finite(params.ambient, 0.25))
        } else {
            (0.0, crate::lights::NIGHT_AMBIENT.min(finite(params.ambient, 0.25)))
        };
        LitFrame { bind_group, sun_intensity, ambient, lights: counts.0, shadowed: counts.1, lighting: Default::default(), grids: None }
    }
}

/// The environment as metals mirror it: a small picture with mips.
pub struct SkyMirror {
    texture: crate::sky_map::SkyTexture,
    /// The environment's key.
    pub(crate) key: u64,
    turn: [f32; 4],
}

impl SkyMirror {
    /// The picture of a valid `env`; `None` for another, or when it cannot be made.
    pub(crate) fn of(device: &wgpu::Device, queue: &wgpu::Queue, env: &crate::environment::Environment) -> Option<Self> {
        let texture = crate::sky_map::SkyTexture::small(device, queue, env)?;
        let turn = [texture.scale * env.intensity, env.rotation_deg.to_radians(), env.horizon_deg.to_radians(), texture.mips as f32];
        Some(SkyMirror { texture, key: env.key, turn })
    }

    /// Nits a texel of 1 stands for, how far the picture is turned and raised (radians), and its mips.
    pub fn turn(&self) -> [f32; 4] {
        self.turn
    }
}

/// A 1×1 `D2` view standing in for an absent sun map or sky.
fn stand_in(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("render3d lit placeholder"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// The lit variants of the main-pass pipelines (opaque and glass) over `gpu`'s group 0/1 layouts
/// plus [`bind_group_layout`].
pub(crate) struct LitPipelines {
    pub opaque: wgpu::RenderPipeline,
    pub glass: wgpu::RenderPipeline,
    pub layout: wgpu::BindGroupLayout,
}

impl LitPipelines {
    /// Build the pipelines; `None` when the shader cannot be assembled.
    pub fn new(device: &wgpu::Device, gpu: &GpuPipeline) -> Option<Self> {
        let shader = crate::shader_registry::module(device, "lit-mesh")?;
        let layout = bind_group_layout(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("render3d lit pipeline layout"),
            bind_group_layouts: &[Some(&gpu.bgl), Some(&gpu.pbr_bgl), Some(&layout), Some(&gpu.tex_bgl)],
            immediate_size: 0,
        });
        let opaque = lit_render_pipeline(device, &pipeline_layout, &shader, "render3d lit opaque", None, true);
        let glass = lit_render_pipeline(device, &pipeline_layout, &shader, "render3d lit glass", Some(wgpu::BlendState::ALPHA_BLENDING), false);
        Some(LitPipelines { opaque, glass, layout })
    }
}

pub(crate) const MESH_FRAGMENT: &str = "@fragment fn fs(v: VOut) -> @location(0) vec4<f32> {";

/// How the shaders read the light of the probe grids.
pub(crate) const PROBE_GRID_WGSL: &str = include_str!("shaders/probe_grid.wgsl");

/// Compose the lit shader without changing the phase-6 mesh shader used by the unlit pipelines:
/// everything in `mesh.wgsl` before its fragment function (so `shade_parts` and the hook functions
/// are in scope), then the light maths and `lit.wgsl`, whose `fs` replaces the mesh one.
pub(crate) fn lit_shader_source() -> Option<String> {
    let mesh = include_str!("shaders/mesh.wgsl");
    let (before, _) = mesh.split_once(MESH_FRAGMENT)?;
    Some(format!("{before}\n{}\n{PROBE_GRID_WGSL}\n{}", crate::lights::LIGHT_MATH_WGSL, include_str!("shaders/lit.wgsl")))
}

/// Build one main-pass variant over the shared mesh vertex and bind-group layouts.
fn lit_render_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    label: &str,
    blend: Option<wgpu::BlendState>,
    depth_write: bool,
) -> wgpu::RenderPipeline {
    let targets = [Some(wgpu::ColorTargetState { format: COLOR_FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(vertex_layout()), Some(place_layout())],
        },
        fragment: Some(wgpu::FragmentState { module: shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &targets }),
        // Two-sided, matching the phase-6 and shadowed main passes.
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(depth_write),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: crate::pipeline::FILL_DEPTH_BIAS,
        }),
        multisample: wgpu::MultisampleState { count: 1, mask: !0, alpha_to_coverage_enabled: false },
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Orbit};
    use crate::light::Light;
    use crate::offscreen::{Offscreen, RenderOptions};
    use crate::types::{ArchId, Mesh, Scene3d};
    use cadcraft_arch3d::light::{LightKind, SceneLight};
    use cadcraft_geom::{Vec2, Vec3};

    const SIZE: (u32, u32) = (64, 64);

    fn skip_without_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let device = crate::gputest::shared_device();
        if device.is_none() {
            eprintln!("SKIP: no GPU adapter available");
        }
        device
    }

    fn floor_scene() -> Scene3d {
        let mut mesh = Mesh::new("floor", ArchId(1));
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        mesh.push_prism(&ring, -0.05, 0.0);
        let bounds = mesh.bounds();
        Scene3d { meshes: vec![mesh], bounds, ..Default::default() }
    }

    fn top_camera() -> Camera {
        Camera::Orbit(Orbit::at_origin(0.0, 89.0, 12.0, 45.0))
    }

    /// An unshadowed 60-degree spot and a 1×1 atlas view for the frame's required binding.
    fn test_frame(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, params: &LitParams) -> (LitFrame, wgpu::Texture) {
        let cosine = 30.0_f64.to_radians().cos();
        let lights = [SceneLight {
            kind: LightKind::Spot,
            position: Vec3::new(2.0, 2.0, 2.4),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 950.4,
            color: [1.0; 3],
            cos_inner: cosine,
            cos_outer: cosine,
            ..Default::default()
        }];
        let packed = crate::lights::pack_lights(&lights, &[0], &[]);
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render3d lit test atlas"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor {
            label: Some("render3d lit test atlas view"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let frame_bytes = frame_uniform(None, params, 1);
        let frame = LitFrame::new(device, layout, &frame_bytes, None, &packed, &atlas_view, params, &Default::default(), None, None, (1, 0));
        (frame, atlas)
    }

    fn render_spot(device: wgpu::Device, queue: wgpu::Queue, tonemap: bool, exposure: f32) -> Option<(Vec<u8>, Camera)> {
        let scene = floor_scene();
        let camera = top_camera();
        let mut off = Offscreen::with_device(device.clone(), queue, SIZE);
        off.lit_pipelines = LitPipelines::new(&device, &off.gpu);
        let params = LitParams { sun_on: false, exposure, tonemap, ..Default::default() };
        let (mut frame, _atlas) = {
            let pipelines = off.lit_pipelines.as_ref()?;
            test_frame(&device, &pipelines.layout, &params)
        };
        // A hand-built night: the legacy per-lux scale `exposure`, and the curve `tonemap` asks for.
        let mut look = cadcraft_doc::arch::Look::default();
        look.tone_map = if tonemap { cadcraft_doc::arch::ToneMap::Aces } else { cadcraft_doc::arch::ToneMap::None };
        frame.lighting = crate::lit_frame::Lighting { sun: None, exposure, look, ..Default::default() };
        let opts = RenderOptions { lit: Some(&frame), ..Default::default() };
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &opts);
        Some((off.read_rgba().ok()?, camera))
    }

    fn render_unlit(device: wgpu::Device, queue: wgpu::Queue) -> Option<Vec<u8>> {
        let scene = floor_scene();
        let camera = top_camera();
        let mut off = Offscreen::with_device(device, queue, SIZE);
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions::default());
        off.read_rgba().ok()
    }

    fn pixel(rgba: &[u8], camera: &Camera, world: [f64; 3]) -> Option<[u8; 3]> {
        let p = crate::camera::project_point(camera, SIZE, world)?;
        if !p[0].is_finite() || !p[1].is_finite() {
            return None;
        }
        let (x, y) = (p[0].floor() as u32, p[1].floor() as u32);
        if x >= SIZE.0 || y >= SIZE.1 {
            return None;
        }
        let at = ((y * SIZE.0 + x) * 4) as usize;
        Some([*rgba.get(at)?, *rgba.get(at + 1)?, *rgba.get(at + 2)?])
    }

    fn brightness(pixel: [u8; 3]) -> u32 {
        (u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2])) / 3
    }

    #[test]
    fn frame_uniform_256_and_zero_by_default() {
        assert_eq!(FRAME_UNIFORM_SIZE, 256);
        let bytes = frame_uniform(None, &LitParams::default(), 512);
        assert_eq!(bytes.len(), 256);
        assert!(bytes[96..].iter().all(|&b| b == 0), "ext and sh are zero by default");
        let sh = [[1.0, 2.0, 3.0]; 9];
        let on = frame_uniform(None, &LitParams { ambient_lux: 40.0, sh: Some(sh), ..Default::default() }, 512);
        let word = |at: usize| f32::from_le_bytes([on[at], on[at + 1], on[at + 2], on[at + 3]]);
        assert_eq!((word(96), word(100)), (40.0, 1.0));
        assert_eq!((word(112), word(116), word(120), word(124)), (1.0, 2.0, 3.0, 0.0));
        assert_eq!(word(240), 1.0, "the ninth coefficient ends the block");
        let bad = frame_uniform(None, &LitParams { sh: Some([[f32::NAN; 3]; 9]), ..Default::default() }, 512);
        assert!(bad[96..].iter().all(|&b| b == 0), "a non-finite SH is not sent");
    }

    #[test]
    fn lit_pipelines_build_on_the_test_device() {
        let Some((device, queue)) = skip_without_device() else { return };
        let gpu = GpuPipeline::new(&device, &queue, 1).unwrap();
        assert!(LitPipelines::new(&device, &gpu).is_some(), "the composed lit shader must build both pipelines");
    }

    /// The lit pipeline asks for no more sampled textures per fragment stage than the downlevel
    /// WebGL2 limit of 16: four in group 2 (sun map, fixture atlas, sky, probe texture) and three
    /// material arrays in group 3. The layout agrees with the shader (the pipeline builds on the
    /// test device, and naga validates the source), so the shader's texture declarations are what
    /// the fragment stage samples.
    #[test]
    fn lit_pipeline_sampled_textures_stay_within_the_webgl2_limit() {
        let web = wgpu::Limits::downlevel_webgl2_defaults();
        assert_eq!(web.max_sampled_textures_per_shader_stage, 16);
        let source = lit_shader_source().expect("the lit shader assembles");
        let mut groups: std::collections::BTreeMap<u32, Vec<String>> = std::collections::BTreeMap::new();
        let mut group: Option<u32> = None;
        for line in source.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("@group(") {
                group = rest.split(')').next().and_then(|n| n.parse().ok());
            }
            if line.contains("var ") && line.contains("texture_") && line.trim_end().ends_with(';') {
                if let Some(g) = group {
                    let name = line.split_once("var ").and_then(|(_, r)| r.split_once(':')).map(|(n, _)| n.trim().to_string()).unwrap_or_default();
                    groups.entry(g).or_default().push(name);
                }
            }
        }
        let group2 = groups.get(&2).cloned().unwrap_or_default();
        let group3 = groups.get(&3).cloned().unwrap_or_default();
        assert_eq!(group2.len(), 4, "sun map, fixture atlas, sky and probe texture: {group2:?}");
        assert_eq!(group3.len(), 3, "colour, normal and surface arrays: {group3:?}");
        assert!(group2.contains(&"probe_tex".to_string()), "binding 7 is the probe texture: {group2:?}");
        assert!((group2.len() + group3.len()) as u32 <= web.max_sampled_textures_per_shader_stage, "the WebGL2 limit");
        assert!(source.contains("@group(2) @binding(7) var probe_tex: texture_2d<f32>"), "binding 7 is the probe texture");
        assert!(!source.contains("textureSample(probe_tex"), "the probe texture is read by load only");
        let Some((device, queue)) = skip_without_device() else { return };
        // Building the pipelines validates the layouts against the shader, so a
        // filterable probe layout would fail here: binding 7 is Float { filterable: false }.
        assert!(LitPipelines::new(&device, &GpuPipeline::new(&device, &queue, 1).unwrap()).is_some(), "the layouts and shader agree");
        assert!((group2.len() + group3.len()) as u32 <= device.limits().max_sampled_textures_per_shader_stage, "the device's own limit");
    }

    #[test]
    fn a_spot_lights_its_cone_and_not_beyond() {
        let Some((device, queue)) = skip_without_device() else { return };
        let Some((rgba, camera)) = render_spot(device, queue, false, crate::lights::DEFAULT_EXPOSURE) else {
            assert!(false, "the lit test render failed");
            return;
        };
        match (pixel(&rgba, &camera, [2.0, 2.0, 0.0]), pixel(&rgba, &camera, [0.2, 0.2, 0.0])) {
            (Some(centre), Some(outside)) => assert!(
                brightness(centre) >= brightness(outside) + 40,
                "centre {centre:?} must be at least 40 levels brighter than outside {outside:?}"
            ),
            _ => assert!(false, "both test points must project into the render"),
        }
    }

    #[test]
    fn tone_mapping_keeps_highlights_below_white() {
        let Some((device, queue)) = skip_without_device() else { return };
        // Raise exposure for this check so the linear reference actually clips at the centre.
        let exposure = 0.2;
        let linear = render_spot(device.clone(), queue.clone(), false, exposure);
        let mapped = render_spot(device, queue, true, exposure);
        let (Some((linear, camera)), Some((mapped, _))) = (linear, mapped) else {
            assert!(false, "the tone-mapping test renders failed");
            return;
        };
        match (pixel(&linear, &camera, [2.0, 2.0, 0.0]), pixel(&mapped, &camera, [2.0, 2.0, 0.0])) {
            (Some(linear), Some(mapped)) => {
                assert!(linear.iter().any(|&c| c == 255), "the linear reference must saturate: {linear:?}");
                assert!(mapped.iter().all(|&c| c < 255), "ACES must keep the highlight below white: {mapped:?}");
            }
            _ => assert!(false, "the light centre must project into both renders"),
        }
    }

    #[test]
    fn frame_uniform_handles_nan_and_infinity() {
        let params = LitParams { exposure: f32::NAN, ambient: f32::INFINITY, sun_intensity: f32::NAN, ambient_lux: f32::NAN, ..Default::default() };
        let bytes = frame_uniform(None, &params, 64);
        let word = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        assert_eq!(word(80), crate::lights::DEFAULT_EXPOSURE, "NaN exposure must fall back to the default");
        assert_eq!(word(96), 0.0, "NaN ambient lux must fall back to zero");
    }

    #[test]
    fn frame_uniform_with_sh_and_ambient_lux() {
        let sh = [[1.0, 2.0, 3.0]; 9];
        let params = LitParams { ambient_lux: 40.0, sh: Some(sh), ..Default::default() };
        let bytes = frame_uniform(None, &params, 512);
        let word = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        assert_eq!(word(96), 40.0, "ambient_lux is written");
        assert_eq!(word(100), 1.0, "sh valid flag is set");
        assert_eq!(word(112), 1.0, "first SH coefficient r");
        assert_eq!(word(116), 2.0, "first SH coefficient g");
        assert_eq!(word(120), 3.0, "first SH coefficient b");
    }

    #[test]
    fn lit_frame_night_ambient_is_finite() {
        let Some((device, queue)) = skip_without_device() else { return };
        let params = LitParams { sun_on: false, ambient: f32::NAN, ..Default::default() };
        let gpu = GpuPipeline::new(&device, &queue, 1).unwrap();
        let pipelines = LitPipelines::new(&device, &gpu).unwrap();
        let (frame, _atlas) = test_frame(&device, &pipelines.layout, &params);
        assert!(frame.ambient.is_finite(), "night ambient must be finite even with NaN input: {}", frame.ambient);
    }

    #[test]
    fn point_light_illuminates_uniformly() {
        let Some((device, queue)) = skip_without_device() else { return };
        let scene = floor_scene();
        let camera = top_camera();
        let mut off = Offscreen::with_device(device.clone(), queue, SIZE);
        off.lit_pipelines = LitPipelines::new(&device, &off.gpu);
        let params = LitParams { sun_on: false, ..Default::default() };
        let (mut frame, _atlas) = {
            let Some(pipelines) = off.lit_pipelines.as_ref() else { return };
            let lights = [SceneLight {
                kind: LightKind::Point,
                position: Vec3::new(2.0, 2.0, 2.4),
                direction: Vec3::ZERO,
                intensity: 950.4,
                color: [1.0; 3],
                cos_inner: 0.0,
                cos_outer: -2.0,
                ..Default::default()
            }];
            let packed = crate::lights::pack_lights(&lights, &[], &[]);
            let atlas = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("render3d lit test atlas"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor {
                label: Some("render3d lit test atlas view"),
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
            let frame_bytes = frame_uniform(None, &params, 1);
            let frame =
                LitFrame::new(&device, &pipelines.layout, &frame_bytes, None, &packed, &atlas_view, &params, &Default::default(), None, None, (1, 0));
            (frame, atlas)
        };
        frame.lighting =
            crate::lit_frame::Lighting { sun: None, exposure: params.exposure, look: cadcraft_doc::arch::Look::default(), ..Default::default() };
        let opts = RenderOptions { lit: Some(&frame), ..Default::default() };
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &opts);
        let rgba = off.read_rgba().unwrap();
        let p1 = pixel(&rgba, &camera, [2.0, 1.0, 0.0]);
        let p2 = pixel(&rgba, &camera, [1.0, 2.0, 0.0]);
        match (p1, p2) {
            (Some(a), Some(b)) => {
                let ba = brightness(a) as i32;
                let bb = brightness(b) as i32;
                assert!((ba - bb).abs() < 20, "point light must illuminate symmetrically: {ba} vs {bb}");
            }
            _ => assert!(false, "both test points must project"),
        }
    }

    #[test]
    fn without_lit_the_render_is_unchanged() {
        let mesh = include_str!("shaders/mesh.wgsl");
        assert!(mesh.contains(MESH_FRAGMENT));
        assert!(!mesh.contains("@group(2)"), "the phase-6 shader must remain self-contained");
        let prefix = mesh.split_once(MESH_FRAGMENT).map(|(before, _)| before);
        if let (Some(prefix), Some(source)) = (prefix, lit_shader_source()) {
            assert!(source.starts_with(prefix));
            assert!(source.contains("fn shade_parts(v: VOut) -> Shade {"));
            assert!(!source.contains(MESH_FRAGMENT), "the mesh fragment is replaced by the lit one");
            assert!(source.ends_with(include_str!("shaders/lit.wgsl")));
        } else {
            assert!(false, "the lit shader must preserve the original mesh shader");
        }

        let Some((device, queue)) = skip_without_device() else { return };
        let first = render_unlit(device.clone(), queue.clone());
        let second = render_unlit(device, queue);
        match (first, second) {
            (Some(first), Some(second)) => assert_eq!(first, second, "the lit: None path must retain the phase-6 pixels"),
            _ => assert!(false, "the unlit reference renders failed"),
        }
    }

    /// The composed lit shader parses and validates in naga, and the probe grids are read only
    /// with `textureLoad` (GLSL ES 3.00 has no sampled read of a non-filterable texture, and
    /// no sampler is bound for binding 7). A broken grid function fails here before any GPU.
    #[test]
    fn lit_shader_validates_in_naga() {
        let source = lit_shader_source().expect("the lit shader assembles");
        assert!(source.contains("@group(2) @binding(7) var probe_tex: texture_2d<f32>"));
        assert!(!source.contains("textureSample(probe_tex"), "the probe texture is read by load only");
        assert!(!source.contains("textureSampleLevel(probe_tex"), "the probe texture is read by load only");
        let module = naga::front::wgsl::parse_str(&source).expect("the lit shader parses");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .expect("the lit shader validates");
    }

    /// The comparison the shaders now make (reference `depth_from_linear(z - bias)` against the
    /// stored depth, LessEqual) gives what the old load did (`z <= linear_depth(stored) + bias`).
    #[test]
    fn shadow_compare_matches_the_texel_load() {
        use crate::lights::{depth_from_linear, linear_depth};
        let (near, far, bias) = (0.05f32, 20.0f32, 0.02f32);
        let stored = [0.0f32, 0.3, 0.9, 0.99, 0.999, 1.0];
        // Up to the far plane: beyond it a reference clamped to 1 (GL clamps it too) is lit by a
        // cleared texel, where the load compared against `far` itself.
        let distances = [0.01f32, 0.04, 0.5, 1.0, 3.0, 7.5, 12.0, 19.0, 20.0];
        for &d in &stored {
            let occluder = linear_depth(d, near, far);
            for &z in &distances {
                // Skip the knife edge, where rounding may decide either way.
                if (z - (occluder + bias)).abs() < 1e-3 * z.max(1.0) {
                    continue;
                }
                let old = z <= occluder + bias;
                let new = depth_from_linear(z - bias, near, far) <= d;
                assert_eq!(old, new, "stored {d}, distance {z}");
            }
        }
        // Sun: lit when ndc.z <= stored + bias, i.e. ndc.z - bias <= stored.
        for &(ndc, s) in &[(0.2f32, 0.5f32), (0.5, 0.2), (0.7, 0.69), (0.9, 1.0)] {
            assert_eq!(ndc <= s + 0.01, ndc - 0.01 <= s, "ndc {ndc}, stored {s}");
        }
    }

    #[test]
    fn depth_from_linear_inverts_linear_depth() {
        use crate::lights::{depth_from_linear, linear_depth};
        for &(near, far) in &[(0.05f32, 20.0f32), (0.1, 100.0)] {
            for &d in &[0.0f32, 0.25, 0.5, 0.9, 0.99] {
                let back = depth_from_linear(linear_depth(d, near, far), near, far);
                assert!((back - d).abs() < 1e-3, "near {near} far {far}: {d} came back as {back}");
            }
            assert_eq!(depth_from_linear(near * 0.5, near, far), 0.0);
            assert_eq!(depth_from_linear(far * 10.0, near, far), 1.0);
        }
    }

    /// Every variable of `source` declared as a depth texture, by name.
    fn depth_texture_names(source: &str) -> Vec<String> {
        let mut names = Vec::new();
        for line in source.lines() {
            let Some(rest) = line.split_once("var ").map(|(_, r)| r) else { continue };
            let Some((name, ty)) = rest.split_once(':') else { continue };
            let ty = ty.split(';').next().unwrap_or_default().trim();
            if ty.starts_with("texture_depth_2d") {
                let name = name.trim().to_string();
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names.sort();
        names
    }

    /// The composed lit and shadowed sources declare their depth maps and read each one by
    /// comparison: GLSL ES 3.00 cannot load a depth texture, so a load here breaks WebGL2.
    #[test]
    fn composed_shaders_read_depth_by_comparison() {
        let mut problems = Vec::new();
        for (label, source) in [("lit-mesh", lit_shader_source()), ("mesh-shadow", crate::shadow::mesh_shadow_source())] {
            let Some(source) = source else {
                problems.push(format!("{label}: no source"));
                continue;
            };
            let names = depth_texture_names(&source);
            if names.is_empty() {
                problems.push(format!("{label}: declares no depth texture"));
                continue;
            }
            if !source.contains("textureSampleCompareLevel") || !source.contains("sampler_comparison") {
                problems.push(format!("{label}: no comparison sampling"));
            }
            for name in names {
                if source.contains(&format!("textureLoad({name}")) {
                    problems.push(format!("{label}: {name} is a depth texture and is loaded"));
                }
                if !source.contains(&format!("textureSampleCompareLevel({name}")) {
                    problems.push(format!("{label}: {name} is never sampled by comparison"));
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    /// The SH block is sent whole or not at all: one non-finite coefficient must keep all nine
    /// coefficients out of the uniform, and the ambient lux word must still be what the caller gave.
    #[test]
    fn frame_uniform_sh_one_bad_coefficient_sends_none() {
        let word = |bytes: &[u8], at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        for (which, bad) in [(4usize, f32::NAN), (0, f32::INFINITY), (8, f32::NEG_INFINITY)] {
            let mut sh = [[2.0f32, 3.0, 4.0]; 9];
            sh[which] = [bad; 3];
            let bytes = frame_uniform(None, &LitParams { ambient_lux: 40.0, sh: Some(sh), ..Default::default() }, 64);
            assert_eq!(bytes.len(), 256);
            assert_eq!(word(&bytes, 96), 40.0, "ambient lux is written with coefficient {which} bad");
            assert_eq!(word(&bytes, 100), 0.0, "the SH valid flag is off when coefficient {which} is {bad}");
            for at in (112..256).step_by(4) {
                assert_eq!(word(&bytes, at), 0.0, "coefficient {which} bad: word at {at} must be zero");
            }
        }
    }

    /// `params.w` is the atlas's layer edge, sent exactly as given and never negative or infinite:
    /// the shader takes `max(size, 1)`, so a zero atlas cannot divide by zero.
    #[test]
    fn frame_uniform_atlas_size_is_sent_as_given_and_finite() {
        let word = |bytes: &[u8], at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        for size in [0u32, 1, 2, 6, 7, 1024, 16384, u32::MAX] {
            let bytes = frame_uniform(None, &LitParams::default(), size);
            assert_eq!(bytes.len(), 256);
            assert_eq!(word(&bytes, 92), size as f32, "atlas size {size}");
            assert!(word(&bytes, 92).is_finite() && word(&bytes, 92) >= 0.0, "atlas size {size}");
            assert_eq!(word(&bytes, 88), 0.0, "the default PCF radius is zero");
        }
    }

    /// A lit frame built from hostile parameters keeps finite values on both the day and the night
    /// side (the NaN and infinity fall back, they do not travel to the GPU).
    #[test]
    fn lit_frame_hostile_params_stay_finite() {
        let Some((device, queue)) = skip_without_device() else { return };
        let gpu = GpuPipeline::new(&device, &queue, 1).unwrap();
        let Some(pipelines) = LitPipelines::new(&device, &gpu) else {
            assert!(false, "the composed lit shader must build");
            return;
        };
        for sun_on in [true, false] {
            let params = LitParams {
                sun_on,
                ambient: f32::NAN,
                sun_intensity: f32::INFINITY,
                exposure: f32::NAN,
                ambient_lux: f32::NAN,
                ..Default::default()
            };
            let (frame, _atlas) = test_frame(&device, &pipelines.layout, &params);
            assert!(frame.sun_intensity.is_finite(), "sun_on {sun_on}: sun intensity {}", frame.sun_intensity);
            assert!(frame.ambient.is_finite(), "sun_on {sun_on}: ambient {}", frame.ambient);
            assert!(frame.ambient >= 0.0, "sun_on {sun_on}: ambient {}", frame.ambient);
        }
    }

    /// frame_uniform handles extreme finite values without overflow.
    #[test]
    fn frame_uniform_extreme_values() {
        let params = LitParams { exposure: 1e30, ambient: 1e30, sun_intensity: 1e30, ambient_lux: 1e30, pcf_radius: 8, ..Default::default() };
        let bytes = frame_uniform(None, &params, 16384);
        assert_eq!(bytes.len(), 256);
        let word = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        assert_eq!(word(80), 1e30, "extreme exposure");
        assert_eq!(word(88), 8.0, "pcf radius");
        assert_eq!(word(92), 16384.0, "atlas size");
        assert_eq!(word(96), 1e30, "extreme ambient lux");

        // Very small values
        let small = LitParams { exposure: 1e-30, ambient: 1e-30, sun_intensity: 1e-30, ambient_lux: 1e-30, ..Default::default() };
        let bytes = frame_uniform(None, &small, 1);
        let word = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        assert_eq!(word(80), 1e-30, "tiny exposure");
        assert_eq!(word(96), 1e-30, "tiny ambient lux");
    }
}
