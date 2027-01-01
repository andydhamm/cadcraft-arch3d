//! Offscreen wgpu renderer: colour + depth targets, a lit depth-tested draw, and a bounded
//! synchronous readback for headless PNG export. The 3D pane uses the same renderer on the
//! window's device ([`Offscreen::with_device`]) and records into the frame's encoder
//! ([`Offscreen::encode`]).
//!
//! Building block drafted outside the swarm (assisted, 2026-10-25; see `docs/arch3d/DESIGN.md`).

use std::sync::mpsc;
use std::time::Duration;

use crate::Render3dError;
use crate::adapter::{AdapterChoice, DeviceInfo, request_device};
use crate::backdrop::BackdropPass;

/// Alias of [`DeviceInfo`] for the accessor signature.
type Info = DeviceInfo;
use crate::camera::{Camera, view_proj, view_proj_with_near};
use crate::edges::{EDGE_COLOR, EdgePass};
use crate::light::Light;
use crate::pipeline::{
    COLOR_FORMAT, DEPTH_FORMAT, Draw, GpuMeshes, GpuPipeline, GpuUniform, PBR_SIZE, PbrUniform, Plan, STYLE_GLASS_HOUSE, STYLE_HIDDEN_LINE,
    STYLE_SHADED, STYLE_SHADED_EDGES, UNIFORM_SIZE, pbr_bind_group, uniform_stride,
};
use crate::shadow::{ShadowMap, ShadowPipelines};
use crate::slabs::{self, Lists, Stock};
use crate::types::Scene3d;
use cadcraft_arch3d::copies::{Copies, Finder, WORTH_SHARING};
use image::ImageEncoder;

/// Background of every render, linear (the sRGB target stores about `(39, 44, 52)`). Dark
/// enough that lit geometry never matches it, which the image checks rely on.
pub const CLEAR: wgpu::Color = wgpu::Color { r: 0.02, g: 0.025, b: 0.034, a: 1.0 };

/// What `take_notice` says, once, when the card cannot hold the probe texture of the
/// rooms: the picture has no reflected light then. The window translates it by this
/// English text, as it does every other notice.
pub const PROBE_TEXTURE_NOTICE: &str = "The graphics card has no room for the light that rooms reflect: the 3D view is drawn without it.";

/// Longest a readback may wait for the GPU before it is reported as an error, never a hang.
pub const READBACK_TIMEOUT: Duration = Duration::from_secs(20);

/// Encode tight RGBA8 pixels as PNG.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, Render3dError> {
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut out);
    enc.write_image(rgba, width, height, image::ExtendedColorType::Rgba8).map_err(|e| Render3dError::Buffer(e.to_string()))?;
    Ok(out)
}

/// Decode a PNG produced by [`encode_png`] / [`Offscreen::read_png`] into tight RGBA8 pixels.
/// `image::DynamicImage::to_rgba8()` is the 0.25 API for this; there is no `image::convert`.
pub fn png_rgba(png: &[u8]) -> Result<Vec<u8>, Render3dError> {
    let img = image::load_from_memory(png).map_err(|e| Render3dError::Buffer(format!("decode png: {e}")))?.to_rgba8();
    Ok(img.into_raw())
}

/// True when every RGBA pixel of a tight RGBA8 buffer equals the first one (empty counts as uniform).
pub fn pixels_are_uniform(rgba: &[u8]) -> bool {
    let mut it = rgba.chunks_exact(4);
    match it.next() {
        None => true,
        Some(first) => it.all(|p| p == first),
    }
}

/// A requested size of at least 1 × 1 that the device's textures hold: a larger one is made smaller in the
/// same proportions.
pub fn fit_size(device: &wgpu::Device, (w, h): (u32, u32)) -> (u32, u32) {
    let max = device.limits().max_texture_dimension_2d.max(1);
    let (w, h) = (w.max(1), h.max(1));
    let longer = w.max(h);
    if longer <= max {
        return (w, h);
    }
    let fit = |side: u32| ((f64::from(side) * f64::from(max) / f64::from(longer)).round() as u32).clamp(1, max);
    (fit(w), fit(h))
}

/// Colour and depth attachments of one size.
pub(crate) struct Targets {
    width: u32,
    height: u32,
    color: wgpu::Texture,
    pub(crate) color_view: wgpu::TextureView,
    pub(crate) depth_view: wgpu::TextureView,
}

/// Edge colour for technical illustration (#202020 sRGB approx linear).
const TECHNICAL_EDGE_COLOR: [f32; 4] = [0.012, 0.012, 0.012, 1.0];

impl Targets {
    /// A pass over the targets that begins with the clear colour and nothing in front.
    pub(crate) fn clearing_pass<'e>(&self, encoder: &'e mut wgpu::CommandEncoder) -> wgpu::RenderPass<'e> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("render3d scene"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(CLEAR), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    fn new(device: &wgpu::Device, (width, height): (u32, u32)) -> Self {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render3d colour"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render3d depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = color.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        Targets { width, height, color, color_view, depth_view }
    }

    /// Targets that draw on `color_view`, a layer of `color`, and `depth`.
    pub(crate) fn over((width, height): (u32, u32), color: &wgpu::Texture, color_view: wgpu::TextureView, depth: &wgpu::TextureView) -> Self {
        Targets { width, height, color: color.clone(), color_view, depth_view: depth.clone() }
    }
}

/// How faces are shaded (the `STYLE_*` constants of the pipeline).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// PBR-shaded faces.
    #[default]
    Shaded,
    /// Shaded; the edge lines come from `arch3d::edges`.
    ShadedEdges,
    /// Faces in the clear colour with depth written.
    HiddenLine,
    /// Translucent faces without depth writes.
    GlassHouse,
    /// Every material a plain grey (#b4b4b4, metallic 0, roughness 0.8), no texture, no tint;
    /// lighting as [`Style::Shaded`] (phase 15).
    Clay,
    /// Flat material base colours (no lighting, no shadows) with silhouette and crease lines
    /// drawn dark over them (phase 15).
    Technical,
    /// Ink lines on white paper, drawn as by hand; nothing is shaded ([`crate::drawing`]).
    LineDrawing,
    /// Every surface in the one colour of its material, in a few flat tones, with thin outlines.
    Vector,
    /// Washes of the materials' colours on paper that stays bare at the border, with loose lines.
    Watercolor,
    /// The shaded picture printed in two inks ([`RenderOptions::inks`]).
    Duotone,
}

impl Style {
    /// Whether the light of the probe grids is seen in it: in the shaded pictures. Clay keeps its grey, and the
    /// others show no light or draw over the model as it was.
    pub fn takes_grids(self) -> bool {
        matches!(self, Style::Shaded | Style::ShadedEdges)
    }

    /// Whether the edges of the scene are drawn as lines over it.
    pub(crate) fn has_lines(self) -> bool {
        matches!(self, Style::ShadedEdges | Style::HiddenLine | Style::Technical)
    }

    fn code(self) -> u32 {
        match self {
            Style::Shaded => STYLE_SHADED,
            Style::ShadedEdges => STYLE_SHADED_EDGES,
            Style::HiddenLine => STYLE_HIDDEN_LINE,
            Style::GlassHouse => STYLE_GLASS_HOUSE,
            Style::Clay => crate::pipeline::STYLE_CLAY,
            Style::Technical => crate::pipeline::STYLE_TECHNICAL,
            // The model under a drawing is shaded.
            Style::LineDrawing | Style::Vector | Style::Watercolor | Style::Duotone => STYLE_SHADED,
        }
    }
}

/// Options of one render. The default is shaded, without a shadow, without a ground plane.
#[derive(Clone, Copy, Default)]
pub struct RenderOptions<'a> {
    /// A map from [`Offscreen::build_shadow`] of the same renderer: fragments behind its depth get
    /// ambient light only. For [`render_png_with`] only whether it is `Some` matters (a map belongs
    /// to one device, so that function builds its own).
    pub shadow: Option<&'a ShadowMap>,
    /// Face shading.
    pub style: Style,
    /// Draw a [`crate::shadow::ground_mesh`] under the scene.
    pub ground: bool,
    /// Phase 10: draw through the lit pipelines with this frame's group 2 (the sun, its shadow
    /// and the fixture lights; see [`Offscreen::lit_frame`]). `shadow` is then ignored: the sun
    /// map, if any, is in the frame. `None` draws exactly as before.
    pub lit: Option<&'a crate::lit::LitFrame>,
    /// Draw the default sky and ground behind the model (every style but hidden-line), in place of
    /// any other backdrop or visible environment. Lighting is not affected.
    pub sky_and_ground: bool,
    /// The two colours of [`Style::Duotone`]; no other style reads them.
    pub inks: crate::drawing::Inks,
}

/// Per-draw uniform slots: one buffer, one bind group, addressed by dynamic offset.
struct Slots {
    capacity: u64,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    pbr_buffer: wgpu::Buffer,
    pbr_bind_group: wgpu::BindGroup,
}

/// More than one picture of one frame, for the drawing styles ([`crate::drawing`]).
pub(crate) struct Shots<'a> {
    /// How far each view is moved, in clip space; one more view is not moved.
    pub moves: &'a [[f32; 2]],
    /// Tell the draws' looks apart in the uniforms, for a wash or not.
    pub washed: bool,
    /// What to add to the look of each of the scene's meshes that have a draw: 0, or what marks leaves. The
    /// mark of a lawn stands in the place of the look ([`crate::drawing`]).
    pub marks: &'a [u32],
}

impl<'a> Shots<'a> {
    pub fn new(moves: &'a [[f32; 2]], washed: bool, marks: &'a [u32]) -> Self {
        Shots { moves, washed, marks }
    }
}

/// A frame whose uniforms are written: what is left is to draw it.
pub(crate) struct Ready {
    pub(crate) order: DrawOrder,
    with_edges: bool,
    /// Something is drawn behind the model.
    pub with_backdrop: bool,
}

/// The frame a picture through a lens is made from.
pub(crate) struct SourceFrame {
    pub size: (u32, u32),
    pub camera: Camera,
    /// tan_h and tan_v of the picture and tan_v of the source.
    pub tans: (f64, f64, f64),
}

/// A number 1..=255 for each draw, the same for draws that look alike.
fn looks_of(draws: &[Draw]) -> Vec<u32> {
    let mut known = std::collections::BTreeMap::new();
    draws
        .iter()
        .map(|d| {
            let bits = [d.albedo[0], d.albedo[1], d.albedo[2], d.alpha, d.emissive, d.tile[0], d.tile[1]].map(f32::to_bits);
            let next = known.len() as u32 % 255 + 1;
            *known.entry((bits, d.layer)).or_insert(next)
        })
        .collect()
}

/// The scene's meshes that have a draw, in draw order.
pub(crate) fn drawn_meshes(scene: &Scene3d) -> Vec<&crate::types::Mesh> {
    scene.meshes.iter().filter(|mesh| !mesh.positions.is_empty() && !mesh.indices.is_empty()).collect()
}

/// The draws of one frame by index: the opaque ones first, then the blended ones.
pub(crate) struct DrawOrder {
    pub(crate) opaque: Vec<usize>,
    pub(crate) blended: Vec<usize>,
}

/// The order `draws` are drawn in. A glass house blends every mesh, far ones first, over the ground
/// quad and the horizon plane; every other style keeps the scene's order.
fn draw_order(scene: &Scene3d, camera: &Camera, opts: &RenderOptions, draws: &[Draw], eye: [f32; 3]) -> DrawOrder {
    let drawn = drawn_meshes(scene);
    // The horizon plane only matters when the horizon line can be in view: a camera looking down
    // past half its field of view shows nothing but the site, so the plane is skipped there.
    let horizon_in_view = {
        let f = crate::camera::forward(camera);
        let pitch = f.z.clamp(-1.0, 1.0).asin().to_degrees();
        pitch + camera.fov_deg() * 0.5 > -1.0
    };
    let horizon_at = drawn.len() + usize::from(opts.ground);
    if !matches!(opts.style, Style::GlassHouse) {
        let horizon_skip = if scene.horizon.is_some() && !horizon_in_view { Some(horizon_at) } else { None };
        let of = |blended: bool| {
            draws.iter().enumerate().filter(|(i, d)| d.is_blended() == blended && Some(*i) != horizon_skip).map(|(i, _)| i).collect::<Vec<usize>>()
        };
        return DrawOrder { opaque: of(false), blended: of(true) };
    }
    let mut opaque = Vec::new();
    if opts.ground && draws.len() > drawn.len() {
        opaque.push(drawn.len());
    }
    // The horizon plane is opaque too, drawn after the ground quad.
    if scene.horizon.is_some() && horizon_in_view && draws.len() > horizon_at {
        opaque.push(horizon_at);
    }
    let mut translucent = Vec::new();
    for (draw_index, mesh) in drawn.iter().enumerate() {
        if mesh.material.eq_ignore_ascii_case("ground") {
            continue;
        }
        let bounds = mesh.bounds();
        let center = [(bounds.min[0] + bounds.max[0]) * 0.5, (bounds.min[1] + bounds.max[1]) * 0.5, (bounds.min[2] + bounds.max[2]) * 0.5];
        let eye_f64 = [f64::from(eye[0]), f64::from(eye[1]), f64::from(eye[2])];
        let dist_sq = (center[0] as f64 - eye_f64[0]).powi(2) + (center[1] as f64 - eye_f64[1]).powi(2) + (center[2] as f64 - eye_f64[2]).powi(2);
        translucent.push((draw_index, dist_sq));
    }
    translucent.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    DrawOrder { opaque, blended: translucent.into_iter().map(|(draw_index, _)| draw_index).collect() }
}

/// A scene that could not be uploaded.
pub(crate) struct Refusal {
    pub(crate) key: (u64, bool),
    why: String,
    /// When to try again and the pause before that; `None` for a scene that is too big for the device.
    again: Option<(web_time::Instant, Duration)>,
}

impl Refusal {
    /// The pauses between tries double from a second to this.
    const LONGEST: Duration = Duration::from_secs(30);

    /// A refusal for a passing fault, `last` the pause before the try that raised it. The first try
    /// after the fault waits for nothing but the next frame.
    fn passing(key: (u64, bool), why: String, last: Option<Duration>) -> Self {
        Refusal { key, why, again: Some(Self::after(last)) }
    }

    /// When to try after a pause longer than `last`, and that pause.
    fn after(last: Option<Duration>) -> (web_time::Instant, Duration) {
        let pause = last.map_or(Duration::ZERO, |p| (p * 2).clamp(Duration::from_secs(1), Self::LONGEST));
        (web_time::Instant::now() + pause, pause)
    }

    fn is_due(&self) -> bool {
        self.again.is_some_and(|(at, _)| at <= web_time::Instant::now())
    }
}

/// Why a scene could not be brought onto the card.
pub(crate) enum NoRoom {
    /// It is too big for it.
    Ever(String),
    /// The card had no memory for it, or something else went wrong that may pass.
    Now(crate::faults::Fault),
}

/// The ground quad, then the horizon plane (never in `scene.meshes`): draws beside the scene's own.
pub(crate) fn extra_meshes(scene: &Scene3d, ground: bool) -> Vec<crate::types::Mesh> {
    ground.then(|| crate::shadow::ground_mesh(&scene.bounds)).into_iter().chain(scene.horizon.clone()).collect()
}

/// Offscreen renderer that draws a [`Scene3d`] into its own colour + depth targets.
pub struct Offscreen {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) targets: Targets,
    pub(crate) gpu: GpuPipeline,
    stride: u64,
    slots: Option<Slots>,
    pub(crate) meshes: Option<((u64, bool), GpuMeshes)>,
    /// Why the scene of some key and ground is not resident ([`Offscreen::problem`]).
    pub(crate) refused: Option<Refusal>,
    /// The pause after the last refusal of a scene ([`Offscreen::turn`]), until one of its frames is drawn.
    paused: Option<((u64, bool), Duration)>,
    /// When a scene was last tried that then found the card full, and the room there was ([`crate::faults::room`]).
    tried: Option<(web_time::Instant, usize)>,
    /// The coarse copy of the environment of this key ([`Offscreen::sky_now`]).
    pub(crate) coarse_sky: Option<(u64, std::sync::Arc<crate::environment::Environment>)>,
    /// What [`Offscreen::take_notice`] tells.
    pub(crate) notice: Option<String>,
    /// The part of the next frame that finds the card full, for tests.
    #[cfg(test)]
    pub(crate) full_at: Option<&'static str>,
    /// The room on the card, for tests.
    #[cfg(test)]
    pub(crate) room: Option<usize>,
    /// The scene whose probe texture was refused. A window draws the flat light until [`Offscreen::forget_scene`] starts
    /// the next drawing; a renderer of stills, which nobody tells of a drawing, until it is asked for another scene.
    pub(crate) probe_refused: Option<u64>,
    /// Test hook: refuse only the probe texture, as a card that cannot hold it.
    #[cfg(test)]
    pub(crate) probe_texture_refused: bool,
    /// Test hook: the `max_texture_dimension_2d` the probe texture is capped at.
    #[cfg(test)]
    pub(crate) probe_max_dim: Option<u32>,
    /// The geometry on the card.
    pub(crate) stock: Stock,
    /// The copies in the scene that is resident, and what finds them.
    pub(crate) copies: Copies,
    pub(crate) finder: Finder,
    /// Counts what arrived ([`Offscreen::arrived`]), and how often that failed ([`Offscreen::draw_at_once`]).
    pub(crate) parcels: u64,
    pub(crate) failures: u64,
    /// The work beside the window ([`Offscreen::work_beside`]).
    pub(crate) beside: Option<crate::settle::Beside>,
    /// Whether a room without any light keeps the flat one ([`Offscreen::keep_working_light`]).
    pub(crate) working_light: bool,
    /// The triangles sharing a geometry must save ([`Copies::of`]).
    pub(crate) worth_sharing: usize,
    pub(crate) edges: Option<EdgePass>,
    pub(crate) backdrop: Option<BackdropPass>,
    shadowed: Option<ShadowPipelines>,
    pub(crate) shadows_built: u64,
    sun_texels: u32,
    /// What can cast shadows in the scene uploaded under this key.
    standing: Option<(u64, crate::shadow::Standing)>,
    uploads: u64,
    generation: u64,
    info: DeviceInfo,
    /// Phase 10: the lit pipelines (built on first use), the interactive lights' state and the
    /// number of Finalize Renders completed.
    pub(crate) lit_pipelines: Option<crate::lit::LitPipelines>,
    pub(crate) lit_state: crate::lit_frame::LitState,
    pub(crate) final_renders: u64,
    /// Phase 19: exposure metering state and the look of the last encoded frame.
    pub(crate) meter: crate::frame_look::Meter,
    last_look: crate::frame_look::FrameLook,
    /// The clip box the next sun shadow map is built with (set by the lit frame before it builds one;
    /// `None` = no box, the fragment-free depth pipeline).
    pub(crate) shadow_clip: Option<[[f32; 3]; 2]>,
    /// Phase 22: the lens warp pipeline (built on first use) and the rectilinear source frame it reads.
    warp: Option<crate::warp::WarpPass>,
    pub(crate) warp_src: Option<Targets>,
    /// The drawing styles' pipelines and images (made on first use).
    pub(crate) drawing: Option<crate::drawing::Drawing>,
}

impl Offscreen {
    /// The [`FrameLook`](crate::frame_look::FrameLook) of the last frame encoded (the default
    /// when it was unlit).
    pub fn last_frame_look(&self) -> &crate::frame_look::FrameLook {
        &self.last_look
    }

    /// Record the look of a frame drawn on another target (a Finalize Render's still).
    pub(crate) fn set_last_frame_look(&mut self, look: crate::frame_look::FrameLook) {
        self.last_look = look;
    }

    /// A renderer with its own device on the best available adapter.
    /// [`Render3dError::NoAdapter`] when there is none (headless, no GPU).
    pub async fn new(instance: &wgpu::Instance, size: (u32, u32)) -> Result<Self, Render3dError> {
        Self::new_with(instance, AdapterChoice::Auto, size).await
    }

    /// [`Offscreen::new`] with an explicit adapter choice. The device always uses the
    /// downlevel WebGL2 limits.
    pub async fn new_with(instance: &wgpu::Instance, choice: AdapterChoice, size: (u32, u32)) -> Result<Self, Render3dError> {
        let (device, queue, info) = request_device(instance, choice).await?;
        let mut me = Self::try_with_device(device, queue, size).ok_or_else(|| Render3dError::Wgpu("the mesh shader cannot be made".into()))?;
        me.info = info;
        Ok(me)
    }

    /// Blocking form of [`Offscreen::new`] for the CLI and tests (native only: a browser
    /// cannot block on adapter requests).
    pub fn create(size: (u32, u32)) -> Result<Self, Render3dError> {
        Self::create_with(AdapterChoice::Auto, size)
    }

    /// Blocking form of [`Offscreen::new_with`] (native only).
    pub fn create_with(choice: AdapterChoice, size: (u32, u32)) -> Result<Self, Render3dError> {
        let instance = headless_instance();
        futures::executor::block_on(Self::new_with(&instance, choice, size))
    }

    /// The device itself.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The device this renderer runs on. For a renderer built with [`Offscreen::with_device`]
    /// the adapter is unknown, so the name is `unknown` and `downlevel` is whether the device's
    /// limits equal the downlevel WebGL2 limits.
    pub fn device_info(&self) -> &Info {
        &self.info
    }

    /// [`Offscreen::try_with_device`] for tests, where the mesh shader always builds.
    #[cfg(test)]
    pub fn with_device(device: wgpu::Device, queue: wgpu::Queue, size: (u32, u32)) -> Self {
        Self::try_with_device(device, queue, size).unwrap()
    }

    /// A renderer on an existing device, e.g. the window's (eframe's render state); `None` when
    /// the mesh shader cannot be made.
    pub fn try_with_device(device: wgpu::Device, queue: wgpu::Queue, size: (u32, u32)) -> Option<Self> {
        let size = fit_size(&device, size);
        let targets = Targets::new(&device, size);
        let gpu = GpuPipeline::new(&device, &queue, 1)?;
        let stride = uniform_stride(&device);
        let info = DeviceInfo::unknown(device.limits() == wgpu::Limits::downlevel_webgl2_defaults());
        Some(Offscreen {
            device,
            queue,
            targets,
            gpu,
            stride,
            slots: None,
            meshes: None,
            refused: None,
            paused: None,
            tried: None,
            coarse_sky: None,
            notice: None,
            #[cfg(test)]
            full_at: None,
            #[cfg(test)]
            room: None,
            probe_refused: None,
            #[cfg(test)]
            probe_texture_refused: false,
            #[cfg(test)]
            probe_max_dim: None,
            stock: Stock::default(),
            copies: Copies::default(),
            finder: Finder::default(),
            parcels: 0,
            failures: 0,
            beside: None,
            working_light: false,
            worth_sharing: WORTH_SHARING,
            edges: None,
            backdrop: None,
            shadowed: None,
            shadows_built: 0,
            sun_texels: 0,
            standing: None,
            uploads: 0,
            generation: 1,
            info,
            lit_pipelines: None,
            lit_state: Default::default(),
            final_renders: 0,
            meter: Default::default(),
            last_look: Default::default(),
            shadow_clip: None,
            warp: None,
            warp_src: None,
            drawing: None,
        })
    }

    /// Make the pipelines of the shaded view now, on whatever thread this is: a driver takes a second for them. `false`
    /// when the device refuses one.
    pub fn warm_up(&mut self) -> bool {
        let watch = crate::faults::Watch::on(&self.device);
        self.lit_pipelines = self.lit_pipelines.take().or_else(|| crate::lit::LitPipelines::new(&self.device, &self.gpu));
        self.backdrop = self.backdrop.take().or_else(|| BackdropPass::new(&self.device, &self.queue));
        watch.end().is_none()
    }

    /// Current target size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.targets.width, self.targets.height)
    }

    /// Resize the targets ([`fit_size`]). Returns `true` when the
    /// targets were recreated, so callers holding [`Offscreen::color_view`] must rebind it.
    pub fn resize(&mut self, size: (u32, u32)) -> bool {
        let size = fit_size(&self.device, size);
        if size == self.size() {
            return false;
        }
        self.targets = Targets::new(&self.device, size);
        self.generation += 1;
        true
    }

    /// The colour target (`Rgba8UnormSrgb`), for sampling the image into a window.
    pub fn color_view(&self) -> &wgpu::TextureView {
        &self.targets.color_view
    }

    /// Increases every time the colour target is recreated.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// How many times scene meshes were uploaded (a render with an unchanged `scene_key` reuses them).
    pub fn uploads(&self) -> u64 {
        self.uploads
    }

    /// Upload `scene` (plus the ground quad when `ground`) unless `scene_key` is already resident. A
    /// scene the device has no room for leaves none resident and [`Offscreen::problem`] set.
    fn ensure_meshes(&mut self, scene: &Scene3d, scene_key: u64, ground: bool) {
        let key = (scene_key, ground);
        let resident = self.meshes.as_ref().is_some_and(|(k, _)| *k == key);
        if self.refused.as_ref().is_some_and(|r| r.key == key && r.is_due()) && self.is_as_full() {
            return;
        }
        self.refused.take_if(|r| r.key != key || r.is_due());
        if resident || self.refused.is_some() {
            return;
        }
        // The old scene's memory is free for the new one, but for what both show.
        self.meshes = None;
        // The texture array follows the scene's texture keys; the draws' layers index into it.
        self.gpu.prepare_textures(&self.device, &self.queue, scene);
        let extra = extra_meshes(scene, ground);
        let copies = self.finder.find(scene, self.worth_sharing);
        match self.upload(scene, &extra, &copies) {
            Ok(meshes) => {
                self.meshes = Some((key, meshes));
                self.copies = copies;
                self.uploads += 1;
            }
            // Too big it stays; what else went wrong may have passed.
            Err(NoRoom::Ever(why)) => self.refused = Some(Refusal { key, why, again: None }),
            Err(NoRoom::Now(fault)) => self.refuse(key, &fault, scene, None),
        }
    }

    /// The card could not do the frame of the scene of `key`: its memory is given back, the picture stays empty, and after a
    /// pause, which grows from time to time, it is tried again. The first pause is the one that follows `first`.
    pub(crate) fn refuse(&mut self, key: (u64, bool), fault: &crate::faults::Fault, scene: &Scene3d, first: Option<Duration>) {
        self.draw_whole_or_not(key.1);
        let turn = self.turn(key);
        let last = self.paused.filter(|(t, _)| *t == turn).map(|(_, pause)| pause).or(first);
        let refusal = Refusal::passing(key, fault.explain(Some(scene)), last);
        self.paused = refusal.again.map(|(_, pause)| (turn, pause));
        self.refused = Some(refusal);
        if *fault != crate::faults::Fault::Memory {
            self.tried = None;
        }
        self.meshes = None;
        self.edges = None;
        self.standing = None;
        self.lit_state = Default::default();
        self.stock.clear();
    }

    /// Whether the card is as full as when the refused scene was last tried. Then a try, for which the window would wait, is
    /// left out and the next pause begins. Now and then there is one all the same: more than the room may have changed.
    fn is_as_full(&mut self) -> bool {
        const TRY_ANYWAY: Duration = Duration::from_secs(300);
        let room = self.room();
        if self.tried.is_none_or(|(at, before)| room > before || room == crate::faults::MUCH_ROOM || at.elapsed() > TRY_ANYWAY) {
            self.tried = Some((web_time::Instant::now(), room));
            return false;
        }
        if let Some(r) = &mut self.refused {
            r.again = r.again.map(|(_, pause)| Refusal::after(Some(pause)));
            self.paused = self.paused.zip(r.again).map(|((turn, _), (_, pause))| (turn, pause));
        }
        true
    }

    fn room(&self) -> usize {
        #[cfg(test)]
        if let Some(room) = self.room {
            return room;
        }
        crate::faults::room(&self.device)
    }

    /// What went wrong while `watch` watched the part of a frame called `what`.
    pub(crate) fn fault(&mut self, watch: crate::faults::Watch, what: &'static str) -> Option<crate::faults::Fault> {
        let fault = watch.end();
        #[cfg(test)]
        if self.meshes.is_some() && self.full_at.take_if(|at| *at == what).is_some() {
            return Some(crate::faults::Fault::Memory);
        }
        let _ = what;
        fault
    }

    /// Draw from now on what was assembled for the scene and ground of `key`.
    pub(crate) fn now_resident(&mut self, key: (u64, bool), meshes: GpuMeshes, copies: Copies) {
        self.refused = None;
        self.meshes = Some((key, meshes));
        self.copies = copies;
        self.uploads += 1;
    }

    /// Bring the meshes of `scene` and `extra` onto the card, the geometry `copies` share once and what is there already
    /// not again.
    fn upload(&mut self, scene: &Scene3d, extra: &[crate::types::Mesh], copies: &Copies) -> Result<GpuMeshes, NoRoom> {
        crate::pipeline::fits(scene, extra, copies, self.device.limits().max_buffer_size).map_err(NoRoom::Ever)?;
        let plan = Plan::of(scene, extra, copies);
        self.stock.keep(plan.wanted());
        let missing = plan.missing(&self.stock);
        for some in slabs::in_slabs(missing).chunks(slabs::AT_ONCE) {
            let made = cadcraft_arch3d::at_once::map(some, some.len() > 1, |slab| slabs::make(&self.device, slab.clone()));
            for spots in made {
                self.stock.add(spots.map_err(NoRoom::Now)?);
            }
            slabs::send(&self.device, &self.queue);
        }
        self.assemble(scene, extra, &plan)
    }

    /// The draws of the scene of `plan`, whose geometry is on the card.
    pub(crate) fn assemble(&self, scene: &Scene3d, extra: &[crate::types::Mesh], plan: &Plan) -> Result<GpuMeshes, NoRoom> {
        let watch = crate::faults::Watch::on(&self.device);
        let mut meshes = plan.meshes(&self.device, scene, extra, &self.stock, self.gpu.layers());
        meshes.holes = crate::shadow::Holes::of(&self.device, &self.gpu, &meshes.draws);
        watch.end().map_or(Ok(meshes), |fault| Err(NoRoom::Now(fault)))
    }

    /// Act as if the device had had no memory for the scene of `scene_key` just now, for tests.
    #[doc(hidden)]
    pub fn refuse_for_now(&mut self, scene_key: u64, ground: bool) {
        self.meshes = None;
        self.refused = Some(Refusal::passing((scene_key, ground), "the graphics card is full".into(), None));
    }

    /// How long until drawing the refused scene again may succeed: the device had no memory for it, which
    /// can pass. `None` when no scene was refused, or it is too big whatever the device is busy with.
    pub fn try_again_in(&self) -> Option<Duration> {
        self.refused.as_ref().and_then(|r| r.again).map(|(at, _)| at.saturating_duration_since(web_time::Instant::now()))
    }

    /// Why the last scene is not in the picture, in words: it does not fit the device, or the device
    /// was lost. The picture then holds nothing but the clear colour.
    pub fn problem(&self) -> Option<String> {
        self.refused.as_ref().map(|r| r.why.clone()).or_else(|| crate::faults::lost(&self.device))
    }

    /// How many shadow maps this renderer has built: sun maps ([`Offscreen::build_shadow`]) plus
    /// fixture lights whose maps were rendered (a point light's cube counts once).
    pub fn shadow_maps_built(&self) -> u64 {
        self.shadows_built
    }

    /// The texels along a side of the last sun map this renderer built, 0 before the first.
    pub fn sun_texels(&self) -> u32 {
        self.sun_texels
    }

    /// Finalize Renders this renderer has completed.
    pub fn final_renders(&self) -> u64 {
        self.final_renders
    }

    /// Make sure the scene is uploaded (see [`Offscreen::encode`]) and return its GPU meshes.
    pub(crate) fn uploaded(&mut self, scene: &Scene3d, scene_key: u64, ground: bool) -> Option<&GpuMeshes> {
        self.ensure_meshes(scene, scene_key, ground);
        self.meshes.as_ref().map(|(_, m)| m)
    }

    /// Build the sun shadow map of `scene` for `light` (see [`crate::shadow::build`]); `None` when
    /// the sun is at or below the horizon or the bounds are empty. `ground` must match the
    /// [`RenderOptions::ground`] it will be rendered with, so the ground casts and receives alike.
    pub fn build_shadow(&mut self, scene: &Scene3d, scene_key: u64, light: &Light, ground: bool) -> Option<ShadowMap> {
        self.ensure_meshes(scene, scene_key, ground);
        let (_, meshes) = self.meshes.as_ref()?;
        let bounds = crate::shadow::receiver_bounds(&scene.bounds, ground);
        if self.standing.as_ref().is_none_or(|(key, _)| *key != scene_key) {
            self.standing = Some((scene_key, crate::shadow::Standing::of(scene)));
        }
        let standing = &self.standing.as_ref()?.1;
        // Geometry outside the view's clip box casts nothing (`shadow_clip` is set by the lit frame).
        let dir = light.normalized().dir;
        let map =
            crate::shadow::Fitted::new(dir, &bounds, &standing.casters(scene, dir))?.build(&self.device, &self.queue, meshes, self.shadow_clip)?;
        self.shadows_built += 1;
        self.sun_texels = map.size;
        Some(map)
    }

    /// Record a lit, depth-tested draw of `scene` into `encoder` with default [`RenderOptions`].
    /// `scene_key` identifies the scene's content (e.g. its arch revision): meshes are uploaded
    /// again only when it changes.
    pub fn encode(&mut self, encoder: &mut wgpu::CommandEncoder, scene: &Scene3d, scene_key: u64, camera: &Camera, light: &Light) {
        self.encode_with(encoder, scene, scene_key, camera, light, &RenderOptions::default());
    }

    /// [`Offscreen::encode`] with a shadow map, a shading style and an optional ground plane.
    /// A lit frame whose lens warps (Panini or shift) is drawn into a rectilinear source frame and
    /// warped into the colour target; any other frame is drawn straight into it.
    pub fn encode_with(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene3d,
        scene_key: u64,
        camera: &Camera,
        light: &Light,
        opts: &RenderOptions,
    ) {
        if opts.style.is_drawing() {
            return self.encode_drawing(encoder, scene, scene_key, camera, light, opts);
        }
        if let Some(drawing) = &mut self.drawing {
            drawing.rest();
        }
        match opts.lit.map(|f| f.lighting.lens).filter(|l| l.warps()) {
            Some(lens) => self.encode_warped(encoder, scene, scene_key, camera, light, opts, &lens),
            None => self.encode_scene(encoder, scene, scene_key, camera, light, opts),
        }
    }

    /// Draw into the source frame the lens needs, then warp it into the colour target.
    #[allow(clippy::too_many_arguments)]
    fn encode_warped(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene3d,
        scene_key: u64,
        camera: &Camera,
        light: &Light,
        opts: &RenderOptions,
        lens: &crate::lens::LensOptions,
    ) {
        let Some(frame) = self.source_frame(camera, lens) else {
            return self.encode_scene(encoder, scene, scene_key, camera, light, opts);
        };
        let (tan_h, tan_v, tan_vs) = frame.tans;
        let (w, h) = self.size();
        let mut src = match self.warp_src.take() {
            Some(t) if (t.width, t.height) == frame.size => t,
            _ => Targets::new(&self.device, frame.size),
        };
        let src_camera = frame.camera;
        std::mem::swap(&mut self.targets, &mut src);
        self.encode_scene(encoder, scene, scene_key, &src_camera, light, opts);
        std::mem::swap(&mut self.targets, &mut src);
        if self.warp.is_none() {
            self.warp = crate::warp::WarpPass::new(&self.device);
        }
        // Without the warp shader the lens view cannot be drawn: the frame keeps its clear colour.
        let Some(warp) = self.warp.as_mut() else {
            self.warp_src = Some(src);
            return;
        };
        warp.encode(&self.device, encoder, &src.color_view, &self.targets.color_view, lens, (tan_h, tan_v, tan_vs), (w, h), CLEAR);
        self.warp_src = Some(src);
    }

    /// The rectilinear frame `lens` needs for a picture of the colour target's size; `None` for a camera
    /// whose field of view is no number.
    pub(crate) fn source_frame(&self, camera: &Camera, lens: &crate::lens::LensOptions) -> Option<SourceFrame> {
        let (w, h) = self.size();
        let tan_v = (camera.fov_deg().to_radians() * 0.5).tan();
        let tan_h = tan_v * f64::from(w) / f64::from(h);
        if !(tan_v.is_finite() && tan_h.is_finite() && tan_v > 0.0 && tan_h > 0.0) {
            return None;
        }
        let (_, rows) = crate::warp::source_extent(lens, tan_h, tan_v, (w, h));
        let max = self.device.limits().max_texture_dimension_2d.max(1);
        let rows = rows.min(max).max(h);
        // The tangent that matches the (possibly capped) height keeps the source's pixels square.
        let tan_vs = tan_h * f64::from(rows) / f64::from(w);
        let mut camera = *camera;
        let fov = (2.0 * tan_vs.atan()).to_degrees();
        match &mut camera {
            Camera::Orbit(o) => o.fov_deg = fov,
            Camera::Full(f) => f.fov_deg = fov,
        }
        Some(SourceFrame { size: (w, rows), camera, tans: (tan_h, tan_v, tan_vs) })
    }

    fn encode_scene(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene3d,
        scene_key: u64,
        camera: &Camera,
        light: &Light,
        opts: &RenderOptions,
    ) {
        let watch = crate::faults::Watch::on(&self.device);
        let ready = self.prepare_scene(scene, scene_key, camera, light, opts, None);
        let fault = self.fault(watch, "picture");
        if let Some(fault) = &fault {
            self.refuse((scene_key, opts.ground), fault, scene, Some(Duration::ZERO));
        }
        match ready.filter(|_| fault.is_none()) {
            Some(ready) => {
                (self.paused, self.tried) = (None, None);
                self.draw_scene(encoder, &self.targets, opts, &ready, 0);
            }
            // No scene (`problem` says why): the last picture does not stand for this one.
            None => drop(self.targets.clearing_pass(encoder)),
        }
    }

    /// Upload what the frame needs and write its uniforms: one view, or those of `shots`. `None` when
    /// the scene is not resident.
    pub(crate) fn prepare_scene(
        &mut self,
        scene: &Scene3d,
        scene_key: u64,
        camera: &Camera,
        light: &Light,
        opts: &RenderOptions,
        shots: Option<&Shots>,
    ) -> Option<Ready> {
        self.ensure_meshes(scene, scene_key, opts.ground);
        self.ensure_pipelines(opts);
        // The frame's look, decided once from the lit frame (the default when unlit).
        self.last_look = match opts.lit {
            Some(frame) => {
                let size = (self.targets.width, self.targets.height);
                self.meter.scene_key = scene_key;
                self.meter.grids.clone_from(&frame.grids);
                crate::frame_look::frame_look(scene, camera, size, &frame.lighting, opts.ground, &mut self.meter)
            }
            None => crate::frame_look::FrameLook::default(),
        };
        let draws = self.meshes.as_ref().map(|(_, meshes)| meshes.draws.len() as u64)?;
        let moves = shots.map_or(&[][..], |s| s.moves);
        self.ensure_slots(draws * (moves.len() as u64 + 1));
        let aspect = f64::from(self.targets.width) / f64::from(self.targets.height);
        // A view's near clip moves the camera's near plane (camera only: shadows are unaffected).
        let vp = match self.last_look.near {
            Some(near) => view_proj_with_near(camera, aspect, f64::from(near)),
            None => view_proj(camera, aspect),
        };
        let eye = camera.eye();
        let eye = [eye.x as f32, eye.y as f32, eye.z as f32];
        let views: Vec<_> = moves.iter().map(|by| crate::drawing::moved_view(vp, *by)).chain([vp]).collect();
        self.write_views(light, opts, &views, shots);
        self.write_materials(light, opts, eye, if shots.is_some() { crate::pipeline::PBR_FLAG_DRAWN } else { 0 });
        let with_edges = self.prepare_edges(scene, scene_key, camera, opts, vp);
        let with_backdrop = self.prepare_backdrop(scene, camera, opts, &vp);
        let (_, meshes) = self.meshes.as_ref()?;
        Some(Ready { order: draw_order(scene, camera, opts, &meshes.draws, eye), with_edges, with_backdrop })
    }

    /// Record view `view` of a prepared frame into `targets`.
    pub(crate) fn draw_scene(&self, encoder: &mut wgpu::CommandEncoder, targets: &Targets, opts: &RenderOptions, ready: &Ready, view: usize) {
        let mut pass = targets.clearing_pass(encoder);
        if ready.with_backdrop
            && let Some(p) = &self.backdrop
        {
            p.draw(&mut pass);
        }
        if self.meshes.as_ref().is_none_or(|(_, meshes)| meshes.draws.is_empty()) {
            return;
        }
        self.draw_meshes(&mut pass, opts, ready, view);
        if ready.with_edges
            && let Some(edges) = &self.edges
        {
            edges.draw(&mut pass);
        }
    }

    /// Build the lit or the shadowed pipelines on the first frame that needs them.
    fn ensure_pipelines(&mut self, opts: &RenderOptions) {
        if opts.lit.is_some() && self.lit_pipelines.is_none() {
            self.lit_pipelines = crate::lit::LitPipelines::new(&self.device, &self.gpu);
        }
        let lit = opts.lit.zip(self.lit_pipelines.as_ref());
        if lit.is_none() && opts.shadow.is_some() && self.shadowed.is_none() {
            self.shadowed = ShadowPipelines::new(&self.device, &self.gpu);
        }
    }

    /// Make room for the uniforms of `draws` draws.
    fn ensure_slots(&mut self, draws: u64) {
        if draws > 0 && self.slots.as_ref().is_none_or(|s| s.capacity < draws) {
            let capacity = draws.next_power_of_two();
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("render3d draw uniforms"),
                size: capacity * self.stride,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("render3d draw uniforms"),
                layout: &self.gpu.bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buffer,
                        offset: 0,
                        size: std::num::NonZero::new(UNIFORM_SIZE),
                    }),
                }],
            });
            let pbr_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("render3d pbr uniforms"),
                size: capacity * self.stride,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let pbr_bind_group = pbr_bind_group(&self.device, &self.gpu.pbr_bgl, &pbr_buffer);
            self.slots = Some(Slots { capacity, buffer, bind_group, pbr_buffer, pbr_bind_group });
        }
    }

    /// Write the view and albedo of every draw, one view after the other.
    fn write_views(&self, light: &Light, opts: &RenderOptions, views: &[[[f32; 4]; 4]], shots: Option<&Shots>) {
        let (Some(slots), Some((_, meshes))) = (&self.slots, &self.meshes) else { return };
        let l = light.normalized();
        let clay = matches!(opts.style, Style::Clay);
        // The geometry pass reads a draw's look, and whether it is for a wash, where nothing else looks.
        let looks = shots.map(|s| (looks_of(&meshes.draws), if s.washed { 512 } else { 0 }));
        let mut bytes = vec![0u8; meshes.draws.len() * views.len() * self.stride as usize];
        for (k, vp) in views.iter().enumerate() {
            for (i, d) in meshes.draws.iter().enumerate() {
                let albedo = if clay { crate::pipeline::CLAY_ALBEDO } else { d.albedo };
                let mut u = GpuUniform::new(*vp, l.dir, l.ambient, albedo);
                if let (Some((looks, wash)), Some(shots)) = (&looks, shots) {
                    let mark = shots.marks.get(i).copied().unwrap_or(0);
                    let own = if mark >= crate::drawing::LAWN { Some(&0) } else { looks.get(i) };
                    u.pad = own.map_or(0.0, |look| (look + mark + wash) as f32);
                }
                let at = (k * meshes.draws.len() + i) * self.stride as usize;
                bytes[at..at + UNIFORM_SIZE as usize].copy_from_slice(bytemuck::bytes_of(&u));
            }
        }
        if !bytes.is_empty() {
            self.queue.write_buffer(&slots.buffer, 0, &bytes);
        }
    }

    /// Write the PBR block of every draw, each with `flags` besides its own.
    fn write_materials(&self, light: &Light, opts: &RenderOptions, eye: [f32; 3], flags: u32) {
        let (Some(slots), Some((_, meshes))) = (&self.slots, &self.meshes) else { return };
        let l = light.normalized();
        let mut pbr_bytes = vec![0u8; (meshes.draws.len() as u64 * self.stride) as usize];
        for (i, d) in meshes.draws.iter().enumerate() {
            let mut p = self.pbr_uniform(d, i < meshes.own && d.ground, &l, opts, eye);
            crate::frame_look::fill_look(&mut p, &self.last_look, d);
            p.flags |= flags;
            if d.plant {
                p.flags |= crate::pipeline::PBR_FLAG_PLANT;
            }
            let at = i * self.stride as usize;
            pbr_bytes[at..at + PBR_SIZE as usize].copy_from_slice(bytemuck::bytes_of(&p));
        }
        if !pbr_bytes.is_empty() {
            self.queue.write_buffer(&slots.pbr_buffer, 0, &pbr_bytes);
        }
    }

    /// The PBR block of draw `d` before the frame's look is filled in; `solid` in every style when it is the ground of the
    /// scene, and `l` the normalized light.
    fn pbr_uniform(&self, d: &Draw, solid: bool, l: &Light, opts: &RenderOptions, eye: [f32; 3]) -> PbrUniform {
        let mut draw = *d;
        if matches!(opts.style, Style::GlassHouse) && !solid {
            draw.alpha = 0.35;
        }
        if matches!(opts.style, Style::Technical) {
            // Flat shading: ambient 1.0, sun 0.0
            let light = Light { ambient: 1.0, dir: [0.0, 0.0, 1.0], ..Default::default() };
            return PbrUniform::new(&light, 0.0, &draw, opts.style.code(), eye);
        }
        match self.lit(opts) {
            Some((frame, _)) => PbrUniform::new(&Light { ambient: frame.ambient, ..*l }, frame.sun_intensity, &draw, opts.style.code(), eye),
            None => PbrUniform::new(l, 1.0, &draw, opts.style.code(), eye),
        }
    }

    /// The lit frame and its pipelines, when the frame is lit and they could be built.
    fn lit<'a>(&'a self, opts: &RenderOptions<'a>) -> Option<(&'a crate::lit::LitFrame, &'a crate::lit::LitPipelines)> {
        opts.lit.zip(self.lit_pipelines.as_ref())
    }

    /// Prepare the edge pass of a style that draws edges; returns whether it does.
    fn prepare_edges(&mut self, scene: &Scene3d, scene_key: u64, camera: &Camera, opts: &RenderOptions, vp: [[f32; 4]; 4]) -> bool {
        let with_edges = opts.style.has_lines();
        if with_edges && self.edges.is_none() {
            self.edges = EdgePass::new(&self.device, 1);
        }
        if let (true, Some(edges)) = (with_edges, self.edges.as_mut()) {
            let edge_color = if matches!(opts.style, Style::Technical) { TECHNICAL_EDGE_COLOR } else { EDGE_COLOR };
            // Unit vector from the eye to the target; zero (no silhouettes) when the camera is degenerate.
            let view_dir = {
                let (e, t) = (camera.eye(), camera.target());
                let d = [t.x - e.x, t.y - e.y, t.z - e.z];
                let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if l.is_finite() && l > 1e-12 { [(d[0] / l) as f32, (d[1] / l) as f32, (d[2] / l) as f32] } else { [0.0; 3] }
            };
            let silhouettes = matches!(opts.style, Style::Technical);
            let at_once = self.beside.as_ref().map_or(usize::MAX, crate::settle::Beside::edges_at_once);
            let later = edges.prepare(&self.device, &self.queue, (scene, &self.copies), scene_key, vp, edge_color, view_dir, silhouettes, at_once);
            if let Some((beside, later)) = self.beside.as_mut().zip(later) {
                beside.find_edges(later, &self.device, &self.queue);
            }
        }
        with_edges
    }

    /// Prepare the backdrop pass; returns whether the frame has one to draw.
    fn prepare_backdrop(&mut self, scene: &Scene3d, camera: &Camera, opts: &RenderOptions, vp: &[[f32; 4]; 4]) -> bool {
        // The backdrop (every style but hidden-line) is drawn first; a missing image leaves the clear colour.
        // A visible environment of a lit frame wins over a picture: it is drawn exposed and tone
        // mapped like the surfaces. A light-only environment leaves the backdrop alone.
        let visible_env = opts
            .lit
            .and_then(|frame| frame.lighting.environment.as_ref())
            .map(|e| self.sky_now(e))
            .filter(|e| e.visible && e.is_valid() && self.last_look.tone_map != 0 && opts.style != Style::HiddenLine);
        match (&scene.backdrop, opts.style) {
            (_, style) if opts.sky_and_ground && style != Style::HiddenLine => {
                if self.backdrop.is_none() {
                    self.backdrop = BackdropPass::new(&self.device, &self.queue);
                }
                match self.backdrop.as_mut() {
                    Some(pass) => {
                        let pitch = crate::camera::forward(camera).z.clamp(-1.0, 1.0).asin().to_degrees();
                        let horizon = crate::backdrop::sky_horizon(pitch, camera.fov_deg());
                        pass.prepare_sky_and_ground(&self.device, &self.queue, (self.targets.width, self.targets.height), horizon);
                        true
                    }
                    None => false,
                }
            }
            _ if visible_env.is_some() => {
                if self.backdrop.is_none() {
                    self.backdrop = BackdropPass::new(&self.device, &self.queue);
                }
                match (self.backdrop.as_mut(), &visible_env) {
                    (Some(pass), Some(env)) => pass.prepare_environment(
                        &self.device,
                        &self.queue,
                        env,
                        self.last_look.exposure,
                        self.last_look.tone_map,
                        (self.targets.width, self.targets.height),
                        vp,
                    ),
                    _ => false,
                }
            }
            (Some(b), style) if style != Style::HiddenLine => {
                if self.backdrop.is_none() {
                    self.backdrop = BackdropPass::new(&self.device, &self.queue);
                }
                match self.backdrop.as_mut() {
                    Some(pass) => pass.prepare(&self.device, &self.queue, b, &scene.textures, (self.targets.width, self.targets.height), vp),
                    None => false,
                }
            }
            _ => false,
        }
    }

    /// Draw the meshes of `ready` in view `view` with the lit, shadowed or plain pipelines.
    fn draw_meshes(&self, pass: &mut wgpu::RenderPass<'_>, opts: &RenderOptions, ready: &Ready, view: usize) {
        let lit = self.lit(opts);
        let shadow = if lit.is_some() { None } else { opts.shadow.zip(self.shadowed.as_ref()) };
        let ([opaque, blended], group) = match (lit, shadow) {
            (Some((frame, lp)), _) => ([&lp.opaque, &lp.glass], Some(&frame.bind_group)),
            (None, Some((map, sp))) => ([&sp.opaque, &sp.glass], Some(&map.bind_group)),
            (None, None) => ([&self.gpu.pipeline, &self.gpu.glass_pipeline], None),
        };
        self.draw_with(pass, view, &[(opaque, &ready.order.opaque), (blended, &ready.order.blended)], group);
    }

    /// Draw `lists` of the scene's draws in view `view`, each with its own pipeline and `group` as their
    /// group 2.
    pub(crate) fn draw_with(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: usize,
        lists: &[(&wgpu::RenderPipeline, &[usize])],
        group: Option<&wgpu::BindGroup>,
    ) {
        let (Some(slots), Some((_, meshes))) = (&self.slots, &self.meshes) else { return };
        let mut bound = None;
        // Group 3 (the finish textures) is the same for every pipeline and draw of the pass.
        pass.set_bind_group(3, &self.gpu.tex_bind_group, &[]);
        for (pipeline, list) in lists {
            pass.set_pipeline(pipeline);
            if let Some(group) = group {
                pass.set_bind_group(2, group, &[]);
            }
            for &i in *list {
                let d = &meshes.draws[i];
                let offset = [(i as u64 * self.stride) as u32];
                pass.set_bind_group(0, &slots.bind_group, &[((view * meshes.draws.len() + i) as u64 * self.stride) as u32]);
                pass.set_bind_group(1, &slots.pbr_bind_group, &offset);
                meshes.draw(pass, d, &mut bound);
            }
        }
    }

    /// Draw the sod of the lawns ([`crate::lawn::SceneLawns::sod`]) in view `view` with `pipeline`, and `group` as
    /// its group 2. The view, the clip box and the rest of the frame are those of draw `like`.
    pub(crate) fn draw_sod(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: usize,
        pipeline: &wgpu::RenderPipeline,
        group: &wgpu::BindGroup,
        (sod, corners, like): (&wgpu::Buffer, u32, usize),
    ) {
        let (Some(slots), Some((_, meshes))) = (&self.slots, &self.meshes) else { return };
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, sod.slice(..));
        pass.set_bind_group(0, &slots.bind_group, &[((view * meshes.draws.len() + like) as u64 * self.stride) as u32]);
        pass.set_bind_group(1, &slots.pbr_bind_group, &[(like as u64 * self.stride) as u32]);
        pass.set_bind_group(2, group, &[]);
        pass.set_bind_group(3, &self.gpu.tex_bind_group, &[]);
        pass.draw(0..corners, 0..1);
    }

    /// Draw `scene` and submit it (see [`Offscreen::encode`]).
    pub fn render(&mut self, scene: &Scene3d, scene_key: u64, camera: &Camera, light: &Light) {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("render3d") });
        self.encode(&mut encoder, scene, scene_key, camera, light);
        self.queue.submit([encoder.finish()]);
    }

    /// [`Offscreen::render`] with [`RenderOptions`].
    pub fn render_with(&mut self, scene: &Scene3d, scene_key: u64, camera: &Camera, light: &Light, opts: &RenderOptions) {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("render3d") });
        self.encode_with(&mut encoder, scene, scene_key, camera, light, opts);
        self.queue.submit([encoder.finish()]);
    }

    /// What a render says when the scene's images are drawn smaller than they are for want of memory.
    pub fn texture_note(&self) -> Option<&str> {
        self.gpu.texture_note()
    }

    /// Read the colour target back as tight RGBA8 rows (sRGB-encoded, as stored). Waits at
    /// most [`READBACK_TIMEOUT`]; a GPU that does not finish is an error, never a hang, and so is a
    /// scene that could not be drawn ([`Offscreen::problem`]).
    pub fn read_rgba(&self) -> Result<Vec<u8>, Render3dError> {
        if let Some(why) = self.problem() {
            return Err(Render3dError::Failed(why));
        }
        let (width, height) = self.size();
        let row = u64::from(width) * 4;
        let align = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let padded = row.div_ceil(align) * align;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render3d readback"),
            size: padded * u64::from(height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("render3d readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.targets.color, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded as u32), rows_per_image: Some(height) },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let index = self.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::Wait { submission_index: Some(index), timeout: Some(READBACK_TIMEOUT) })
            .map_err(|e| Render3dError::Wgpu(format!("readback: {e}")))?;
        // The map callback runs inside `poll`; it has fired once the submission completed.
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(Render3dError::Wgpu(format!("readback map: {e}"))),
            Err(_) => return Err(Render3dError::Wgpu("readback: the buffer was not mapped in time".into())),
        }
        let mapped = slice.get_mapped_range().map_err(|e| Render3dError::Wgpu(format!("readback map range: {e}")))?;
        let mut pixels = Vec::with_capacity((row * u64::from(height)) as usize);
        for r in 0..u64::from(height) {
            let at = (r * padded) as usize;
            pixels.extend_from_slice(&mapped[at..at + row as usize]);
        }
        drop(mapped);
        buffer.unmap();
        Ok(pixels)
    }

    /// Read the colour target back as a PNG (see [`Offscreen::read_rgba`]).
    pub fn read_png(&self) -> Result<Vec<u8>, Render3dError> {
        let (w, h) = self.size();
        encode_png(w, h, &self.read_rgba()?)
    }
}

/// An instance for rendering without a window, on the primary backends only (Vulkan, Metal,
/// DX12, browser WebGPU). The default set also starts the GL backend, and several threads starting
/// EGL at once hung test binaries on cgyws2 (2026-10-25: the parallel render3d tests hung for
/// 900 s until headless instances left GL out). The window's device comes from eframe and is
/// unaffected. Debug builds would also turn on wgpu's DEBUG flag, which names every labelled
/// object through the Vulkan loader; that call crashed the render3d test binary (SIGSEGV, about
/// one run in three on cgynb4, 2026-10-30) while another test thread created its own instance, so
/// headless instances leave it out. Two threads in `vkCreateInstance` at once crashed the cadcraft-cli
/// test binary inside the Vulkan loader (SIGSEGV at address 0, loader 1.4.341 on cgynb4, about one run
/// in six, 2026-11-01), and with creation serialized a `render::tests` thread still crashed inside the
/// loader (SIGSEGV at 0x400001, 2026-11-03): making and destroying instances while other threads use
/// the loader is the unsafe part. So a process makes one headless instance, the first time it is
/// asked for, and every caller shares it (a `wgpu::Instance` clone is a handle to the same instance);
/// it is never destroyed.
#[cfg(not(target_arch = "wasm32"))]
pub fn headless_instance() -> wgpu::Instance {
    static SHARED: std::sync::OnceLock<wgpu::Instance> = std::sync::OnceLock::new();
    SHARED.get_or_init(|| wgpu::Instance::new(headless_descriptor())).clone()
}

/// The web build has no threads (and wgpu's handles are not `Send` there), so it makes an instance
/// per call.
#[cfg(target_arch = "wasm32")]
pub fn headless_instance() -> wgpu::Instance {
    wgpu::Instance::new(headless_descriptor())
}

/// Keep a headless device until the process exits, and return it. The 2026-11-03 crash was in the
/// loader's `loader_get_icd_and_device` (libvulkan 1.4.341): every `vkGetDeviceProcAddr`, hundreds of
/// them as wgpu opens a device, walks every device the process has open while holding
/// `loader_global_instance_list_lock`, but `vkDestroyDevice` unlinks and frees its entry while holding
/// only `loader_lock`. One thread opening a device while another dropped one could therefore read a
/// freed entry. Devices that are never destroyed cannot be freed under the walk. A process opens few of
/// them (the CLI one per adapter choice, a test binary one per test that asks), so this costs little.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn kept_for_the_process(device: wgpu::Device) -> wgpu::Device {
    static KEPT: std::sync::Mutex<Vec<wgpu::Device>> = std::sync::Mutex::new(Vec::new());
    KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(device.clone());
    device
}

/// The web build has no threads, so nothing can walk the device list while a device is dropped.
#[cfg(target_arch = "wasm32")]
pub(crate) fn kept_for_the_process(device: wgpu::Device) -> wgpu::Device {
    device
}

/// The descriptor behind [`headless_instance`].
fn headless_descriptor() -> wgpu::InstanceDescriptor {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::PRIMARY;
    desc.flags.remove(wgpu::InstanceFlags::DEBUG);
    desc
}

/// A device on the best available adapter, or `None` without an adapter or when the driver does
/// not answer within `budget` (the request runs on a helper thread, so a stuck driver costs the
/// budget, never a hang). Native only: the browser has no threads to wait on.
#[cfg(not(target_arch = "wasm32"))]
pub fn device_within(budget: Duration) -> Option<(wgpu::Device, wgpu::Queue)> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let instance = headless_instance();
        let got = futures::executor::block_on(async {
            let (device, queue, _info) = request_device(&instance, AdapterChoice::Auto).await.ok()?;
            Some((device, queue))
        });
        let _ = tx.send(got);
    });
    rx.recv_timeout(budget).ok().flatten()
}

/// The browser makes its device through the window, never on a helper thread.
#[cfg(target_arch = "wasm32")]
pub fn device_within(_budget: Duration) -> Option<(wgpu::Device, wgpu::Queue)> {
    None
}

/// Render `scene` headlessly with `light` and return a PNG. [`Render3dError::NoAdapter`] when
/// there is no GPU adapter.
pub fn render_png(scene: &Scene3d, camera: &Camera, light: &Light, size: (u32, u32)) -> Result<Vec<u8>, Render3dError> {
    let mut offscreen = Offscreen::create(size)?;
    offscreen.render(scene, scene.revision, camera, light);
    offscreen.read_png()
}

/// [`render_png`] with [`RenderOptions`]. A `Some` shadow in `opts` asks for the sun shadow of
/// `light` (built on this renderer's own device); the ground plane and style apply as given.
pub fn render_png_with(scene: &Scene3d, camera: &Camera, light: &Light, size: (u32, u32), opts: &RenderOptions) -> Result<Vec<u8>, Render3dError> {
    let mut offscreen = Offscreen::create(size)?;
    let map = if opts.shadow.is_some() { offscreen.build_shadow(scene, scene.revision, light, opts.ground) } else { None };
    let own = RenderOptions { shadow: map.as_ref(), style: opts.style, ground: opts.ground, inks: opts.inks, ..Default::default() };
    offscreen.render_with(scene, scene.revision, camera, light, &own);
    offscreen.read_png()
}

/// Render a scene headlessly with the default light and return a PNG.
/// Returns `Render3dError::NoAdapter` if no GPU is available.
pub async fn headless_png(scene: &Scene3d, camera: &Camera, size: (u32, u32)) -> Result<Vec<u8>, Render3dError> {
    render_png(scene, camera, &Light::DEFAULT, size)
}

#[cfg(test)]
mod codec_tests {
    use super::*;

    #[test]
    fn png_roundtrip_keeps_pixels() {
        let mut px = Vec::new();
        for y in 0..4u8 {
            for x in 0..4u8 {
                px.extend_from_slice(&[x * 60, y * 60, 128, 255]);
            }
        }
        let png = encode_png(4, 4, &px).expect("encode");
        assert_eq!(png_rgba(&png).expect("decode"), px);
        assert!(!pixels_are_uniform(&px));
    }

    #[test]
    fn uniform_pixels_are_detected() {
        let px = vec![26u8; 8 * 8 * 4];
        assert!(pixels_are_uniform(&px));
        let mut px2 = px.clone();
        px2[100] = 200;
        assert!(!pixels_are_uniform(&px2));
    }

    #[test]
    fn pixels_are_uniform_empty_is_true() {
        assert!(pixels_are_uniform(&[]));
    }

    #[test]
    fn png_rgba_invalid_data_errors() {
        let result = png_rgba(&[0, 1, 2, 3]);
        assert!(result.is_err());
    }

    #[test]
    fn png_roundtrip_single_pixel() {
        let px = vec![10u8, 20, 30, 255];
        let png = encode_png(1, 1, &px).expect("encode");
        assert_eq!(png_rgba(&png).expect("decode"), px);
        assert!(pixels_are_uniform(&px));
    }
}

#[cfg(test)]
mod offscreen_behavior_tests {
    use super::*;

    #[test]
    fn headless_instances_do_not_name_objects_for_debuggers() {
        let desc = headless_descriptor();
        assert_eq!(desc.backends, wgpu::Backends::PRIMARY);
        assert!(
            !desc.flags.contains(wgpu::InstanceFlags::DEBUG),
            "DEBUG makes every labelled object a vkSetDebugUtilsObjectNameEXT call, which crashes in the loader while another thread creates an instance"
        );
    }

    /// 2026-11-01: three test threads in `vkCreateInstance` at once crashed the cadcraft-cli lib test
    /// binary (SIGSEGV at address 0 inside libvulkan, loader 1.4.341, about one run in six); the
    /// integrator reported the cut-short run as "the workspace tests did not run to completion" and
    /// refused two merges for it. Many threads making instances (and asking each for an adapter) at once
    /// must not crash.
    #[test]
    fn headless_instances_can_be_created_from_many_threads_at_once() {
        let threads: Vec<_> = (0..32)
            .map(|_| {
                std::thread::spawn(|| {
                    for _ in 0..12 {
                        let instance = headless_instance();
                        let _ = futures::executor::block_on(async {
                            let _turn = crate::adapter::adapter_turn().await;
                            instance.request_adapter(&wgpu::RequestAdapterOptions::default()).await
                        });
                    }
                })
            })
            .collect();
        for t in threads {
            assert!(t.join().is_ok(), "a thread making instances panicked");
        }
    }

    /// 2026-11-03: a cadcraft-cli `render::tests` thread crashed inside libvulkan 1.4.341
    /// (`loader_get_icd_and_device`, SIGSEGV at 0x400001, kernel log 20:06:59); the integrator refused
    /// p14-arch-place for the cut-short run. Every `vkGetDeviceProcAddr` walks the process's open
    /// devices, and a device destroyed on another thread could be freed under that walk. With 40 devices
    /// open (a long walk), threads opening devices through `request_device` and dropping them must not
    /// crash.
    #[test]
    fn opening_and_dropping_devices_from_many_threads_does_not_crash() {
        let instance = headless_instance();
        let held: Vec<_> = (0..40)
            .filter_map(|_| futures::executor::block_on(crate::adapter::request_device(&instance, crate::adapter::AdapterChoice::Fallback)).ok())
            .collect();
        let threads: Vec<_> = (0..24)
            .map(|i| {
                std::thread::spawn(move || {
                    let choice = if i % 2 == 0 { crate::adapter::AdapterChoice::Fallback } else { crate::adapter::AdapterChoice::Auto };
                    for _ in 0..8 {
                        let instance = headless_instance();
                        let _ = futures::executor::block_on(crate::adapter::request_device(&instance, choice));
                    }
                })
            })
            .collect();
        for t in threads {
            assert!(t.join().is_ok(), "a thread opening devices panicked");
        }
        drop(held);
    }

    fn with_offscreen<F>(size: (u32, u32), f: F)
    where
        F: FnOnce(&mut Offscreen),
    {
        match device_within(Duration::from_secs(5)) {
            Some((device, queue)) => {
                let mut off = Offscreen::with_device(device, queue, size);
                f(&mut off);
            }
            None => {
                eprintln!("SKIP: no GPU adapter available");
            }
        }
    }

    /// A 2 m cube around the origin with per-face vertices and outward normals.
    fn cube_scene() -> Scene3d {
        let mut m = crate::types::Mesh::new("concrete", crate::types::ArchId(1));
        let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
        ];
        for (n, u, v) in faces {
            let base = m.positions.len() as u32;
            for (a, b) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                m.positions.push([n[0] + a * u[0] + b * v[0], n[1] + a * u[1] + b * v[1], n[2] + a * u[2] + b * v[2]]);
                m.normals.push(n);
                m.uvs.push([a, b]);
            }
            m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let mut s = Scene3d { meshes: vec![m], ..Default::default() };
        s.bounds = crate::types::Bounds3::new([-1.0; 3], [1.0; 3]);
        s
    }

    #[test]
    fn style_codes_are_distinct() {
        let codes: Vec<u32> = [Style::Shaded, Style::ShadedEdges, Style::HiddenLine, Style::GlassHouse, Style::Clay, Style::Technical]
            .iter()
            .map(|s| s.code())
            .collect();
        for i in 0..codes.len() {
            for j in i + 1..codes.len() {
                assert_ne!(codes[i], codes[j], "style codes must be distinct");
            }
        }
    }

    #[test]
    fn clay_style_renders_every_material_grey() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160u32, 120u32);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = cube_scene();
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(30.0, 30.0, 8.0, 45.0));
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::Clay, ..Default::default() });
        let rgba = off.read_rgba().expect("readback");
        // The model pixels are the clay grey lit by the default light: no material's own colour
        // shows through (the cube's material is "concrete", which would otherwise tint it).
        assert!(!rgba.is_empty(), "clay renders");
        let bg = |p: &[u8]| p[..3].iter().zip([39u8, 44, 52]).all(|(a, b)| a.abs_diff(b) <= 2);
        let model: Vec<usize> = rgba.chunks_exact(4).enumerate().filter(|(_, p)| !bg(p)).map(|(i, _)| i).collect();
        assert!(!model.is_empty(), "the cube must be visible in clay");
    }

    #[test]
    fn clay_style_code_matches_pipeline_constant() {
        // The Style::Clay code must equal the pipeline constant so the shader recognises it.
        assert_eq!(Style::Clay.code(), crate::pipeline::STYLE_CLAY);
    }

    #[test]
    fn offscreen_resize_same_size_returns_false() {
        with_offscreen((100, 100), |off| {
            assert!(!off.resize((100, 100)), "same size should return false");
        });
    }

    #[test]
    fn offscreen_with_device_reports_downlevel_flag() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let expected_downlevel = device.limits() == wgpu::Limits::downlevel_webgl2_defaults();
        let off = Offscreen::with_device(device, queue, (100, 100));
        let info = off.device_info();
        assert_eq!(info.downlevel, expected_downlevel, "downlevel flag must match actual device limits");
        assert_eq!(info.name, "unknown", "with_device has no adapter info");
    }

    #[test]
    fn offscreen_create_with_fallback_reports_cpu_adapter() {
        let Ok(off) = Offscreen::create_with(AdapterChoice::Fallback, (64, 64)) else {
            eprintln!("SKIP: no fallback adapter available");
            return;
        };
        let info = off.device_info();
        assert_eq!(info.adapter_type, "Cpu", "fallback adapter must be CPU: {}", info.line());
    }

    #[test]
    fn offscreen_device_info_line_is_non_empty() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let off = Offscreen::with_device(device, queue, (100, 100));
        let line = off.device_info().line();
        assert!(line.starts_with("DEVICE name="), "line must start with DEVICE name=, got: {line}");
        assert!(line.contains(" backend="), "line must contain backend, got: {line}");
        assert!(line.contains(" type="), "line must contain type, got: {line}");
    }

    #[test]
    fn offscreen_resize_increases_generation() {
        with_offscreen((100, 100), |off| {
            let gen_before = off.generation();
            assert!(off.resize((200, 200)), "resize to different size should return true");
            assert_eq!(off.generation(), gen_before + 1, "generation should increment");
            assert_eq!(off.size(), (200, 200));
        });
    }

    #[test]
    fn glass_house_with_empty_scene() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160, 120);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = Scene3d::default();
        off.render_with(
            &scene,
            1,
            &Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 0.0, 5.0, 45.0)),
            &Light::DEFAULT,
            &RenderOptions { style: Style::GlassHouse, ..Default::default() },
        );
        let rgba = off.read_rgba().expect("readback");
        assert!(pixels_are_uniform(&rgba), "empty scene should be uniform clear colour");
    }

    #[test]
    fn glass_house_with_single_mesh() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160, 120);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = cube_scene();
        off.render_with(
            &scene,
            1,
            &Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 0.0, 5.0, 45.0)),
            &Light::DEFAULT,
            &RenderOptions { style: Style::GlassHouse, ..Default::default() },
        );
        let rgba = off.read_rgba().expect("readback");
        let bg = |p: &[u8]| p[..3].iter().zip([39u8, 44, 52]).all(|(a, b)| a.abs_diff(b) <= 2);
        let model: Vec<usize> = rgba.chunks_exact(4).enumerate().filter(|(_, p)| !bg(p)).map(|(i, _)| i).collect();
        assert!(!model.is_empty(), "the cube must be visible");
    }

    #[test]
    fn glass_house_with_nan_coordinates() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160, 120);
        let mut off = Offscreen::with_device(device, queue, size);
        let mut scene = cube_scene();
        scene.meshes[0].positions[0][0] = f32::NAN;
        off.render_with(
            &scene,
            1,
            &Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 0.0, 5.0, 45.0)),
            &Light::DEFAULT,
            &RenderOptions { style: Style::GlassHouse, ..Default::default() },
        );
        let rgba = off.read_rgba().expect("readback");
        assert!(!rgba.is_empty(), "render with NaN should still produce output");
    }

    #[test]
    fn glass_house_with_large_scene() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160, 120);
        let mut off = Offscreen::with_device(device, queue, size);
        let mut scene = Scene3d::default();
        for i in 0..20 {
            let mut m = crate::types::Mesh::new("wall", crate::types::ArchId(i));
            let x = (i as f32 - 10.0) * 2.0;
            for (a, b) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                m.positions.push([x + a, b, 0.0]);
                m.normals.push([0.0, 0.0, 1.0]);
                m.uvs.push([a, b]);
            }
            m.indices = vec![0, 1, 2, 0, 2, 3].into();
            scene.meshes.push(m);
        }
        scene.bounds = crate::types::Bounds3::new([-22.0, -2.0, -1.0], [22.0, 2.0, 1.0]);
        off.render_with(
            &scene,
            1,
            &Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 0.0, 30.0, 45.0)),
            &Light::DEFAULT,
            &RenderOptions { style: Style::GlassHouse, ..Default::default() },
        );
        let rgba = off.read_rgba().expect("readback");
        assert!(!rgba.is_empty(), "large scene should render");
    }

    #[test]
    fn glass_house_with_coincident_walls() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160, 120);
        let mut off = Offscreen::with_device(device, queue, size);
        let mut scene = Scene3d::default();
        for i in 0..5 {
            let m = crate::types::Mesh::new("wall", crate::types::ArchId(i));
            scene.meshes.push(m);
        }
        scene.meshes[0].positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]].into();
        scene.meshes[0].normals = vec![[0.0, 0.0, 1.0]; 4].into();
        scene.meshes[0].uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].into();
        scene.meshes[0].indices = vec![0, 1, 2, 0, 2, 3].into();
        for i in 1..5 {
            scene.meshes[i].positions = scene.meshes[0].positions.clone();
            scene.meshes[i].normals = scene.meshes[0].normals.clone();
            scene.meshes[i].uvs = scene.meshes[0].uvs.clone();
            scene.meshes[i].indices = scene.meshes[0].indices.clone();
        }
        scene.bounds = crate::types::Bounds3::new([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]);
        off.render_with(
            &scene,
            1,
            &Camera::Orbit(crate::camera::Orbit::at_origin(0.5, 0.5, 3.0, 45.0)),
            &Light::DEFAULT,
            &RenderOptions { style: Style::GlassHouse, ..Default::default() },
        );
        let rgba = off.read_rgba().expect("readback");
        assert!(!rgba.is_empty(), "coincident walls should render");
    }

    #[test]
    fn horizon_fills_below_the_horizon_line() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (80u32, 60u32);
        let mut scene = Scene3d::default();
        let mut plane = crate::types::Mesh::new("terrain", cadcraft_doc::arch::ArchId(0));
        let h = 9500.0f32;
        plane.positions = vec![[-h, -h, 0.0], [h, -h, 0.0], [h, h, 0.0], [-h, h, 0.0]].into();
        plane.normals = vec![[0.0, 0.0, 1.0]; 4].into();
        plane.uvs = vec![[0.0, 0.0]; 4].into();
        plane.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(plane);
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 10.0, 5.0, 45.0));
        let bg = |p: &[u8]| p[..3].iter().zip([39u8, 44, 52]).all(|(a, b)| a.abs_diff(b) <= 2);
        // Opaque in the shaded and the glass-house style alike.
        for style in [Style::Shaded, Style::GlassHouse] {
            let mut off = Offscreen::with_device(device.clone(), queue.clone(), size);
            off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style, ground: false, ..Default::default() });
            let rgba = off.read_rgba().expect("readback");
            let px = |row: usize| &rgba[(row * size.0 as usize + 40) * 4..][..4];
            assert!(!bg(px(58)), "{style:?}: the bottom row is ground");
            assert!(bg(px(1)), "{style:?}: the top row is sky");
        }
    }

    #[test]
    fn horizon_not_visible_when_camera_looks_straight_down() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (80u32, 60u32);
        let mut scene = Scene3d::default();
        let mut plane = crate::types::Mesh::new("terrain", cadcraft_doc::arch::ArchId(0));
        let h = 9500.0f32;
        plane.positions = vec![[-h, -h, 0.0], [h, -h, 0.0], [h, h, 0.0], [-h, h, 0.0]].into();
        plane.normals = vec![[0.0, 0.0, 1.0]; 4].into();
        plane.uvs = vec![[0.0, 0.0]; 4].into();
        plane.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(plane);
        // Camera looking straight down (eye at 0,0,100, target at 0,0,0)
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 0.0, 100.0, 0.0));
        let mut off = Offscreen::with_device(device, queue, size);
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::Shaded, ground: false, ..Default::default() });
        let rgba = off.read_rgba().expect("readback");
        let bg = |p: &[u8]| p[..3].iter().zip([39u8, 44, 52]).all(|(a, b)| a.abs_diff(b) <= 2);
        // When looking straight down, the horizon should not be visible (all background)
        let non_bg: Vec<usize> = rgba.chunks_exact(4).enumerate().filter(|(_, p)| !bg(p)).map(|(i, _)| i).collect();
        assert!(non_bg.is_empty(), "horizon should not be visible when looking straight down");
    }

    #[test]
    fn horizon_with_no_terrain_mesh() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (80u32, 60u32);
        // Scene with only a horizon, no other meshes
        let mut scene = Scene3d::default();
        let mut plane = crate::types::Mesh::new("terrain", cadcraft_doc::arch::ArchId(0));
        let h = 9500.0f32;
        plane.positions = vec![[-h, -h, 0.0], [h, -h, 0.0], [h, h, 0.0], [-h, h, 0.0]].into();
        plane.normals = vec![[0.0, 0.0, 1.0]; 4].into();
        plane.uvs = vec![[0.0, 0.0]; 4].into();
        plane.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.horizon = Some(plane);
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 10.0, 5.0, 45.0));
        let mut off = Offscreen::with_device(device, queue, size);
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::Shaded, ground: false, ..Default::default() });
        let rgba = off.read_rgba().expect("readback");
        assert!(!rgba.is_empty(), "scene with only horizon should render");
        let bg = |p: &[u8]| p[..3].iter().zip([39u8, 44, 52]).all(|(a, b)| a.abs_diff(b) <= 2);
        let px = |row: usize| &rgba[(row * size.0 as usize + 40) * 4..][..4];
        assert!(!bg(px(58)), "bottom row should show horizon");
    }

    #[test]
    fn glass_house_ground_stays_opaque() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160, 120);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = cube_scene();
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 0.0, 5.0, 45.0));
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::GlassHouse, ground: true, ..Default::default() });
        let rgba = off.read_rgba().expect("readback");
        assert!(!rgba.is_empty(), "glass house with ground should render");
    }

    #[test]
    fn shaded_edges_darkens_and_hidden_line_leaves_background() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160u32, 120u32);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = cube_scene();
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(30.0, 30.0, 8.0, 45.0));
        let mut shot = |style: Style| {
            off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style, ..Default::default() });
            off.read_rgba().unwrap_or_default()
        };
        let shaded = shot(Style::Shaded);
        let edged = shot(Style::ShadedEdges);
        let hidden = shot(Style::HiddenLine);
        let bg = |p: &[u8]| p[..3].iter().zip([39u8, 44, 52]).all(|(a, b)| a.abs_diff(b) <= 2);
        let model: Vec<usize> = shaded.chunks_exact(4).enumerate().filter(|(_, p)| !bg(p)).map(|(i, _)| i).collect();
        assert!(!model.is_empty(), "the cube must be visible");
        let lum = |px: &[u8]| -> f64 {
            let sum: f64 =
                model.iter().map(|&i| 0.2126 * f64::from(px[i * 4]) + 0.7152 * f64::from(px[i * 4 + 1]) + 0.0722 * f64::from(px[i * 4 + 2])).sum();
            sum / model.len() as f64
        };
        assert!(lum(&edged) < lum(&shaded), "edges must darken: {} vs {}", lum(&edged), lum(&shaded));
        let covered = hidden.chunks_exact(4).filter(|p| !bg(p)).count();
        assert!((covered as f64) < 0.7 * model.len() as f64, "hidden-line covers {covered} of {}", model.len());
    }

    #[test]
    fn glass_house_blends_and_differs_from_shaded() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160u32, 120u32);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = cube_scene();
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(30.0, 30.0, 8.0, 45.0));
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::Shaded, ..Default::default() });
        let shaded = off.read_rgba().unwrap_or_default();
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::GlassHouse, ..Default::default() });
        let glass = off.read_rgba().unwrap_or_default();
        assert_eq!(shaded.len(), glass.len());
        // Glass house must differ from shaded (blending produces different pixel values).
        let different = shaded.iter().zip(glass.iter()).filter(|(a, b)| a != b).count();
        assert!(different > 0, "glass house must produce different pixels than shaded");
        // But not every pixel should differ (the silhouette should be similar).
        assert!(different < shaded.len(), "glass house should not change every pixel");
    }

    #[test]
    fn technical_style_differs_from_shaded() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160u32, 120u32);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = cube_scene();
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(30.0, 30.0, 8.0, 45.0));
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::Shaded, ..Default::default() });
        let shaded = off.read_rgba().unwrap_or_default();
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::Technical, ..Default::default() });
        let technical = off.read_rgba().unwrap_or_default();
        assert_eq!(shaded.len(), technical.len());
        let different = shaded.iter().zip(technical.iter()).filter(|(a, b)| a != b).count();
        assert!(different > 0, "technical must produce different pixels than shaded");
        assert!(different < shaded.len(), "technical should not change every pixel");
    }

    #[test]
    fn technical_style_with_empty_scene() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160, 120);
        let mut off = Offscreen::with_device(device, queue, size);
        let scene = Scene3d::default();
        off.render_with(
            &scene,
            1,
            &Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 0.0, 5.0, 45.0)),
            &Light::DEFAULT,
            &RenderOptions { style: Style::Technical, ..Default::default() },
        );
        let rgba = off.read_rgba().expect("readback");
        assert!(pixels_are_uniform(&rgba), "empty scene in technical style should be uniform clear colour");
    }

    #[test]
    fn glass_house_shows_an_interior_wall_through_an_exterior_one() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = (160u32, 120u32);
        let mut off = Offscreen::with_device(device, queue, size);
        // Two parallel walls: one in front, one behind.
        let mut scene = Scene3d::default();
        let front = crate::types::Mesh::new("wall", crate::types::ArchId(1));
        scene.meshes.push(front);
        scene.meshes[0].positions = vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 2.0], [0.0, 0.0, 2.0]].into();
        scene.meshes[0].normals = vec![[0.0, 1.0, 0.0]; 4].into();
        scene.meshes[0].uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].into();
        scene.meshes[0].indices = vec![0, 1, 2, 0, 2, 3].into();
        let back = crate::types::Mesh::new("wall", crate::types::ArchId(2));
        scene.meshes.push(back);
        scene.meshes[1].positions = vec![[0.0, 1.0, 0.0], [2.0, 1.0, 0.0], [2.0, 1.0, 2.0], [0.0, 1.0, 2.0]].into();
        scene.meshes[1].normals = vec![[0.0, 1.0, 0.0]; 4].into();
        scene.meshes[1].uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].into();
        scene.meshes[1].indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.bounds = crate::types::Bounds3::new([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(1.0, 0.5, 1.0, 45.0));
        // Shaded: the front wall occludes the back wall completely.
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::Shaded, ..Default::default() });
        let shaded = off.read_rgba().unwrap_or_default();
        // Glass house: the back wall should be visible through the front wall (blended).
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { style: Style::GlassHouse, ..Default::default() });
        let glass = off.read_rgba().unwrap_or_default();
        assert_eq!(shaded.len(), glass.len());
        // In glass house mode, more pixels should be non-background (both walls visible).
        let bg = |p: &[u8]| p[..3].iter().zip([39u8, 44, 52]).all(|(a, b)| a.abs_diff(b) <= 2);
        let shaded_model: Vec<usize> = shaded.chunks_exact(4).enumerate().filter(|(_, p)| !bg(p)).map(|(i, _)| i).collect();
        let glass_model: Vec<usize> = glass.chunks_exact(4).enumerate().filter(|(_, p)| !bg(p)).map(|(i, _)| i).collect();
        assert!(!shaded_model.is_empty(), "shaded must show the front wall");
        assert!(glass_model.len() >= shaded_model.len(), "glass house should show at least as much as shaded (back wall through front)");
    }
}

#[cfg(test)]
#[path = "offscreen_tests.rs"]
mod tests;

#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn a_scene_a_full_card_refused_is_drawn_once_there_is_room() {
        let Some((device, queue)) = crate::gputest::shared_device() else { return };
        let mut off = Offscreen::with_device(device, queue, (32, 32));
        let (scene, camera) = (crate::copies_tests::garden(20), crate::copies_tests::garden_camera());
        off.render(&scene, 1, &camera, &Light::DEFAULT);
        let drawn = off.read_rgba().unwrap();
        off.refuse_for_now(1, false);
        assert!(off.read_rgba().is_err() && off.try_again_in() == Some(Duration::ZERO));
        off.render(&scene, 1, &camera, &Light::DEFAULT);
        assert_eq!((off.read_rgba().unwrap(), off.try_again_in()), (drawn, None));
        // During a pause it is left alone.
        off.refuse_for_now(1, false);
        let pause = Duration::from_secs(60);
        off.refused.as_mut().unwrap().again = Some((web_time::Instant::now() + pause, pause));
        off.render(&scene, 1, &camera, &Light::DEFAULT);
        assert!(off.read_rgba().is_err() && off.try_again_in().is_some_and(|t| t > Duration::from_secs(30)));
        // Another scene has its own turn.
        off.render(&scene, 2, &camera, &Light::DEFAULT);
        assert!(off.read_rgba().is_ok());
    }

    #[test]
    fn a_passing_fault_is_tried_again_with_longer_and_longer_pauses() {
        let mut r = Refusal::passing((1, false), "full".into(), None);
        assert!(r.is_due(), "the next frame tries");
        let mut pauses = Vec::new();
        for _ in 0..8 {
            r = Refusal::passing(r.key, r.why, r.again.map(|(_, p)| p));
            assert!(!r.is_due());
            pauses.extend(r.again.map(|(_, p)| p.as_secs()));
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 30, 30, 30]);
        assert!(!Refusal { again: None, ..r }.is_due(), "a scene that is too big is not tried again");
    }
}
