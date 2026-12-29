//! Feature-edge lines drawn over the mesh for shaded-edges and hidden-line. The edges come from
//! `arch3d::edges` (crease over 20° and boundary edges); nothing is detected in a shader.

use std::collections::HashMap;
use std::sync::Arc;

use crate::faults::Filled;
use cadcraft_arch3d::copies::{Copies, Place};
use cadcraft_arch3d::edges::{CREASE_DEG, EdgeKind, EdgeSet, FeatureEdge, edge_parts, edge_set, scene_edge_set, scene_feature_edges};
use cadcraft_arch3d::{Mesh, Scene3d};

use crate::pipeline::{COLOR_FORMAT, DEPTH_FORMAT, place_layout, valid_sample_count};

/// WGSL source of the line pipeline.
pub(crate) const SHADER: &str = include_str!("shaders/line.wgsl");

/// Edge colour of the shaded-edges and hidden-line styles (linear RGBA).
pub const EDGE_COLOR: [f32; 4] = [0.08, 0.08, 0.08, 1.0];

/// Uniform block of the line shader (WGSL `Line`): the view-projection matrix and an RGBA colour.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineUniform {
    /// Column-major view-projection matrix.
    pub view_proj: [[f32; 4]; 4],
    /// Line colour, linear RGBA.
    pub color: [f32; 4],
}

/// Byte size of [`LineUniform`].
pub const LINE_UNIFORM_SIZE: u64 = 80;

/// Line-list vertices (two per edge) of the scene's Boundary, Crease and NonManifold edges.
pub fn edge_lines(scene: &Scene3d) -> Vec<[f32; 3]> {
    let edges = scene_feature_edges(scene, CREASE_DEG);
    let mut out = Vec::with_capacity(edges.len().saturating_mul(2));
    for e in edges.iter().filter(|e| matches!(e.kind, EdgeKind::Boundary | EdgeKind::Crease | EdgeKind::NonManifold)) {
        for p in [e.a, e.b] {
            out.push([p[0] as f32, p[1] as f32, p[2] as f32]);
        }
    }
    out
}

/// Corners whose edges are found on several threads.
const MANY_CORNERS: usize = 60_000;

/// The two points of each edge.
fn line_points<'a>(edges: impl IntoIterator<Item = &'a FeatureEdge>) -> Vec<[f32; 3]> {
    edges.into_iter().flat_map(|e| [e.a, e.b]).map(|p| p.map(|v| v as f32)).collect()
}

/// Line-list vertices of an [`EdgeSet`]: its fixed edges plus the silhouettes seen along `view_dir`.
fn set_lines(set: &EdgeSet, view_dir: [f32; 3]) -> Vec<[f32; 3]> {
    line_points(set.fixed.iter().chain(&set.silhouettes(view_dir.map(f64::from))))
}

/// The silhouettes of `set` at `place`, seen along `view_dir`, as line-list vertices in the scene.
fn silhouettes_at(set: &EdgeSet, place: &Place, view_dir: [f32; 3]) -> Vec<[f32; 3]> {
    // Which side of a face looks along a direction is asked where the face was measured.
    let Some(back) = place.inverse() else { return Vec::new() };
    let mut seen = set.silhouettes(back.vector(view_dir.map(f64::from)));
    if *place != Place::IDENTITY {
        seen.iter_mut().for_each(|e| (e.a, e.b) = (place.point(e.a), place.point(e.b)));
    }
    line_points(&seen)
}

/// Line-list vertices including silhouette edges for the given view direction.
pub fn edge_lines_with_view(scene: &Scene3d, view_dir: [f32; 3]) -> Vec<[f32; 3]> {
    set_lines(&scene_edge_set(scene, CREASE_DEG), view_dir)
}

/// The edges of some meshes: the smooth ones, and the lines of the others on the card.
pub(crate) struct EdgeLines {
    set: EdgeSet,
    /// The points (two a line), in as many buffers as the device's largest one makes them.
    lines: Vec<(wgpu::Buffer, u32)>,
}

impl EdgeLines {
    pub fn of(device: &wgpu::Device, meshes: &[Mesh]) -> EdgeLines {
        EdgeLines::sent(device, edge_set(meshes, CREASE_DEG))
    }

    fn sent(device: &wgpu::Device, mut set: EdgeSet) -> EdgeLines {
        let lines = line_buffers(device, &line_points(&std::mem::take(&mut set.fixed)), device.limits().max_buffer_size);
        EdgeLines { set, lines }
    }
}

/// Meshes whose edges are to be found, by [`cadcraft_arch3d::edges::EdgePart::key`].
pub(crate) type ToFind = Vec<(u64, Vec<Mesh>)>;

/// Edges and where they are drawn.
struct EdgesAt {
    found: Arc<EdgeLines>,
    at: Vec<Place>,
    places: wgpu::Buffer,
}

impl EdgesAt {
    fn new(device: &wgpu::Device, found: Arc<EdgeLines>, at: Vec<Place>) -> Self {
        EdgesAt { found, places: places_buffer(device, &at), at }
    }
}

fn places_buffer(device: &wgpu::Device, places: &[Place]) -> wgpu::Buffer {
    let rows: Vec<_> = places.iter().map(Place::rows).collect();
    device.filled(&wgpu::util::BufferInitDescriptor {
        label: Some("render3d edge places"),
        contents: bytemuck::cast_slice(&rows),
        usage: wgpu::BufferUsages::VERTEX,
    })
}

fn draw_lines(pass: &mut wgpu::RenderPass<'_>, lines: &[(wgpu::Buffer, u32)], places: &wgpu::Buffer, count: u32) {
    pass.set_vertex_buffer(1, places.slice(..));
    for (buffer, points) in lines {
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..*points, 0..count);
    }
}

/// Silhouettes: the view direction they were found for, their lines, and the one place they are drawn at.
type Silhouettes = ([f32; 3], Vec<(wgpu::Buffer, u32)>, wgpu::Buffer);

/// `lines` (two points a line) in vertex buffers of at most `most` bytes, each with its point count.
fn line_buffers(device: &wgpu::Device, lines: &[[f32; 3]], most: u64) -> Vec<(wgpu::Buffer, u32)> {
    // 24 bytes a line; a count of points fits 32 bits.
    let points = 2 * usize::try_from((most / 24).clamp(1, u64::from(u32::MAX / 2))).unwrap_or(1);
    let buffer = |part: &[[f32; 3]]| {
        let made = device.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("render3d edge vertices"),
            contents: bytemuck::cast_slice(part),
            usage: wgpu::BufferUsages::VERTEX,
        });
        (made, part.len() as u32)
    };
    lines.chunks(points).map(buffer).collect()
}

/// The line pipeline and its resident vertex buffers.
pub struct EdgePass {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// The edges found so far, for the scenes to come: most of a scene is in the next one too.
    known: HashMap<u64, Arc<EdgeLines>>,
    /// The scene key, and the edges of its scene, or those that are found.
    resident: Option<(u64, Vec<EdgesAt>)>,
    /// The meshes of the resident scene whose edges are not found.
    missing: Vec<u64>,
    /// Counts the times all that was missing had arrived.
    version: u64,
    /// `None` when none are drawn.
    silhouettes: Option<Silhouettes>,
}

impl EdgePass {
    /// Build the pipeline for a target of `sample_count` samples (1 or 4; anything else is 1);
    /// `None` when the line shader cannot be made.
    pub fn new(device: &wgpu::Device, sample_count: u32) -> Option<Self> {
        let module = crate::shader_registry::module(device, "line")?;
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render3d line bind group layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZero::new(LINE_UNIFORM_SIZE),
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("render3d line pipeline layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let attrs = [wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 }];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("render3d line pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }),
                    Some(place_layout()),
                ],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::LineList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState { count: valid_sample_count(sample_count), mask: !0, alpha_to_coverage_enabled: false },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render3d line uniform"),
            size: LINE_UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d line uniform"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        Some(EdgePass { pipeline, uniform, bind_group, known: HashMap::new(), resident: None, missing: Vec::new(), version: 0, silhouettes: None })
    }

    /// Upload the edge lines of `scene` (its `copies` once) unless `scene_key` is already resident, with
    /// `silhouettes` those seen along `view_dir` unless they are, and write the uniform for this frame.
    /// A moving view only re-classifies the smooth edges. When meshes of more than `at_once` corners are new, their edges
    /// are left out: they are what comes back, to be found elsewhere and given to [`EdgePass::add`]. `None` for a scene that
    /// was resident.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (scene, copies): (&Scene3d, &Copies),
        scene_key: u64,
        view_proj: [[f32; 4]; 4],
        color: [f32; 4],
        view_dir: [f32; 3],
        silhouettes: bool,
        at_once: usize,
    ) -> Option<ToFind> {
        let mut later = None;
        if self.resident.as_ref().is_none_or(|(k, ..)| *k != scene_key) {
            later = Some(self.make_resident(device, (scene, copies), scene_key, at_once));
        }
        let near = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-4);
        if !silhouettes {
            self.silhouettes = None;
        } else if self.silhouettes.as_ref().is_none_or(|(d, ..)| !near(d, &view_dir)) {
            let parts = self.resident.iter().flat_map(|(_, parts)| parts);
            let seen: Vec<_> = parts.flat_map(|p| p.at.iter().flat_map(|at| silhouettes_at(&p.found.set, at, view_dir))).collect();
            let lines = line_buffers(device, &seen, device.limits().max_buffer_size);
            self.silhouettes = Some((view_dir, lines, places_buffer(device, &[Place::IDENTITY])));
        }
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&LineUniform { view_proj, color }));
        later
    }

    fn make_resident(&mut self, device: &wgpu::Device, (scene, copies): (&Scene3d, &Copies), scene_key: u64, at_once: usize) -> ToFind {
        let parts = edge_parts(scene, copies);
        let mut new: Vec<(u64, usize, &[Mesh])> =
            parts.iter().map(|p| (p.key(), p.corners(), p.meshes)).filter(|(key, ..)| !self.known.contains_key(key)).collect();
        new.sort_by_key(|(key, ..)| *key);
        new.dedup_by_key(|(key, ..)| *key);
        let corners = new.iter().map(|(_, n, _)| n).sum::<usize>();
        let mut later = Vec::new();
        if corners > at_once {
            later = new.iter().map(|(key, _, meshes)| (*key, meshes.to_vec())).collect();
        } else {
            let sets = cadcraft_arch3d::at_once::map(&new, corners > MANY_CORNERS, |(_, _, meshes)| edge_set(*meshes, CREASE_DEG));
            // Sent from this thread, which is the one that hears when the card refuses.
            self.known.extend(new.iter().zip(sets).map(|((key, ..), set)| (*key, Arc::new(EdgeLines::sent(device, set)))));
        }
        let mut before = std::mem::take(&mut self.known);
        let mut shown = Vec::new();
        for part in parts {
            let key = part.key();
            if let Some(found) = self.known.get(&key).cloned().or_else(|| before.remove(&key)) {
                self.known.insert(key, found.clone());
                shown.push(EdgesAt::new(device, found, part.places));
            }
        }
        self.missing = later.iter().map(|(key, _)| *key).collect();
        self.resident = Some((scene_key, shown));
        self.silhouettes = None;
        later
    }

    /// Take in edges that were found elsewhere. They show once all are there: a card takes long to draw the lines of many
    /// models, and would do so for every portion.
    pub(crate) fn add(&mut self, found: Vec<(u64, EdgeLines)>) {
        self.known.extend(found.into_iter().map(|(key, found)| (key, Arc::new(found))));
        if self.lacks() {
            self.missing.retain(|key| !self.known.contains_key(key));
            if !self.lacks() {
                self.resident = None;
                self.version += 1;
            }
        }
    }

    /// Whether the scene of the last [`EdgePass::prepare`] is drawn without some of its edges.
    pub(crate) fn lacks(&self) -> bool {
        !self.missing.is_empty()
    }

    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// Draw the resident lines into `pass` (which must match the sample count and depth format).
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, parts)) = &self.resident else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        parts.iter().for_each(|p| draw_lines(pass, &p.found.lines, &p.places, p.at.len() as u32));
        if let Some((_, lines, place)) = &self.silhouettes {
            draw_lines(pass, lines, place, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ArchId, Mesh};

    fn mesh_of(positions: Vec<[f32; 3]>, indices: Vec<u32>) -> Scene3d {
        let mut m = Mesh::new("m", ArchId(1));
        m.normals = vec![[0.0, 0.0, 1.0]; positions.len()].into();
        m.uvs = vec![[0.0, 0.0]; positions.len()].into();
        m.positions = positions.into();
        m.indices = indices.into();
        Scene3d { meshes: vec![m], ..Default::default() }
    }

    #[test]
    fn edge_lines_of_a_box_are_its_twelve_edges() {
        let p = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let idx = vec![0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7];
        assert_eq!(edge_lines(&mesh_of(p, idx)).len(), 24);
    }

    #[test]
    fn a_planar_quad_diagonal_is_not_an_edge_line() {
        let p = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let lines = edge_lines(&mesh_of(p, vec![0, 1, 2, 0, 2, 3]));
        assert_eq!(lines.len(), 8);
        for seg in lines.chunks(2) {
            let d = [(seg[0][0] - seg[1][0]).abs(), (seg[0][1] - seg[1][1]).abs()];
            assert!(d[0] < 1e-6 || d[1] < 1e-6, "diagonal segment {seg:?}");
        }
    }

    #[test]
    fn edge_lines_with_view_adds_only_silhouettes() {
        let mut m = Mesh::new("cyl", ArchId(1));
        let sides = 32usize;
        for k in 0..sides {
            let a = std::f64::consts::TAU * k as f64 / sides as f64;
            let (x, y) = (a.cos() as f32, a.sin() as f32);
            m.positions.push([x, y, 0.0]);
            m.positions.push([x, y, 1.0]);
        }
        for k in 0..sides {
            let (b0, t0) = (2 * k as u32, 2 * k as u32 + 1);
            let n = (k + 1) % sides;
            let (b1, t1) = (2 * n as u32, 2 * n as u32 + 1);
            m.indices.extend([b0, b1, t1, b0, t1, t0]);
        }
        m.normals = vec![[0.0, 0.0, 1.0]; m.positions.len()].into();
        m.uvs = vec![[0.0, 0.0]; m.positions.len()].into();
        let scene = Scene3d { meshes: vec![m], ..Default::default() };
        let base = edge_lines(&scene);
        let with = edge_lines_with_view(&scene, [0.0, 1.0, 0.0]);
        assert!(with.len() > base.len());
        assert_eq!(&with[..base.len()], &base[..]);
        for seg in with[base.len()..].chunks(2) {
            assert!((seg[0][0].abs() - 1.0).abs() < 0.02, "{seg:?}");
        }
        assert_eq!(edge_lines_with_view(&scene, [0.0, 0.0, 0.0]), base);
    }

    #[test]
    fn line_uniform_block_size_is_fixed() {
        assert_eq!(std::mem::size_of::<LineUniform>(), 80);
        assert_eq!(LINE_UNIFORM_SIZE, 80);
    }

    #[test]
    fn edge_lines_of_empty_scene_are_empty() {
        let scene = Scene3d::default();
        assert!(edge_lines(&scene).is_empty());
    }

    #[test]
    fn edge_lines_of_single_triangle_are_three_edges() {
        let p = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let lines = edge_lines(&mesh_of(p, vec![0, 1, 2]));
        assert_eq!(lines.len(), 6);
    }

    #[test]
    fn edge_lines_handle_nan_coordinates() {
        let p = vec![[f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let lines = edge_lines(&mesh_of(p, vec![0, 1, 2, 0, 2, 3]));
        // Should not crash; the number of edges depends on NaN handling in the weld step
        assert!(lines.len() % 2 == 0);
    }

    #[test]
    fn edge_lines_handle_huge_coordinates() {
        let big = 1e10_f32;
        let p = vec![[0.0, 0.0, 0.0], [big, 0.0, 0.0], [big, big, 0.0], [0.0, big, 0.0]];
        let lines = edge_lines(&mesh_of(p, vec![0, 1, 2, 0, 2, 3]));
        assert_eq!(lines.len(), 8);
    }

    #[test]
    fn edge_lines_of_two_disconnected_meshes() {
        let mut m1 = Mesh::new("m1", ArchId(1));
        m1.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m1.uvs = vec![[0.0, 0.0]; 3].into();
        m1.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        m1.indices = vec![0, 1, 2].into();

        let mut m2 = Mesh::new("m2", ArchId(2));
        m2.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m2.uvs = vec![[0.0, 0.0]; 3].into();
        m2.positions = vec![[10.0, 0.0, 0.0], [11.0, 0.0, 0.0], [10.0, 1.0, 0.0]].into();
        m2.indices = vec![0, 1, 2].into();

        let scene = Scene3d { meshes: vec![m1, m2], ..Default::default() };
        let lines = edge_lines(&scene);
        // Two triangles, each with 3 boundary edges = 6 edges = 12 vertices
        assert_eq!(lines.len(), 12);
    }

    #[test]
    fn edge_lines_of_degenerate_triangle() {
        // Collinear points form a degenerate triangle
        let p = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let lines = edge_lines(&mesh_of(p, vec![0, 1, 2]));
        // Should not crash; a degenerate triangle may produce 0 or 3 edges
        assert!(lines.len() % 2 == 0);
    }

    #[test]
    fn edge_lines_of_mesh_with_no_indices_are_empty() {
        let mut m = Mesh::new("m", ArchId(1));
        m.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m.uvs = vec![[0.0, 0.0]; 3].into();
        let scene = Scene3d { meshes: vec![m], ..Default::default() };
        assert!(edge_lines(&scene).is_empty());
    }

    #[test]
    fn edge_lines_with_view_uses_same_silhouettes_for_close_views() {
        let mut m = Mesh::new("cyl", ArchId(1));
        let sides = 16usize;
        for k in 0..sides {
            let a = std::f64::consts::TAU * k as f64 / sides as f64;
            let (x, y) = (a.cos() as f32, a.sin() as f32);
            m.positions.push([x, y, 0.0]);
            m.positions.push([x, y, 1.0]);
        }
        for k in 0..sides {
            let (b0, t0) = (2 * k as u32, 2 * k as u32 + 1);
            let n = (k + 1) % sides;
            let (b1, t1) = (2 * n as u32, 2 * n as u32 + 1);
            m.indices.extend([b0, b1, t1, b0, t1, t0]);
        }
        m.normals = vec![[0.0, 0.0, 1.0]; m.positions.len()].into();
        m.uvs = vec![[0.0, 0.0]; m.positions.len()].into();
        let scene = Scene3d { meshes: vec![m], ..Default::default() };
        let a = edge_lines_with_view(&scene, [0.0, 1.0, 0.0]);
        let b = edge_lines_with_view(&scene, [0.001, 1.0, 0.0]);
        assert_eq!(a.len(), b.len(), "close view directions should produce the same silhouette count");
    }

    #[test]
    fn edge_lines_of_coincident_vertices() {
        let p = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, 1.0, 0.0], [0.5, 1.0, 0.0]];
        let lines = edge_lines(&mesh_of(p, vec![0, 1, 2, 0, 3, 1]));
        assert!(lines.len() % 2 == 0);
        assert!(lines.len() <= 12, "coincident vertices should not produce extra edges: {}", lines.len());
    }

    #[test]
    fn edge_lines_of_flat_cube() {
        let p = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let idx = vec![0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7];
        let lines = edge_lines(&mesh_of(p, idx));
        assert!(lines.len() % 2 == 0);
        assert!(lines.len() > 0, "flat cube should have some edges");
        assert!(lines.len() <= 24, "flat cube should not have more edges than a real cube: {}", lines.len());
    }
}
