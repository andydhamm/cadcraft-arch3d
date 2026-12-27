//! The path tracer's WGSL and compute pipelines (phase 11). The kernel module is
//! `pt/common.wgsl` + `copies` + `maps` + `traverse` + `bsdf` + `lights` + `kernel` (one module, entry points
//! `trace_main`, `irradiance_main`, `traverse_test_main`); `resolve` and `denoise` are modules of
//! their own. [`PtPipelines::new`] builds every pipeline against explicit bind-group layouts, with
//! the device's pipeline cache when there is one, and reports WGSL validation errors as `Err`.

use super::device::ComputeGpu;

pub const COMMON_WGSL: &str = include_str!("../shaders/pt/common.wgsl");
pub const MAPS_WGSL: &str = include_str!("../shaders/pt/maps.wgsl");
pub const COPIES_WGSL: &str = include_str!("../shaders/pt/copies.wgsl");
pub const TRAVERSE_WGSL: &str = include_str!("../shaders/pt/traverse.wgsl");
pub const BSDF_WGSL: &str = include_str!("../shaders/pt/bsdf.wgsl");
pub const LIGHTS_WGSL: &str = include_str!("../shaders/pt/lights.wgsl");
/// Phase-22 hook files: documented stubs a later package fills, each in its own file.
pub const LENS_WGSL: &str = include_str!("../shaders/pt/lens.wgsl");
pub const EDGES_WGSL: &str = include_str!("../shaders/pt/edges.wgsl");
pub const VARIATION_WGSL: &str = include_str!("../shaders/pt/variation.wgsl");
pub const BSDF_EXT_WGSL: &str = include_str!("../shaders/pt/bsdf_ext.wgsl");
pub const BSDF_TRANS_WGSL: &str = include_str!("../shaders/pt/bsdf_trans.wgsl");
pub const SUN_DISC_WGSL: &str = include_str!("../shaders/pt/sun_disc.wgsl");
pub const CLAMP_WGSL: &str = include_str!("../shaders/pt/clamp.wgsl");
pub const ADAPT_WGSL: &str = include_str!("../shaders/pt/adapt.wgsl");
pub const KERNEL_WGSL: &str = include_str!("../shaders/pt/kernel.wgsl");
pub const RESOLVE_WGSL: &str = include_str!("../shaders/pt/resolve.wgsl");
pub const DENOISE_WGSL: &str = include_str!("../shaders/pt/denoise.wgsl");
pub const RQ_TRAVERSE_WGSL: &str = include_str!("../shaders/pt/traverse_rq.wgsl");

/// The hook files `bsdf.wgsl` and the kernel call into, ahead of bsdf; the rest follow lights.
const HOOKS_BEFORE_BSDF: [&str; 5] = [LENS_WGSL, EDGES_WGSL, VARIATION_WGSL, BSDF_EXT_WGSL, BSDF_TRANS_WGSL];
const HOOKS_AFTER_LIGHTS: [&str; 3] = [SUN_DISC_WGSL, CLAMP_WGSL, ADAPT_WGSL];

/// The kernel module's source.
pub fn kernel_source() -> String {
    let spec = super::spec_albedo::spec_albedo_wgsl();
    [
        COMMON_WGSL,
        COPIES_WGSL,
        MAPS_WGSL,
        TRAVERSE_WGSL,
        spec.as_str(),
        HOOKS_BEFORE_BSDF.join("\n").as_str(),
        BSDF_WGSL,
        LIGHTS_WGSL,
        HOOKS_AFTER_LIGHTS.join("\n").as_str(),
        KERNEL_WGSL,
    ]
    .join("\n")
}

/// The ray-query kernel module's source: same modules as [`kernel_source`] but the ray-query
/// traversal replaces the compute traversal. Everything else (bsdf, lights, kernel) is byte-identical.
///
/// WGSL directives (`enable wgpu_ray_query;`) must open a module, before every declaration, so the
/// traversal's directive lines move to the top and the rest of it keeps its place after common.wgsl.
pub fn rq_kernel_source() -> String {
    let spec = super::spec_albedo::spec_albedo_wgsl();
    let (directives, traversal): (Vec<&str>, Vec<&str>) = RQ_TRAVERSE_WGSL.lines().partition(|l| l.trim_start().starts_with("enable "));
    let traversal = traversal.join("\n");
    [
        directives.join("\n").as_str(),
        COMMON_WGSL,
        COPIES_WGSL,
        MAPS_WGSL,
        traversal.as_str(),
        spec.as_str(),
        HOOKS_BEFORE_BSDF.join("\n").as_str(),
        BSDF_WGSL,
        LIGHTS_WGSL,
        HOOKS_AFTER_LIGHTS.join("\n").as_str(),
        KERNEL_WGSL,
    ]
    .join("\n")
}

/// Every compute pipeline and the layouts their bind groups follow.
#[derive(Debug)]
pub struct PtPipelines {
    /// Group 0 of the kernel: frame (uniform), nodes, tris, materials, lights, ies (read-only
    /// storage), accum, aov (read-write), probes (read-only) — bindings 0..=8; the material
    /// images' two texture arrays and their sampler — 9..=11.
    pub kernel_layout: wgpu::BindGroupLayout,
    pub trace: wgpu::ComputePipeline,
    pub irradiance: wgpu::ComputePipeline,
    pub traverse_test: wgpu::ComputePipeline,
    /// Group 0 of resolve: params (uniform), radiance (read-only), pixels (read-write).
    pub resolve_layout: wgpu::BindGroupLayout,
    pub resolve: wgpu::ComputePipeline,
    /// Group 0 of denoise: params (uniform), src, guide (read-only), dst (read-write).
    pub denoise_layout: wgpu::BindGroupLayout,
    pub denoise: wgpu::ComputePipeline,
}

/// The ray-query kernel pipelines. Built only when the device supports ray queries; the layout
/// takes the same group-0 kernel layout plus group 1 (the TLAS).
#[derive(Debug)]
pub struct RqPtPipelines {
    /// The two-group layout shared by all rq pipelines (group 0 = kernel buffers, group 1 = TLAS).
    pub rq_pipeline_layout: wgpu::PipelineLayout,
    /// Group 0: the nine kernel buffers and the material images.
    pub kernel_bind_group_layout: wgpu::BindGroupLayout,
    /// Group 1: the TLAS.
    pub acc_bind_group_layout: wgpu::BindGroupLayout,
    pub rq_trace: wgpu::ComputePipeline,
    pub rq_irradiance: wgpu::ComputePipeline,
    pub rq_traverse_test: wgpu::ComputePipeline,
}

fn entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn layout(device: &wgpu::Device, label: &str, kinds: &[wgpu::BufferBindingType]) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = kinds.iter().enumerate().map(|(k, ty)| entry(k as u32, *ty)).collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries })
}

/// Group 0 of both kernels ([`PtPipelines::kernel_layout`]).
fn kernel_bind_group_layout(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    let kinds = [UNIFORM, READ, READ, READ, READ, READ, WRITE, WRITE, READ];
    let mut entries: Vec<_> = kinds.iter().enumerate().map(|(k, ty)| entry(k as u32, *ty)).collect();
    let array = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2Array,
        multisampled: false,
    };
    let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    let sky = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    entries.extend([(9, array), (10, array), (11, sampler), (12, sky)].map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty,
        count: None,
    }));
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries })
}

fn acc_layout_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::AccelerationStructure { vertex_return: false },
        count: None,
    }
}

const UNIFORM: wgpu::BufferBindingType = wgpu::BufferBindingType::Uniform;
const READ: wgpu::BufferBindingType = wgpu::BufferBindingType::Storage { read_only: true };
const WRITE: wgpu::BufferBindingType = wgpu::BufferBindingType::Storage { read_only: false };

/// What a kernel is compiled with besides the usual: steps that cost every picture time and few need.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Extras {
    /// The scene has copies (`HAS_COPIES` in `pt/copies.wgsl`).
    pub copies: bool,
    /// The still keeps apart what the camera sees behind clear glass (`LOOKS_OUT` in `pt/kernel.wgsl`).
    pub looks_out: bool,
    /// The scene has glowing surfaces or lamps shut in their models (`HAS_LAMPS` in `pt/common.wgsl`).
    pub lamps: bool,
}

impl Extras {
    /// For a scene with copies and nothing else.
    pub const COPIES: Extras = Extras { copies: true, looks_out: false, lamps: false };

    /// How a kernel with these is compiled.
    pub fn options(self) -> wgpu::PipelineCompilationOptions<'static> {
        let constants: &[(&str, f64)] = match (self.copies, self.looks_out, self.lamps) {
            (false, false, false) => &[],
            (true, false, false) => &[("HAS_COPIES", 1.0)],
            (false, true, false) => &[("LOOKS_OUT", 1.0)],
            (true, true, false) => &[("HAS_COPIES", 1.0), ("LOOKS_OUT", 1.0)],
            (false, false, true) => &[("HAS_LAMPS", 1.0)],
            (true, false, true) => &[("HAS_COPIES", 1.0), ("HAS_LAMPS", 1.0)],
            (false, true, true) => &[("LOOKS_OUT", 1.0), ("HAS_LAMPS", 1.0)],
            (true, true, true) => &[("HAS_COPIES", 1.0), ("LOOKS_OUT", 1.0), ("HAS_LAMPS", 1.0)],
        };
        wgpu::PipelineCompilationOptions { constants, ..Default::default() }
    }
}

/// The kernel's `entry` with `extras`, on `layout`: the ray-query kernel where `rq`, else the compute one. Built
/// the first time it is needed and kept with the device, as [`PtPipelines::shared`].
fn extended(
    gpu: &ComputeGpu,
    cache: Option<&wgpu::PipelineCache>,
    entry: &str,
    extras: Extras,
    rq: bool,
    layout: impl FnOnce() -> wgpu::PipelineLayout,
) -> Result<wgpu::ComputePipeline, String> {
    let mut kept = gpu.extended_pipelines.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let key = format!("{entry} {extras:?} {rq}");
    if let Some(built) = kept.get(&key) {
        return Ok(built.clone());
    }
    let device = &gpu.device;
    let source = if rq { "pt-rq-kernel" } else { "pt-kernel" };
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = crate::shader_registry::module(device, source).ok_or_else(|| format!("the {source} shader cannot be made"))?;
    let built = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: Some(&layout()),
        module: &module,
        entry_point: Some(entry),
        compilation_options: extras.options(),
        cache,
    });
    if let Some(e) = futures::executor::block_on(scope.pop()) {
        return Err(e.to_string());
    }
    kept.insert(key, built.clone());
    Ok(built)
}

impl PtPipelines {
    /// The compute kernel's `entry` with `extras`.
    pub fn with(&self, gpu: &ComputeGpu, cache: Option<&wgpu::PipelineCache>, entry: &str, extras: Extras) -> Result<wgpu::ComputePipeline, String> {
        extended(gpu, cache, entry, extras, false, || {
            gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: &[Some(&self.kernel_layout)],
                immediate_size: 0,
            })
        })
    }

    /// The pipelines of `gpu`: built on the first call and kept with the device (and its clones),
    /// so they are compiled once per device per process. A build that fails is not kept.
    ///
    /// Operator 2026-11-15: every still used to call [`PtPipelines::new`], which compiles the kernel
    /// three times (trace, irradiance, traverse test) plus resolve and denoise; on the software
    /// adapter that was 40 to 48 s per path-traced still whatever its size, pipeline cache or not.
    pub fn shared(gpu: &ComputeGpu, cache: Option<&wgpu::PipelineCache>) -> Result<std::sync::Arc<PtPipelines>, String> {
        let mut slot = gpu.pipelines.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(built) = slot.as_ref() {
            return Ok(built.clone());
        }
        let built = std::sync::Arc::new(PtPipelines::new(gpu, cache)?);
        *slot = Some(built.clone());
        Ok(built)
    }

    /// Build every pipeline on `gpu` (with `cache` when given). `Err` carries the first validation
    /// error (WGSL that does not compile, a layout mismatch).
    pub fn new(gpu: &ComputeGpu, cache: Option<&wgpu::PipelineCache>) -> Result<PtPipelines, String> {
        let device = &gpu.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let kernel_layout = kernel_bind_group_layout(device, "pt kernel");
        let resolve_layout = layout(device, "pt resolve", &[UNIFORM, READ, WRITE, READ]);
        let denoise_layout = layout(device, "pt denoise", &[UNIFORM, READ, READ, WRITE]);
        let module = |label: &str| crate::shader_registry::module(device, label).ok_or_else(|| format!("the {label} shader cannot be made"));
        let kernel = module("pt-kernel")?;
        let resolve = module("pt-resolve")?;
        let denoise = module("pt-denoise")?;
        let pipeline = |label: &str, bgl: &wgpu::BindGroupLayout, m: &wgpu::ShaderModule, entry_point: &str| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(bgl)],
                immediate_size: 0,
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                module: m,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache,
            })
        };
        let out = PtPipelines {
            trace: pipeline("pt trace", &kernel_layout, &kernel, "trace_main"),
            irradiance: pipeline("pt irradiance", &kernel_layout, &kernel, "irradiance_main"),
            traverse_test: pipeline("pt traverse test", &kernel_layout, &kernel, "traverse_test_main"),
            resolve: pipeline("pt resolve", &resolve_layout, &resolve, "resolve_main"),
            denoise: pipeline("pt denoise", &denoise_layout, &denoise, "atrous_main"),
            kernel_layout,
            resolve_layout,
            denoise_layout,
        };
        match futures::executor::block_on(scope.pop()) {
            Some(e) => Err(e.to_string()),
            None => Ok(out),
        }
    }
}

impl RqPtPipelines {
    /// The path kernel with `extras`; it serves scenes with and without copies.
    pub fn with(&self, gpu: &ComputeGpu, cache: Option<&wgpu::PipelineCache>, extras: Extras) -> Result<wgpu::ComputePipeline, String> {
        extended(gpu, cache, "trace_main", Extras { copies: true, ..extras }, true, || self.rq_pipeline_layout.clone())
    }

    /// The ray-query pipelines of `gpu`: built on the first call and kept with the device (and its
    /// clones), as [`PtPipelines::shared`]. A build that fails is not kept, so every call reports it.
    ///
    /// Operator 2026-12-06: each ray-traced still and each `run_entry_rq` call compiled the
    /// ray-query kernel three times over; on the software adapter that was the bulk of the time of
    /// every test on that path.
    pub fn shared(gpu: &ComputeGpu, cache: Option<&wgpu::PipelineCache>) -> Result<std::sync::Arc<RqPtPipelines>, String> {
        let mut slot = gpu.rq_pipelines.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(built) = slot.as_ref() {
            return Ok(built.clone());
        }
        let built = std::sync::Arc::new(build_rq_pipelines(gpu, cache)?);
        *slot = Some(built.clone());
        Ok(built)
    }
}

/// Build the ray-query kernel pipelines on `gpu`. `Err` carries the first validation error.
pub fn build_rq_pipelines(gpu: &ComputeGpu, cache: Option<&wgpu::PipelineCache>) -> Result<RqPtPipelines, String> {
    let device = &gpu.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let kernel_layout = kernel_bind_group_layout(device, "pt rq kernel");
    let acc_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("pt rq acc"), entries: &[acc_layout_entry()] });
    let rq_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("pt rq"),
        bind_group_layouts: &[Some(&kernel_layout), Some(&acc_layout)],
        immediate_size: 0,
    });
    let module = crate::shader_registry::module(device, "pt-rq-kernel").ok_or("the pt-rq-kernel shader cannot be made")?;
    let rq_pipeline = |label: &str, entry_point: &str| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(label),
            layout: Some(&rq_pipeline_layout),
            module: &module,
            entry_point: Some(entry_point),
            compilation_options: Extras::COPIES.options(),
            cache,
        })
    };
    let out = RqPtPipelines {
        rq_trace: rq_pipeline("pt rq trace", "trace_main"),
        rq_irradiance: rq_pipeline("pt rq irradiance", "irradiance_main"),
        rq_traverse_test: rq_pipeline("pt rq traverse test", "traverse_test_main"),
        rq_pipeline_layout,
        kernel_bind_group_layout: kernel_layout,
        acc_bind_group_layout: acc_layout,
    };
    match futures::executor::block_on(scope.pop()) {
        Some(e) => Err(e.to_string()),
        None => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_tracer_pipeline_builds() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // The device's one build: a build that fails is returned (and not kept), so this still fails
        // on WGSL that does not compile, without compiling the kernel a second time.
        if let Err(e) = PtPipelines::shared(&gpu, None) {
            assert!(false, "the path tracer's WGSL must compile: {e}");
        }
    }

    #[test]
    fn shared_pipelines_are_built_once_per_device() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // A device of its own, so other tests' use of the shared one does not decide the outcome.
        let own =
            ComputeGpu::new(gpu.device.clone(), gpu.queue.clone(), gpu.info.clone(), gpu.ray_query, gpu.pipeline_cache, gpu.adapter_key.clone());
        assert!(own.pipelines.lock().unwrap().is_none(), "nothing is built before the first use");
        let first = PtPipelines::shared(&own, None).expect("the pipelines build");
        let again = PtPipelines::shared(&own, None).expect("the pipelines build");
        let cloned = PtPipelines::shared(&own.clone(), None).expect("the pipelines build");
        assert!(std::sync::Arc::ptr_eq(&first, &again), "a second call reuses the first build");
        assert!(std::sync::Arc::ptr_eq(&first, &cloned), "a clone of the device shares the build");
    }

    fn assert_pt_hooks_are_stubbed(source: &str) {
        assert!(source.contains("fn sun_visibility(o: vec3<f32>, d: vec3<f32>) -> vec3<f32> { if ((frame.flags & FRAME_SUN_NO_SHADOW) != 0u) { return vec3<f32>(1.0); } return visibility(o, d, 1.0e6); }"), "sun visibility hook missing");
        assert!(source.contains("fn moon_direct(m: Material, p: vec3<f32>, n: vec3<f32>, wo: vec3<f32>) -> vec3<f32>"), "moon direct hook missing");
        assert!(source.contains("fn moon_irradiance(o: vec3<f32>, n: vec3<f32>) -> vec3<f32>"), "moon irradiance hook missing");
        assert!(source.contains("fn pt_shading_normal(tri: u32, n: vec3<f32>, u: f32, v: f32) -> vec3<f32> {"), "normal hook missing");
        assert_eq!(source.matches("sun_visibility(o, sun.dir)").count(), 2, "sun visibility uses");
        assert!(source.contains("env_escape(d, select(bounce, max(bounce, 1u), passed > 0u), mode, prev_pdf)"));
        assert!(source.contains("pt_shading_normal(h.tri, n, h.u, h.v)"));
        assert!(source.contains("camera_t_min(dir)"));
        assert!(source.contains("env_irradiance(o, n, &r)"));
        assert!(source.contains("moon_irradiance(o, n)"));
        assert!(source.contains("env_direct(m, p, n, wo, r)"));
        assert!(source.contains("moon_direct(m, p, n, wo)"));
        assert!(source.contains("!hit_clipped("));
        assert!(!source.contains("visibility(o, sun.dir, 1.0e6)"));
    }

    #[test]
    fn kernel_sources_compile_with_the_hook_files() {
        let hooks = [
            "fn camera_ray(px: f32, py: f32, r: ptr<function, Rng>) -> CameraRay",
            "fn pt_round_edge(tri: u32, n: vec3<f32>, p: vec3<f32>) -> vec3<f32>",
            "fn pt_vary(m: Material, p: vec3<f32>) -> Material",
            "fn ext_active(m: Material) -> bool",
            "fn trans_active(m: Material) -> bool",
            "fn sun_sample_at(r: ptr<function, Rng>) -> LightSample",
            "fn sun_disc_seen(d: vec3<f32>, depth: u32, mode: u32, prev_pdf: f32) -> vec3<f32>",
            "fn pt_clamp(c: vec3<f32>, depth: u32, loss: ptr<function, f32>) -> vec3<f32>",
            "glass = (m.flags & MAT_GLASS) != 0u && !trans_active(m)",
        ];
        for source in [kernel_source(), rq_kernel_source()] {
            for h in hooks {
                assert_eq!(source.matches(h).count(), 1, "{h}");
            }
            assert!(source.contains("if (trans_active(m)) {\n        return trans_sample(m, n, wo, u);"));
        }
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        if let Err(e) = PtPipelines::shared(&gpu, None) {
            assert!(false, "the kernel with the hook files must compile: {e}");
        }
        if gpu.ray_query {
            if let Err(e) = RqPtPipelines::shared(&gpu, None) {
                assert!(false, "the ray-query kernel with the hook files must compile: {e}");
            }
        }
    }

    /// A second call of `trace` in the path loop makes the kernel several times slower on some cards.
    #[test]
    fn a_path_is_traced_in_one_place() {
        let calls: Vec<&str> = KERNEL_WGSL.lines().map(str::trim).filter(|l| !l.starts_with("//") && l.contains("trace(")).collect();
        assert_eq!(calls, ["let h = trace(o, d, PT_INF);", "let h = trace(ray.point, ray.normal, PT_INF);"], "the path and the traversal test");
    }

    /// An array of a function's own is cleared for every ray: in the walk through the tree that, and what the
    /// compiler makes of it, was a fifth of the time of a large scene.
    #[test]
    fn the_walk_through_the_tree_has_no_array_of_its_own() {
        let own: Vec<&str> = TRAVERSE_WGSL.lines().filter(|l| l.starts_with(' ') && l.contains("array<")).collect();
        assert!(own.is_empty(), "{own:?}");
        assert!(TRAVERSE_WGSL.contains("var<private> pt_stack: array<"));
    }

    /// An element picked from a `const` array copies the whole array, for every pixel of every dispatch:
    /// on the software adapter that was most of the time of a picture.
    #[test]
    fn the_kernels_tables_are_no_constants() {
        for source in [kernel_source(), rq_kernel_source()] {
            let tables: Vec<&str> = source.lines().filter(|l| l.starts_with("const ") && l.contains("array<")).collect();
            assert!(tables.is_empty(), "{tables:.60?}");
            assert_eq!(source.lines().filter(|l| l.starts_with("var<private> ") && l.contains("= array<")).count(), 5);
        }
    }

    #[test]
    fn the_kernel_source_holds_every_entry_point() {
        let src = kernel_source();
        for f in ["fn trace_main", "fn irradiance_main", "fn traverse_test_main", "fn trace(", "fn bsdf_sample", "fn light_sample", "fn sky_radiance"]
        {
            assert!(src.contains(f), "{f}");
        }
    }

    #[test]
    fn resolve_source_handles_all_three_tone_codes() {
        let src = RESOLVE_WGSL.to_string();
        assert!(src.contains("rp.tonemap == 1u"), "ACES (code 1) branch missing");
        assert!(src.contains("rp.tonemap == 2u"), "Hable (code 2) branch missing");
        assert!(src.contains("11.2"), "Hable constant 11.2 missing");
    }

    #[test]
    fn resolve_source_has_aces_constants() {
        let src = RESOLVE_WGSL.to_string();
        assert!(src.contains("2.51"), "ACES constant 2.51 missing");
        assert!(src.contains("0.03"), "ACES constant 0.03 missing");
        assert!(src.contains("2.43"), "ACES constant 2.43 missing");
        assert!(src.contains("0.59"), "ACES constant 0.59 missing");
        assert!(src.contains("0.14"), "ACES constant 0.14 missing");
    }

    #[test]
    fn kernel_source_contains_all_hook_files() {
        let src = kernel_source();
        // Each hook file should contribute at least one function.
        assert!(src.contains("fn camera_ray"), "lens.wgsl hook missing");
        assert!(src.contains("fn pt_round_edge"), "edges.wgsl hook missing");
        assert!(src.contains("fn pt_vary"), "variation.wgsl hook missing");
        assert!(src.contains("fn ext_active"), "bsdf_ext.wgsl hook missing");
        assert!(src.contains("fn trans_active"), "bsdf_trans.wgsl hook missing");
        assert!(src.contains("fn sun_sample_at"), "sun_disc.wgsl hook missing");
        assert!(src.contains("fn pt_clamp"), "clamp.wgsl hook missing");
    }

    #[test]
    fn rq_kernel_source_has_enable_directive_at_top() {
        let src = rq_kernel_source();
        // The enable directive must be before any declaration.
        let enable_pos = src.find("enable ");
        let first_decl_pos = src.find("struct ");
        assert!(enable_pos.is_some(), "no enable directive found");
        if let Some(e) = enable_pos {
            if let Some(d) = first_decl_pos {
                assert!(e < d, "enable directive must come before any declaration");
            }
        }
    }

    #[test]
    fn pt_hooks_are_stubs_with_todays_behaviour() {
        let src = kernel_source();
        let rq_src = rq_kernel_source();
        for source in [src.as_str(), rq_src.as_str()] {
            assert_pt_hooks_are_stubbed(source);
        }
        assert!(!KERNEL_WGSL.contains("sky_radiance("));
        assert!(!KERNEL_WGSL.contains("visibility(o, sun.dir, 1.0e6)"));
    }
}
