//! The drawing styles of the raster view: line drawing, vector, watercolor and duotone.
//!
//! The model is drawn as ever, then a pass over the finished images makes the picture
//! (`shaders/drawing.wgsl`). The images are the shaded picture and, from a pass of their own
//! (`shaders/drawing_geometry.wgsl`), the colour of the materials and one number pair per pixel that
//! says how far the surface is, how it faces and what it is. They are layers of arrays: the same view
//! moved by a quarter of a pixel each time, so a line is smooth although no layer is larger than the
//! picture (a WebGL2 texture may have no more than 2048 pixels a side). No compute, no storage buffers.

use crate::camera::Camera;
use crate::lawn::COLOURS;
use crate::light::Light;
use crate::lit::LitFrame;
use crate::offscreen::{Offscreen, Ready, RenderOptions, Shots, Style, Targets};
use crate::pipeline::{COLOR_FORMAT, DEPTH_FORMAT, place_layout, vertex_layout};
use crate::types::{Mesh, Scene3d};

/// Where the surfaces are: distance bits and packed normal, look and marks.
const PLACE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;
/// The images a drawing makes for itself.
const NOTE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The two colours of a duotone picture, sRGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inks {
    /// What the darkest parts are printed in.
    pub dark: [u8; 3],
    /// What the lightest parts are.
    pub paper: [u8; 3],
}

impl Inks {
    pub fn new(dark: [u8; 3], paper: [u8; 3]) -> Self {
        Inks { dark, paper }
    }
}

impl Default for Inks {
    /// Deep blue on warm paper.
    fn default() -> Self {
        Inks { dark: [0x18, 0x2a, 0x4a], paper: [0xf7, 0xef, 0xdf] }
    }
}

impl Style {
    /// Whether the picture is made from the drawn model by a pass of its own, on paper.
    pub fn is_drawing(self) -> bool {
        matches!(self, Style::LineDrawing | Style::Vector | Style::Watercolor | Style::Duotone)
    }

    /// How many shaded pictures a drawing starts from, across a pixel; 0 for none.
    fn shaded_grid(self) -> u32 {
        match self {
            Style::Duotone => 2,
            Style::Watercolor => 1,
            _ => 0,
        }
    }

    /// The ink of the lines and the paper of a drawing.
    fn inks(self, chosen: Inks) -> Inks {
        match self {
            Style::Duotone => chosen,
            Style::Watercolor => Inks { dark: [0x3a, 0x36, 0x38], paper: [0xfc, 0xf9, 0xf3] },
            _ => Inks { dark: [0x20, 0x24, 0x2e], paper: [0xff, 0xff, 0xff] },
        }
    }
}

/// Fine pixels across a pixel.
const GRID: u32 = 2;

/// How far each view of a drawing is moved, in shares of the clip space, for a `size` picture.
pub(crate) fn moved(size: (u32, u32), grid: u32) -> Vec<[f32; 2]> {
    let n = grid.max(1);
    let at = |i: u32, side: u32| ((f64::from(i) + 0.5) / f64::from(n) - 0.5) * 2.0 / f64::from(side.max(1));
    // A view moved to the left shows in a pixel what lay to its right.
    (0..n * n).map(|k| [-at(k % n, size.0) as f32, at(k / n, size.1) as f32]).collect()
}

/// `vp` (column-major) with the picture moved by `by`.
pub(crate) fn moved_view(vp: [[f32; 4]; 4], by: [f32; 2]) -> [[f32; 4]; 4] {
    vp.map(|c| [c[0] + by[0] * c[3], c[1] + by[1] * c[3], c[2], c[3]])
}

fn texture(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, size: (u32, u32), layers: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

/// All layers of an array.
fn whole(t: &wgpu::Texture) -> wgpu::TextureView {
    t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
}

/// One layer of an array, to draw on.
fn layer(t: &wgpu::Texture, i: u32) -> wgpu::TextureView {
    t.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2),
        base_array_layer: i,
        array_layer_count: Some(1),
        ..Default::default()
    })
}

/// The images of the scene a drawing is made from.
struct Views {
    size: (u32, u32),
    /// Layers of the shaded picture.
    shades: u32,
    /// One target for each shaded layer.
    shaded: Vec<Targets>,
    paint: Vec<wgpu::TextureView>,
    place: Vec<wgpu::TextureView>,
    /// The three arrays, to read.
    read: [wgpu::TextureView; 3],
}

impl Views {
    fn new(device: &wgpu::Device, size: (u32, u32), shades: u32) -> Self {
        // An array of one layer is no array to WebGL2.
        let shaded = texture(device, "render3d drawing shaded", COLOR_FORMAT, size, shades.max(2));
        let paint = texture(device, "render3d drawing paint", COLOR_FORMAT, size, GRID * GRID);
        let place = texture(device, "render3d drawing geometry", PLACE_FORMAT, size, GRID * GRID);
        let depth = texture(device, "render3d drawing depth", DEPTH_FORMAT, size, 1).create_view(&Default::default());
        Views {
            size,
            shades,
            shaded: (0..shades.max(1)).map(|i| Targets::over(size, &shaded, layer(&shaded, i), &depth)).collect(),
            paint: (0..GRID * GRID).map(|i| layer(&paint, i)).collect(),
            place: (0..GRID * GRID).map(|i| layer(&place, i)).collect(),
            read: [whole(&shaded), whole(&paint), whole(&place)],
        }
    }

    /// Views of `size` with `shades` shaded layers: the ones there were when they fit.
    fn keep(was: Option<Self>, device: &wgpu::Device, size: (u32, u32), shades: u32) -> Self {
        was.filter(|v| v.size == size && v.shades == shades).unwrap_or_else(|| Views::new(device, size, shades))
    }
}

/// The images made on the way to the picture.
struct Notes {
    size: (u32, u32),
    /// `wash` has the size of the picture.
    washes: bool,
    ink: wgpu::TextureView,
    trace: wgpu::TextureView,
    busy: wgpu::TextureView,
    wash: [wgpu::TextureView; 2],
    /// One pixel: how light the shaded picture is and how much that varies.
    meter: wgpu::TextureView,
    /// What `fs_mow` makes, then what `fs_turf` does; `None` without a lawn.
    lawn: Option<[wgpu::TextureView; 3]>,
}

impl Notes {
    fn new(device: &wgpu::Device, size: (u32, u32), washes: bool) -> Self {
        let flat = |label: &str, format, size| texture(device, label, format, size, 1).create_view(&Default::default());
        let washed = if washes { size } else { (1, 1) };
        Notes {
            size,
            washes,
            ink: flat("render3d drawing ink", NOTE_FORMAT, size),
            trace: flat("render3d drawing trace", NOTE_FORMAT, size),
            busy: flat("render3d drawing busy", NOTE_FORMAT, (size.0.div_ceil(8), size.1.div_ceil(8))),
            wash: [0, 1].map(|_| flat("render3d drawing wash", COLOR_FORMAT, washed)),
            meter: flat("render3d drawing meter", NOTE_FORMAT, (1, 1)),
            lawn: None,
        }
    }

    /// Have, or not, the images of a lawn.
    fn with_lawn(&mut self, device: &wgpu::Device, lawn: bool) {
        let flat = |format, size| texture(device, "render3d drawing lawn", format, size, 1).create_view(&Default::default());
        let made = || [flat(NOTE_FORMAT, self.size), flat(NOTE_FORMAT, self.size), flat(COLOR_FORMAT, (COLOURS as u32, 3))];
        self.lawn = lawn.then(|| self.lawn.take().unwrap_or_else(made));
    }
}

/// What a pass reads: every picture it does not name is a stand-in.
#[derive(Clone, Copy)]
struct Reads<'a> {
    views: &'a [wgpu::TextureView; 3],
    ink: &'a wgpu::TextureView,
    trace: &'a wgpu::TextureView,
    busy: &'a wgpu::TextureView,
    wash: &'a wgpu::TextureView,
    meter: &'a wgpu::TextureView,
    lawn: [&'a wgpu::TextureView; 3],
}

/// The pipelines and images of the drawing styles, made on the first frame that needs them.
pub(crate) struct Drawing {
    opaque: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    sod: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    gather: wgpu::RenderPipeline,
    ink: wgpu::RenderPipeline,
    trace: wgpu::RenderPipeline,
    busy: wgpu::RenderPipeline,
    wash: wgpu::RenderPipeline,
    spread: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    vector: wgpu::RenderPipeline,
    watercolor: wgpu::RenderPipeline,
    duotone: wgpu::RenderPipeline,
    meter: wgpu::RenderPipeline,
    mow: wgpu::RenderPipeline,
    turf: wgpu::RenderPipeline,
    /// Group 2 of a frame that has no lit one.
    unlit: LitFrame,
    /// A picture of one pixel for what a pass does not read.
    nothing: wgpu::TextureView,
    nothing_yet: [wgpu::TextureView; 3],
    views: Option<Views>,
    gathered: Option<Views>,
    notes: Option<Notes>,
    leaves: Leaves,
}

/// What marks the draw of leaves, and that of the grass of a lawn (`own_paint` in
/// `shaders/drawing_geometry.wgsl`): the number of the lawn's colour is added to it.
const LEAF: u32 = 256;
pub(crate) const LAWN: u32 = 1024;

/// Which parts of the placed symbols are leaves, each looked at once, and which of those are a lawn.
#[derive(Default)]
struct Leaves {
    parts: std::collections::BTreeMap<String, Vec<Option<bool>>>,
    lawns: crate::lawn::Lawns,
    /// The scene the rest is for.
    key: Option<u64>,
    /// 0, `LEAF` or `LAWN` and a colour for every mesh that has a draw.
    marks: Vec<u32>,
    /// The colours of the lawns.
    colours: Vec<[f32; 3]>,
    /// The sod of the lawns, its corners and the first draw that is grass of one.
    sod: Option<(wgpu::Buffer, u32, usize)>,
}

impl Leaves {
    /// Mark the meshes of `scene`.
    fn of(&mut self, device: &wgpu::Device, scene: &Scene3d, scene_key: u64) {
        use crate::faults::Filled;
        if self.key == Some(scene_key) {
            return;
        }
        let meshes = crate::offscreen::drawn_meshes(scene);
        let leaves: Vec<bool> = meshes.iter().map(|m| self.is_leaves(m)).collect();
        let found = self.lawns.of(&meshes, &leaves, |material| flat_colour(scene, material));
        let mark = |(leaf, lawn): (bool, Option<u8>)| lawn.map_or(u32::from(leaf) * LEAF, |colour| LAWN + u32::from(colour));
        self.sod = found.grass.iter().position(|g| g.is_some()).filter(|_| !found.sod.is_empty()).map(|like| {
            let buffer = device.filled(&wgpu::util::BufferInitDescriptor {
                label: Some("render3d drawing sod"),
                contents: bytemuck::cast_slice(&found.sod),
                usage: wgpu::BufferUsages::VERTEX,
            });
            (buffer, found.sod.len() as u32, like)
        });
        self.marks = leaves.into_iter().zip(found.grass).map(mark).collect();
        self.colours = found.colours;
        self.key = Some(scene_key);
    }

    fn has_lawn(&self) -> bool {
        !self.colours.is_empty()
    }

    /// Only a placed symbol can be leaves: nothing the program makes itself is a heap of loose sheets.
    fn is_leaves(&mut self, mesh: &Mesh) -> bool {
        let Some(copy) = &mesh.copy_of else { return false };
        if !self.parts.contains_key(&copy.placed.symbol) {
            self.parts.insert(copy.placed.symbol.clone(), Vec::new());
        }
        let Some(parts) = self.parts.get_mut(&copy.placed.symbol) else { return false };
        let part = copy.part as usize;
        if parts.len() <= part {
            parts.resize(part + 1, None);
        }
        parts.get_mut(part).is_some_and(|p| *p.get_or_insert_with(|| many_loose_sheets(mesh, copy.placed.plant)))
    }
}

/// The colour a material has where its texture is blurred to one: what `own_paint` draws of it.
fn flat_colour(scene: &Scene3d, material: &str) -> [f32; 3] {
    let Some(def) = scene.materials.get(material) else { return crate::pipeline::material_albedo(material) };
    let (base, ..) = crate::pipeline::material_def_pbr(def);
    let mean = def.texture.as_deref().map(|key| {
        let [r, g, b, _] = def.mean_color;
        crate::textures::mean_of(scene, key).unwrap_or([r, g, b])
    });
    let mean = mean.unwrap_or([1.0; 3]);
    [0, 1, 2].map(|k| if mean[k].is_finite() { base[k] * mean[k] } else { base[k] })
}

/// Whether a mesh is many small sheets that hang together with nothing, as leaves and needles are: a
/// chair or a vase is a few closed or large pieces. A `plant` of the library needs fewer of them, for a
/// fern is a few long fronds; its trunk is one piece.
pub(crate) fn many_loose_sheets(mesh: &Mesh, plant: bool) -> bool {
    use std::collections::HashMap;
    // The least number of sheets, the least share of open sides and the most triangles of a sheet.
    let (least, open_share, most) = if plant { (5, 0.1, 150) } else { (40, 0.3, 40) };
    if mesh.indices.len() < 3 * least {
        return false;
    }
    // Corners in one place are one, whatever their texture coordinates.
    let mut corners: HashMap<[u32; 3], usize> = HashMap::new();
    let corner: Vec<usize> = mesh
        .positions
        .iter()
        .map(|p| {
            let next = corners.len();
            *corners.entry(p.map(|v| (v + 0.0).to_bits())).or_insert(next)
        })
        .collect();
    let mut leads: Vec<usize> = (0..corners.len()).collect();
    fn lead(leads: &mut [usize], mut i: usize) -> usize {
        while leads[i] != i {
            leads[i] = leads[leads[i]];
            i = leads[i];
        }
        i
    }
    let mut sides: HashMap<(usize, usize), u32> = HashMap::new();
    let mut used = vec![false; corners.len()];
    for t in mesh.indices.chunks_exact(3) {
        let at = |k: usize| t.get(k).and_then(|i| corner.get(*i as usize)).copied();
        let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) else { continue };
        for (p, q) in [(a, b), (b, c), (c, a)] {
            *sides.entry((p.min(q), p.max(q))).or_default() += 1;
            let (p, q) = (lead(&mut leads, p), lead(&mut leads, q));
            leads[p] = q;
            used[a] = true;
            used[b] = true;
            used[c] = true;
        }
    }
    let sheets = (0..leads.len()).filter(|i| used[*i] && leads[*i] == *i).count();
    let open = sides.values().filter(|n| **n == 1).count();
    sheets >= least && open as f64 >= open_share * sides.len() as f64 && mesh.indices.len() / 3 <= most * sheets
}

/// The composed source of the post passes: the lens function of `warp.wgsl`, then `drawing.wgsl`.
pub(crate) fn source() -> Option<String> {
    let (_, lens) = crate::warp::SHADER.split_once("fn frame_to_dir")?;
    let (lens, _) = lens.split_once("@fragment")?;
    Some(format!("{}\nfn frame_to_dir{lens}", include_str!("shaders/drawing.wgsl")))
}

/// The composed source of the geometry pass: the lit shader and `drawing_geometry.wgsl`.
pub(crate) fn geometry_source() -> Option<String> {
    Some(format!("{}\n{}", crate::lit::lit_shader_source()?, include_str!("shaders/drawing_geometry.wgsl")))
}

fn read_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let image = |binding: u32, view_dimension, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false },
        count: None,
    };
    let (flat, array) = (wgpu::TextureViewDimension::D2, wgpu::TextureViewDimension::D2Array);
    let colour = wgpu::TextureSampleType::Float { filterable: true };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("render3d drawing"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZero::new(UNIFORM_WORDS as u64 * 4),
                },
                count: None,
            },
            image(1, array, colour),
            image(2, array, colour),
            image(3, array, wgpu::TextureSampleType::Uint),
            image(4, flat, colour),
            image(5, flat, colour),
            image(6, flat, colour),
            image(7, flat, colour),
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            image(9, flat, colour),
            image(10, flat, colour),
            image(11, flat, colour),
            image(12, flat, colour),
        ],
    })
}

/// Group 2 for a frame without lights: the sun is up and casts nothing.
fn unlit_frame(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> LitFrame {
    let atlas = whole(&texture(device, "render3d drawing no lights", DEPTH_FORMAT, (1, 1), 2));
    let params = crate::lit::LitParams::default();
    let uniform = crate::lit::frame_uniform(None, &params, 1);
    LitFrame::new(
        device,
        layout,
        &uniform,
        None,
        &crate::lights::pack_lights(&[], &[], &[]),
        &atlas,
        &params,
        &Default::default(),
        None,
        None,
        (0, 0),
    )
}

fn plain(format: wgpu::TextureFormat) -> Option<wgpu::ColorTargetState> {
    Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })
}

/// A corner of a sod: where it is and the number of its colour.
const SOD_CORNER: wgpu::VertexBufferLayout<'static> =
    wgpu::VertexBufferLayout { attributes: &wgpu::vertex_attr_array![0 => Float32x4], array_stride: 16, step_mode: wgpu::VertexStepMode::Vertex };

/// A pipeline that draws the scene into the paint and the geometry, by its fragment function: `fs_geometry`
/// the meshes into both, `fs_sod` the sods of the lawns into the geometry, `fs_glass` a tint over the paint of
/// what is behind a pane. The last two are passes with that one target.
fn geometry_pipeline(device: &wgpu::Device, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule, entry: &str) -> wgpu::RenderPipeline {
    let (glass, sod) = (entry == "fs_glass", entry == "fs_sod");
    // The alpha of the paint is how much of it the panes let through.
    let less = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    let over = wgpu::BlendState { color: wgpu::BlendState::ALPHA_BLENDING.color, alpha: less };
    let tinted = wgpu::ColorTargetState { format: COLOR_FORMAT, blend: Some(over), write_mask: wgpu::ColorWrites::ALL };
    let targets = match (glass, sod) {
        (true, _) => vec![Some(tinted)],
        (_, true) => vec![plain(PLACE_FORMAT)],
        _ => vec![plain(COLOR_FORMAT), plain(PLACE_FORMAT)],
    };
    let meshes = [Some(vertex_layout()), Some(place_layout())];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("render3d drawing geometry"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(if sod { "vs_sod" } else { "vs" }),
            compilation_options: Default::default(),
            buffers: if sod { &[Some(SOD_CORNER)] } else { &meshes },
        },
        fragment: Some(wgpu::FragmentState { module, entry_point: Some(entry), compilation_options: Default::default(), targets: &targets }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(!glass),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: crate::pipeline::FILL_DEPTH_BIAS,
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl Drawing {
    /// Build the pipelines; `None` when a shader cannot be made.
    fn new(device: &wgpu::Device, gpu: &crate::pipeline::GpuPipeline, lit: &wgpu::BindGroupLayout) -> Option<Self> {
        let scene = crate::shader_registry::module(device, "drawing-geometry")?;
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("render3d drawing geometry"),
            bind_group_layouts: &[Some(&gpu.bgl), Some(&gpu.pbr_bgl), Some(lit), Some(&gpu.tex_bgl)],
            immediate_size: 0,
        });
        let module = crate::shader_registry::module(device, "drawing")?;
        let layout = read_layout(device);
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("render3d drawing"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let post = |entry: &str, targets: &[Option<wgpu::ColorTargetState>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("render3d drawing"),
                layout: Some(&post_layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(entry), targets, compilation_options: Default::default() }),
                multiview_mask: None,
                cache: None,
            })
        };
        let picture = |entry: &str| post(entry, &[plain(COLOR_FORMAT)]);
        let note = |entry: &str| post(entry, &[plain(NOTE_FORMAT)]);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("render3d drawing"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let empty = |format| whole(&texture(device, "render3d drawing nothing", format, (1, 1), 2));
        Some(Drawing {
            opaque: geometry_pipeline(device, &scene_layout, &scene, "fs_geometry"),
            glass: geometry_pipeline(device, &scene_layout, &scene, "fs_glass"),
            sod: geometry_pipeline(device, &scene_layout, &scene, "fs_sod"),
            gather: post("fs_gather", &[plain(COLOR_FORMAT), plain(COLOR_FORMAT), plain(PLACE_FORMAT)]),
            ink: note("fs_ink"),
            trace: note("fs_trace"),
            busy: note("fs_busy"),
            wash: picture("fs_wash"),
            spread: picture("fs_spread"),
            line: picture("fs_line"),
            vector: picture("fs_vector"),
            watercolor: picture("fs_watercolor"),
            duotone: picture("fs_duotone"),
            meter: note("fs_meter"),
            mow: post("fs_mow", &[plain(NOTE_FORMAT), plain(NOTE_FORMAT)]),
            turf: picture("fs_turf"),
            unlit: unlit_frame(device, lit),
            nothing: texture(device, "render3d drawing nothing", NOTE_FORMAT, (1, 1), 1).create_view(&Default::default()),
            nothing_yet: [empty(COLOR_FORMAT), empty(COLOR_FORMAT), empty(PLACE_FORMAT)],
            layout,
            sampler,
            views: None,
            gathered: None,
            notes: None,
            leaves: Leaves::default(),
        })
    }

    /// Give the memory of the images back: another style is drawn now.
    pub(crate) fn rest(&mut self) {
        (self.views, self.gathered, self.notes) = (None, None, None);
    }

    /// What a pass that reads only the scene's images `views` reads.
    fn only<'a>(&'a self, views: &'a [wgpu::TextureView; 3]) -> Reads<'a> {
        Reads {
            views,
            ink: &self.nothing,
            trace: &self.nothing,
            busy: &self.nothing,
            wash: &self.nothing,
            meter: &self.nothing,
            lawn: [&self.nothing; 3],
        }
    }

    fn bind(&self, device: &wgpu::Device, uniform: &wgpu::Buffer, reads: &Reads) -> wgpu::BindGroup {
        let images = [&reads.views[0], &reads.views[1], &reads.views[2], reads.ink, reads.trace, reads.busy, reads.wash];
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }];
        entries.extend(images.iter().zip(1..).map(|(v, binding)| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }));
        entries.push(wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(&self.sampler) });
        for (view, binding) in [reads.meter, reads.lawn[0], reads.lawn[1], reads.lawn[2]].into_iter().zip(9..) {
            entries.push(wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) });
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("render3d drawing"), layout: &self.layout, entries: &entries })
    }

    /// Everything from the scene's images `views` to the picture on `out`.
    fn finish(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, job: &Job, views: &Views, out: &wgpu::TextureView) {
        let Some(notes) = &self.notes else { return };
        let uniform = job.uniform(device, 0);
        let mut run = |pipeline: &wgpu::RenderPipeline, reads: &Reads, to: &[&wgpu::TextureView]| {
            full_pass(encoder, pipeline, &self.bind(device, &uniform, reads), to);
        };
        // Without a lawn the stand-ins say that there is none.
        let mut scene = self.only(&views.read);
        if let Some([mown, which, turf]) = &notes.lawn {
            run(&self.turf, &scene, &[turf]);
            scene.lawn[2] = turf;
            run(&self.mow, &scene, &[mown, which]);
            scene.lawn = [mown, which, turf];
        }
        run(&self.ink, &scene, &[&notes.ink]);
        let inked = Reads { ink: &notes.ink, ..self.only(&self.nothing_yet) };
        run(&self.busy, &inked, &[&notes.busy]);
        run(&self.trace, &inked, &[&notes.trace]);
        let mut all = Reads { ink: &notes.ink, trace: &notes.trace, busy: &notes.busy, meter: &notes.meter, ..scene };
        if job.style.shaded_grid() > 0 {
            run(&self.meter, &scene, &[&notes.meter]);
        }
        let last = match job.style {
            Style::Vector => &self.vector,
            Style::Duotone => &self.duotone,
            Style::Watercolor => {
                run(&self.wash, &scene, &[&notes.wash[0]]);
                run(&self.spread, &Reads { wash: &notes.wash[0], ..self.only(&views.read) }, &[&notes.wash[1]]);
                run(&self.spread, &Reads { wash: &notes.wash[1], ..self.only(&views.read) }, &[&notes.wash[0]]);
                all.wash = &notes.wash[0];
                &self.watercolor
            }
            _ => &self.line,
        };
        run(last, &all, &[out]);
    }
}

/// One triangle over all of `to`.
fn full_pass(encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup, to: &[&wgpu::TextureView]) {
    let attachments: Vec<_> = to
        .iter()
        .map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })
        })
        .collect();
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("render3d drawing"),
        color_attachments: &attachments,
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

/// `f32`s of the uniform block of `drawing.wgsl`.
const UNIFORM_WORDS: usize = 36 + 4 * COLOURS;

/// What the post passes are told about the frame.
struct Job {
    style: Style,
    size: (u32, u32),
    /// tan_h and tan_v of the picture and tan_v of the frame the scene was drawn in.
    tans: (f64, f64, f64),
    lens: crate::lens::LensOptions,
    /// Distances between which lines grow faint.
    reach: (f32, f32),
    /// Something is drawn behind the model.
    behind: bool,
    sun: [f32; 4],
    sky: [f32; 4],
    /// Its last number is the sine of the view's rise.
    ground: [f32; 4],
    inks: Inks,
    /// The colours of the lawns, linear.
    lawns: [[f32; 4]; COLOURS],
}

impl Job {
    fn uniform(&self, device: &wgpu::Device, layer: u32) -> wgpu::Buffer {
        use crate::faults::Filled;
        let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let ink = |c: [u8; 3]| [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, 1.0];
        let shades = self.style.shaded_grid().max(1) as f32;
        let fine = 2.0 * self.tans.1 / (f64::from(self.size.1) * f64::from(GRID));
        let mut words = vec![
            [self.tans.0 as f32, self.tans.1 as f32, self.tans.2 as f32, finite(self.lens.shift)],
            [if self.lens.panini { 1.0 } else { 0.0 }, finite(self.lens.compression), w, h],
            [GRID as f32, shades, unit(self.size), layer as f32],
            [fine as f32, self.reach.0, self.reach.1, if self.behind { 1.0 } else { 0.0 }],
            self.sun,
            self.sky,
            self.ground,
            ink(self.inks.dark),
            ink(self.inks.paper),
        ];
        words.extend(self.lawns);
        device.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("render3d drawing"),
            contents: bytemuck::cast_slice(&words),
            usage: wgpu::BufferUsages::UNIFORM,
        })
    }
}

/// Pixels to the unit widths and patterns are measured in: a picture twice the size has lines twice as
/// wide, and a small one keeps lines that can be seen.
fn unit(size: (u32, u32)) -> f32 {
    (size.0.min(size.1) as f32 / 900.0).clamp(0.6, 9.0)
}

/// The distances from `eye` between which the lines of the scene grow faint.
fn reach(scene: &Scene3d, eye: [f64; 3]) -> (f32, f32) {
    let (a, b) = (scene.bounds.min, scene.bounds.max);
    let (mut to_box, mut diagonal) = (0.0, 0.0);
    for k in 0..3 {
        to_box += (a[k] - eye[k]).max(eye[k] - b[k]).max(0.0).powi(2);
        diagonal += (b[k] - a[k]).powi(2);
    }
    let near = f64::max(to_box.sqrt(), 0.12 * diagonal.sqrt());
    let near = if near.is_finite() { near.clamp(3.0, 1.0e6) } else { 3.0 };
    (near as f32 * 1.3, near as f32 * 8.0)
}

/// The flat sky and ground of the vector style, sRGB 0..=1; the sky's last number is the slope of a view
/// that meets the horizon. `camera` is the one the scene is drawn with, before a lens bends the picture.
fn flat_background(scene: &Scene3d, opts: &RenderOptions, camera: &Camera, behind: bool, night: bool) -> [[f32; 4]; 2] {
    use cadcraft_doc::arch::Backdrop;
    // Every view goes above it.
    let below = -1.0e9;
    let srgb = |c: [u8; 3], w: f32| [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, w];
    let (day, dark) = ([0xc9, 0xe0, 0xee], [0x2b, 0x36, 0x55]);
    let sky = if night { dark } else { day };
    if !behind {
        return [srgb([255; 3], below); 2];
    }
    if opts.sky_and_ground {
        let pitch = crate::camera::forward(camera).z.clamp(-1.0, 1.0).asin().to_degrees();
        let row = crate::backdrop::sky_horizon(pitch, camera.fov_deg());
        let slope = (1.0 - 2.0 * row) * (camera.fov_deg().to_radians() * 0.5).tan();
        return [srgb(sky, slope as f32), srgb([0xdc, 0xd9, 0xd1], 0.0)];
    }
    match &scene.backdrop {
        Some(Backdrop::Colour { colour }) => [srgb(*colour, below); 2],
        _ => [srgb(sky, below); 2],
    }
}

impl Offscreen {
    /// Record the paint and the geometry of view `i` of a prepared frame.
    fn draw_geometry(&self, encoder: &mut wgpu::CommandEncoder, drawing: &Drawing, views: &Views, lit: Option<&LitFrame>, ready: &Ready, i: usize) {
        let (Some(paint), Some(place), Some(depth)) = (views.paint.get(i), views.place.get(i), views.shaded.first()) else { return };
        let group = &lit.unwrap_or(&drawing.unlit).bind_group;
        let (clear, keep) = (wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), wgpu::LoadOp::Load);
        let mut draw =
            |to: &[(&wgpu::TextureView, wgpu::LoadOp<wgpu::Color>)], far: wgpu::LoadOp<f32>, record: &dyn Fn(&mut wgpu::RenderPass<'_>)| {
                let attachments: Vec<_> = to
                    .iter()
                    .map(|(view, load)| {
                        let ops = wgpu::Operations { load: *load, store: wgpu::StoreOp::Store };
                        Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops })
                    })
                    .collect();
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("render3d drawing geometry"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth.depth_view,
                        depth_ops: Some(wgpu::Operations { load: far, store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                record(&mut pass);
            };
        draw(&[(paint, clear), (place, clear)], wgpu::LoadOp::Clear(1.0), &|pass| {
            self.draw_with(pass, i, &[(&drawing.opaque, &ready.order.opaque)], Some(group));
        });
        if let Some((sod, corners, like)) = &drawing.leaves.sod {
            draw(&[(place, keep)], wgpu::LoadOp::Load, &|pass| self.draw_sod(pass, i, &drawing.sod, group, (sod, *corners, *like)));
        }
        if !ready.order.blended.is_empty() {
            draw(&[(paint, keep)], wgpu::LoadOp::Load, &|pass| {
                self.draw_with(pass, i, &[(&drawing.glass, &ready.order.blended)], Some(group));
            });
        }
    }

    /// Draw `scene` in a drawing style into the colour target. Without the pipelines of the drawings
    /// (their shaders cannot be made) it is the shaded picture.
    pub(crate) fn encode_drawing(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene3d,
        scene_key: u64,
        camera: &Camera,
        light: &Light,
        opts: &RenderOptions,
    ) {
        let shaded = RenderOptions { style: Style::Shaded, ..*opts };
        if self.lit_pipelines.is_none() {
            self.lit_pipelines = crate::lit::LitPipelines::new(&self.device, &self.gpu);
        }
        if self.drawing.is_none() {
            self.drawing = self.lit_pipelines.as_ref().and_then(|lit| Drawing::new(&self.device, &self.gpu, &lit.layout));
        }
        let Some(mut drawing) = self.drawing.take() else {
            return self.encode_with(encoder, scene, scene_key, camera, light, &shaded);
        };
        let size = self.size();
        let lens = opts.lit.map(|f| f.lighting.lens).filter(|l| l.warps());
        let bent = lens.as_ref().and_then(|l| self.source_frame(camera, l));
        let tan_v = (camera.fov_deg().to_radians() * 0.5).tan();
        let tan_h = tan_v * f64::from(size.0) / f64::from(size.1);
        let (source, source_camera, tan_vs) = bent.as_ref().map_or((size, *camera, tan_v), |b| (b.size, b.camera, b.tans.2));
        let shades = opts.style.shaded_grid().pow(2);
        let mut views = Views::keep(drawing.views.take(), &self.device, source, shades);

        drawing.leaves.of(&self.device, scene, scene_key);
        // The scene is drawn as if its images were the colour target.
        if let Some(first) = views.shaded.first_mut() {
            std::mem::swap(&mut self.targets, first);
        }
        let moves = moved(source, GRID);
        let washed = opts.style == Style::Watercolor;
        let ready = self.prepare_scene(scene, scene_key, &source_camera, light, &shaded, Some(&Shots::new(&moves, washed, &drawing.leaves.marks)));
        if let Some(first) = views.shaded.first_mut() {
            std::mem::swap(&mut self.targets, first);
        }
        let Some(ready) = ready else {
            // No scene (`problem` says why): the last picture does not stand for this one.
            drop(self.targets.clearing_pass(encoder));
            drawing.views = Some(views);
            self.drawing = Some(drawing);
            return;
        };
        for (i, target) in views.shaded.iter().take(shades as usize).enumerate() {
            // One shaded picture is taken through the middle of the pixel, the last view.
            let view = if shades == 1 { moves.len() } else { i };
            self.draw_scene(encoder, target, &shaded, &ready, view);
        }
        for i in 0..moves.len() {
            self.draw_geometry(encoder, &drawing, &views, opts.lit, &ready, i);
        }

        let lighting = opts.lit.map(|f| &f.lighting);
        let sun = lighting.map_or(Some(*light), |l| l.sun);
        let toward = sun.unwrap_or(Light::DEFAULT).normalized().dir;
        let eye = camera.eye();
        let [sky, mut ground] = flat_background(scene, opts, &source_camera, ready.with_backdrop, sun.is_none());
        ground[3] = crate::camera::forward(&source_camera).z as f32;
        let job = Job {
            style: opts.style,
            size,
            tans: (tan_h, tan_v, tan_vs),
            lens: lens.filter(|_| bent.is_some()).unwrap_or_default(),
            reach: reach(scene, [eye.x, eye.y, eye.z]),
            behind: ready.with_backdrop,
            sun: [toward[0], toward[1], toward[2], if sun.is_some() { 1.0 } else { 0.0 }],
            sky,
            ground,
            lawns: std::array::from_fn(|k| drawing.leaves.colours.get(k).map_or([0.0; 4], |c| [c[0], c[1], c[2], 1.0])),
            inks: opts.style.inks(opts.inks),
        };
        if drawing.notes.as_ref().is_none_or(|n| n.size != size || (washed && !n.washes)) {
            drawing.notes = Some(Notes::new(&self.device, size, washed));
        }
        let has_lawn = drawing.leaves.has_lawn();
        if let Some(notes) = &mut drawing.notes {
            notes.with_lawn(&self.device, has_lawn);
        }
        if bent.is_some() {
            let gathered = Views::keep(drawing.gathered.take(), &self.device, size, GRID * GRID);
            for i in 0..moves.len() {
                let group = drawing.bind(&self.device, &job.uniform(&self.device, i as u32), &drawing.only(&views.read));
                let to = [&gathered.shaded[i].color_view, &gathered.paint[i], &gathered.place[i]];
                full_pass(encoder, &drawing.gather, &group, &to);
            }
            drawing.finish(&self.device, encoder, &job, &gathered, &self.targets.color_view);
            drawing.gathered = Some(gathered);
        } else {
            drawing.finish(&self.device, encoder, &job, &views, &self.targets.color_view);
            drawing.gathered = None;
        }
        drawing.views = Some(views);
        self.drawing = Some(drawing);
    }
}
