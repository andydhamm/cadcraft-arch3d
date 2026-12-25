//! Ray-query acceleration structure build (BLAS + TLAS) for the [`PathOptions::rt`] traversal.

use super::device::ComputeGpu;
use super::scene_gpu::{GpuScene, MAT_CUTOUT};

use wgpu::util::DeviceExt;

/// A BLAS of every triangle plus a single-instance TLAS over it.
pub struct RqBuild {
    /// The TLAS (with one instance into the BLAS) that the rq pipelines bind.
    pub tlas: wgpu::Tlas,
    /// The BLAS the TLAS instance points at (kept alive for the render's lifetime).
    pub blas: wgpu::Blas,
    /// The vertex buffer holding the triangle vertices (kept alive).
    pub vertex_buffer: wgpu::Buffer,
}

impl RqBuild {
    /// Build a BLAS of every triangle in `scene` (primitive index = triangle index) and a TLAS with
    /// one instance. Returns `None` when the scene has no triangles or a vertex is not finite.
    pub fn build(gpu: &ComputeGpu, scene: &GpuScene) -> Option<RqBuild> {
        if scene.tris.is_empty() {
            return None;
        }
        let d = &gpu.device;

        // Three vertices per triangle (v0, v0 + e1, v0 + e2), unindexed. A scene with holes has two
        // geometries of every triangle, so a primitive index is always the triangle's: the first,
        // opaque, has the triangles with holes shrunk to a point no ray hits, the second, which asks
        // the shader, the others.
        let holes = scene.tris.iter().any(|t| t.flags & MAT_CUTOUT != 0);
        let mut positions: Vec<f32> = Vec::with_capacity(scene.tris.len().checked_mul(if holes { 18 } else { 9 })?);
        for with_holes in [false, true].into_iter().take(1 + usize::from(holes)) {
            for tri in &scene.tris {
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
        let vertex_count = u32::try_from(scene.tris.len().checked_mul(3)?).ok()?;

        let vertex_buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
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
        let mut tlas = d.create_tlas(&wgpu::CreateTlasDescriptor {
            label: Some("pt rq tlas"),
            max_instances: 1,
            flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
            update_mode: wgpu::AccelerationStructureUpdateMode::Build,
        });
        *tlas.get_mut_single(0)? = Some(wgpu::TlasInstance::new(&blas, [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0], 0, 0xff));

        let entry = wgpu::BlasBuildEntry {
            blas: &blas,
            geometry: wgpu::BlasGeometries::TriangleGeometries(
                sizes
                    .iter()
                    .zip([0, vertex_count])
                    .map(|(size, first_vertex)| wgpu::BlasTriangleGeometry {
                        size,
                        vertex_buffer: &vertex_buffer,
                        first_vertex,
                        vertex_stride: 12,
                        index_buffer: None,
                        first_index: None,
                        transform_buffer: None,
                        transform_buffer_offset: None,
                    })
                    .collect(),
            ),
        };
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt rq build") });
        enc.build_acceleration_structures([&entry], [&tlas]);
        gpu.queue.submit([enc.finish()]);

        Some(RqBuild { tlas, blas, vertex_buffer })
    }
}

#[cfg(test)]
mod tests {
    use super::super::scene_gpu::GpuTri;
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
