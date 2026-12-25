//! Ray-query acceleration structure build (BLAS + TLAS) for the [`PathOptions::rt`] traversal.

use super::device::ComputeGpu;
use super::scene_gpu::{GpuScene, GpuTri, MAT_CUTOUT};

use crate::faults::Filled;

/// The acceleration structures of a scene: a BLAS of its own triangles, one of each shared geometry, and
/// a TLAS with an instance of the first and one of every copy.
pub struct RqBuild {
    /// The TLAS that the rq pipelines bind. The custom data of an instance is its copy's number, 0 for
    /// the scene's own triangles.
    pub tlas: wgpu::Tlas,
    /// The BLASes the instances point at and the corners they were built from (kept alive for the
    /// render's lifetime).
    pub kept: Vec<(wgpu::Blas, wgpu::Buffer)>,
}

/// One BLAS before it is built.
struct Bottom {
    blas: wgpu::Blas,
    corners: wgpu::Buffer,
    sizes: Vec<wgpu::BlasTriangleGeometrySizeDescriptor>,
    vertex_count: u32,
}

impl Bottom {
    /// The BLAS of `tris` (primitive index = place in them); `None` without any, or when a corner is not
    /// finite.
    fn new(d: &wgpu::Device, tris: &[GpuTri]) -> Option<Bottom> {
        if tris.is_empty() {
            return None;
        }
        // Three vertices per triangle (v0, v0 + e1, v0 + e2), unindexed. A scene with holes has two
        // geometries of every triangle, so a primitive index is always the triangle's: the first,
        // opaque, has the triangles with holes shrunk to a point no ray hits, the second, which asks
        // the shader, the others.
        let holes = tris.iter().any(|t| t.flags & MAT_CUTOUT != 0);
        let mut positions: Vec<f32> = Vec::with_capacity(tris.len().checked_mul(if holes { 18 } else { 9 })?);
        for with_holes in [false, true].into_iter().take(1 + usize::from(holes)) {
            for tri in tris {
                let shown = (tri.flags & MAT_CUTOUT != 0) == with_holes;
                let zero = [0.0; 3];
                for edge in [&zero, &tri.e1, &tri.e2].map(|e| if shown { e } else { &zero }) {
                    for a in 0..3 {
                        let v = tri.v0[a] + edge[a];
                        if !v.is_finite() {
                            return None;
                        }
                        positions.push(v);
                    }
                }
            }
        }
        let vertex_count = u32::try_from(tris.len().checked_mul(3)?).ok()?;
        let corners = d.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("pt rq verts"),
            contents: bytemuck::cast_slice(&positions),
            usage: wgpu::BufferUsages::BLAS_INPUT | wgpu::BufferUsages::STORAGE,
        });
        let size = |flags| wgpu::BlasTriangleGeometrySizeDescriptor {
            vertex_format: wgpu::VertexFormat::Float32x3,
            vertex_count,
            index_format: None,
            index_count: None,
            flags,
        };
        let mut sizes = vec![size(wgpu::AccelerationStructureGeometryFlags::OPAQUE)];
        if holes {
            sizes.push(size(wgpu::AccelerationStructureGeometryFlags::empty()));
        }
        let blas = d.create_blas(
            &wgpu::CreateBlasDescriptor {
                label: Some("pt rq blas"),
                flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
                update_mode: wgpu::AccelerationStructureUpdateMode::Build,
            },
            wgpu::BlasGeometrySizeDescriptors::Triangles { descriptors: sizes.clone() },
        );
        Some(Bottom { blas, corners, sizes, vertex_count })
    }

    fn entry(&self) -> wgpu::BlasBuildEntry<'_> {
        let geometry = |(size, first_vertex)| wgpu::BlasTriangleGeometry {
            size,
            vertex_buffer: &self.corners,
            first_vertex,
            vertex_stride: 12,
            index_buffer: None,
            first_index: None,
            transform_buffer: None,
            transform_buffer_offset: None,
        };
        let geometries = self.sizes.iter().zip([0, self.vertex_count]).map(geometry).collect();
        wgpu::BlasBuildEntry { blas: &self.blas, geometry: wgpu::BlasGeometries::TriangleGeometries(geometries) }
    }
}

impl RqBuild {
    /// Build the structures of `scene`. Returns `None` when it has no triangles or a vertex is not finite.
    pub fn build(gpu: &ComputeGpu, scene: &GpuScene) -> Option<RqBuild> {
        if scene.tris.is_empty() {
            return None;
        }
        let d = &gpu.device;
        // The scene's own triangles come first.
        let own = scene.tris.get(..scene.shared.first().map_or(scene.tris.len(), |r| r.start))?;
        let own = if own.is_empty() { None } else { Some(Bottom::new(d, own)?) };
        let shared: Vec<Bottom> = scene.shared.iter().map(|r| Bottom::new(d, scene.tris.get(r.clone())?)).collect::<Option<_>>()?;

        const HERE: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mut instances: Vec<_> = own.iter().map(|b| wgpu::TlasInstance::new(&b.blas, HERE, 0, 0xff)).collect();
        for (k, (block, rows)) in (1u32..).zip(&scene.copies) {
            let mut transform = HERE;
            transform.iter_mut().zip(rows.iter().flatten()).for_each(|(t, v)| *t = *v);
            instances.push(wgpu::TlasInstance::new(&shared.get(*block)?.blas, transform, k, 0xff));
        }
        let mut tlas = d.create_tlas(&wgpu::CreateTlasDescriptor {
            label: Some("pt rq tlas"),
            max_instances: u32::try_from(instances.len()).ok()?,
            flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
            update_mode: wgpu::AccelerationStructureUpdateMode::Build,
        });
        for (i, instance) in instances.into_iter().enumerate() {
            *tlas.get_mut_single(i)? = Some(instance);
        }

        let bottoms: Vec<Bottom> = own.into_iter().chain(shared).collect();
        let entries: Vec<_> = bottoms.iter().map(Bottom::entry).collect();
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt rq build") });
        enc.build_acceleration_structures(&entries, [&tlas]);
        gpu.queue.submit([enc.finish()]);
        drop(entries);
        Some(RqBuild { tlas, kept: bottoms.into_iter().map(|b| (b.blas, b.corners)).collect() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gputest::shared_compute;

    #[test]
    fn rq_build_returns_none_for_empty_scene() {
        let Some(gpu) = shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let scene = GpuScene::default();
        assert!(RqBuild::build(&gpu, &scene).is_none(), "empty scene should not build a rq structure");
    }

    #[test]
    fn rq_build_returns_none_for_non_finite_vertices() {
        let Some(gpu) = shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let mut scene = GpuScene::default();
        scene.tris.push(GpuTri { v0: [0.0, 0.0, 0.0], e1: [1.0, 0.0, 0.0], e2: [0.0, f32::NAN, 0.0], ..Default::default() });
        assert!(RqBuild::build(&gpu, &scene).is_none(), "non-finite vertex should not build a rq structure");
    }

    #[test]
    fn rq_build_succeeds_for_single_triangle() {
        let Some(gpu) = shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        if !gpu.ray_query {
            eprintln!("SKIP: no ray queries on this device");
            return;
        }
        let mut scene = GpuScene::default();
        scene.tris.push(GpuTri { v0: [0.0, 0.0, 0.0], e1: [1.0, 0.0, 0.0], e2: [0.0, 1.0, 0.0], ..Default::default() });
        assert!(RqBuild::build(&gpu, &scene).is_some(), "single triangle should build a rq structure");
    }
}
