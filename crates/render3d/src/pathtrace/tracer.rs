//! The progressive path tracer (phase 11): uploads a scene, then each [`PathTracer::step`] adds
//! `spp_per_step` samples per pixel (one `trace_main` dispatch, `sample_base` advancing), keeps
//! the requested snapshots, and at the target resolves (and denoises) the image. A fixed seed
//! gives the same image on the same adapter. [`irradiance`] estimates lux at probe points with the
//! same kernel.

use super::device::ComputeGpu;
use super::maps::{MapBudget, MapPlan, MapTextures};
use super::passes::{Card, ImageTile, Passes};
use super::rt::RqBuild;
use super::scene_gpu::{
    FRAME_CLIP, FRAME_FURNACE, FRAME_GROUND, FRAME_MOON, FRAME_SKY, FRAME_SUN, FRAME_SUN_NO_SHADOW, GpuFrame, GpuProbe, GpuScene, PHOTO_ADAPTIVE,
    PHOTO_CLAMP, PHOTO_PICTURE, PHOTO_WINDOWS, build_fitting,
};
use super::shaders::{Extras, PtPipelines, RqPtPipelines};
use super::{DAY_EXPOSURE, Exposure, MAX_SNAPSHOTS, MAX_SPP, SKY_HORIZON_NITS, SKY_ZENITH_NITS};
use super::{PathOptions, PathStats, PathStatus};
use crate::camera::Camera;
use crate::faults::{Filled, Watch, lost};
use crate::lit_frame::Lighting;
use crate::types::Scene3d;
use bytemuck::Pod;
use cadcraft_arch3d::copies::Copies;
use cadcraft_doc::arch::ImageRgba;
use cadcraft_doc::arch::backdrop::{Backdrop, Projection};
use std::collections::BTreeMap;

/// Frame `photo` flag (kernel.wgsl `PHOTO_AOV_MEAN`): the guides hold sums over every sample, which
/// `post::mean_guides` divides by the pixel's count. Set for the learned denoiser, and for the filter
/// when the scene has images: a pixel on the edge of a joint is then guided by both its colours.
pub(super) const PHOTO_AOV_MEAN: u32 = 512;

/// A path-traced still in progress.
pub struct PathTracer {
    size: (u32, u32),
    status: PathStatus,
    stats: PathStats,
    cancelled: bool,
    opts: PathOptions,
    frame: GpuFrame,
    daylight: bool,
    meter_night: bool,
    env_visible: bool,
    exposure: f32,
    exposure_fallback: f32,
    buffers: super::tracer::SceneBuffers,
    accum: wgpu::Buffer,
    aov: wgpu::Buffer,
    probes_buf: wgpu::Buffer,
    pipelines: std::sync::Arc<PtPipelines>,
    /// The kernel for this still.
    trace: wgpu::ComputePipeline,
    rq_build: Option<RqBuild>,
    rq_pipelines: Option<std::sync::Arc<RqPtPipelines>>,
    spp_done: u32,
    snapshot_idx: usize,
    backdrop: Option<Backdrop>,
    /// The image an image backdrop shows, under its `Scene3d.textures` key (`item:<id>`); empty otherwise.
    /// The backdrop's colours, a word a pixel, for `preview`: made when first shown.
    backdrop_pixels: std::sync::OnceLock<wgpu::Buffer>,
    backdrop_images: BTreeMap<String, ImageRgba>,
    /// The film the look asks for (applied by `post::finish_linear`; neutral = none).
    film: cadcraft_doc::arch::Film,
    /// Decides which pixels still need samples and whether the still may stop early.
    adaptive: super::adaptive::Adaptive,
    /// When the still started (the `time_budget` and `stats.seconds`).
    started: std::time::Instant,
    /// When the tracer was made, which nothing restarts.
    created: std::time::Instant,
    /// A stop reason ended the sampling before `opts.spp`: the next step finishes.
    stopped: bool,
    /// Seconds per sample per pixel of the last pass (kept under a time budget to size the next).
    seconds_per_sample: Option<f32>,
    /// Samples per pixel of the last pass (under a time budget the next pass at most doubles it).
    last_pass: u32,
    /// The first pass (one-time device costs) has been run and left out of the budget clock.
    warmed_up: bool,
    /// How far the running pass is and how large its tiles are.
    passes: Passes,
    /// Samples per pixel of the running pass, and the seconds it has taken.
    pass_spp: Option<u32>,
    pass_seconds: f32,
}

/// The card `gpu` tracing `frame` of a still.
struct TraceCard<'a> {
    tracer: &'a PathTracer,
    gpu: &'a ComputeGpu,
    frame: GpuFrame,
}

impl Card for TraceCard<'_> {
    type Mark = wgpu::SubmissionIndex;

    fn submit(&mut self, tile: ImageTile) -> Result<Self::Mark, String> {
        let frame = GpuFrame { sample_base: self.frame.sample_base + tile.first, spp_this_pass: tile.samples, ..self.frame };
        self.tracer.trace_tile(self.gpu, &frame, tile)
    }

    fn wait(&mut self, mark: Self::Mark) -> Result<(), String> {
        super::passes::wait(&self.gpu.device, mark, "a piece of the image")
    }

    fn now(&self) -> f64 {
        self.tracer.created.elapsed().as_secs_f64()
    }
}

// The accumulator's layout (`n = width · height`; kernel.wgsl documents the same):
//   accum[i]     = (radiance sum r, g, b; sample count)
//   accum[n + i] = (luminance-squared sum, hit count, clamp-loss luminance sum, adaptive state:
//                   0 active, 1 converged)
//   then a part for PHOTO_PICTURE and one for PHOTO_WINDOWS, where they are set (common.wgsl)
//   aov[2i]      = (first-hit albedo; w = 0 on a miss, 1 + the first hit's roughness on a hit)
//   aov[2i + 1]  = (first-hit normal; distance)

impl PathTracer {
    pub(crate) fn variance_of_mean(px: [f32; 4], sum_sq: f32) -> f32 {
        let n = px[3].max(1.0);
        let m = super::luminance([px[0] / n, px[1] / n, px[2] / n]);
        let variance = sum_sq / n - m * m;
        if !variance.is_finite() || variance <= 0.0 { 0.0 } else { variance / n }
    }

    pub(super) fn metered_scale(lum: &[f32], hit: &[bool], daylight: bool, meter_night: bool, env_visible: bool, fallback: f32) -> f32 {
        if !daylight && !meter_night {
            return fallback;
        }
        let len = lum.len().min(hit.len());
        if len == 0 {
            return crate::exposure::auto_scale(None, daylight, meter_night);
        }

        let mut log_sum = 0.0f64;
        let mut count = 0usize;
        for i in 0..len {
            if !hit[i] {
                continue;
            }
            let l = lum.get(i).copied().unwrap_or(0.0);
            let lum = if !l.is_finite() || l < 0.0 { 0.0 } else { l.max(0.0) };
            log_sum += if daylight { (1e-4 + lum as f64).ln() } else { (lum.max(1e-6) as f64).ln() };
            count += 1;
        }
        if count > 0 {
            let lavg = (log_sum / count as f64).exp() as f32;
            return if daylight {
                crate::exposure::auto_scale(Some(lavg), true, meter_night)
            } else {
                crate::exposure::auto_scale(Some(lavg), false, true)
            };
        }
        if daylight && env_visible {
            let mut log_sum = 0.0f64;
            let mut count = 0usize;
            for &l in lum.iter().take(len) {
                if !l.is_finite() || l <= 0.0 {
                    continue;
                }
                log_sum += (l as f64).ln();
                count += 1;
            }
            if count > 0 {
                let lavg = (log_sum / count as f64).exp() as f32;
                return (0.18 / lavg).clamp(super::DAY_EXPOSURE, crate::exposure::NIGHT_AUTO_MAX);
            }
        }
        crate::exposure::auto_scale(None, daylight, meter_night)
    }

    /// Start a still of `scene` from `camera` at `size` pixels, lit by `lighting` (its sun, or
    /// night) and the scene's lights. `Err` when the size is outside 1..=the device's largest
    /// buffer, the options are out of range, the scene does not fit the device
    /// (`scene_gpu::build_fitting`, or its memory runs out), or the pipelines do not build. `cache`: the
    /// pipeline cache to build with (see `super::cache`).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        gpu: &ComputeGpu,
        scene: &Scene3d,
        camera: &Camera,
        lighting: &Lighting,
        ground: bool,
        size: (u32, u32),
        opts: &PathOptions,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Result<PathTracer, String> {
        guarded(gpu, Some(scene), || Self::start(gpu, scene, camera, lighting, ground, size, opts, cache))
    }

    #[allow(clippy::too_many_arguments)]
    fn start(
        gpu: &ComputeGpu,
        scene: &Scene3d,
        camera: &Camera,
        lighting: &Lighting,
        ground: bool,
        size: (u32, u32),
        opts: &PathOptions,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Result<PathTracer, String> {
        let (w, h) = size;
        if w == 0 || h == 0 {
            return Err(format!("size {w}x{h} is empty"));
        }
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        if w > max_dim || h > max_dim {
            return Err(format!("a picture of {w} x {h} pixels is too large: each side has at most {max_dim}"));
        }
        let pixels = u64::from(w) * u64::from(h);
        let accum_bytes = pixels * 32;
        let max_binding = u64::from(gpu.device.limits().max_storage_buffer_binding_size);
        if accum_bytes > max_binding {
            let (asked, most) = (pixels as f64 / 1e6, (max_binding / 32) as f64 / 1e6);
            return Err(format!(
                "a picture of {w} x {h} is {asked:.1} million pixels; this graphics card traces at most {most:.1} million in one picture"
            ));
        }
        if opts.spp == 0 || opts.spp > MAX_SPP {
            return Err(format!("spp {} outside 1..={MAX_SPP}", opts.spp));
        }
        if opts.bounces > super::MAX_BOUNCES {
            return Err(format!("bounces {} exceeds MAX_BOUNCES {}", opts.bounces, super::MAX_BOUNCES));
        }
        if opts.spp_per_step == 0 {
            return Err("spp_per_step must be at least 1".into());
        }
        if opts.snapshots.len() > MAX_SNAPSHOTS {
            return Err(format!("{} snapshots exceeds MAX_SNAPSHOTS {MAX_SNAPSHOTS}", opts.snapshots.len()));
        }
        let mut prev = 0u32;
        for &s in &opts.snapshots {
            if s == 0 || s > opts.spp || s <= prev {
                return Err(format!("snapshot {s} invalid (must be ascending, 1..=spp, and <= {MAX_SNAPSHOTS} total)"));
            }
            prev = s;
        }
        if let Some(f) = opts.furnace {
            if !(0.0 < f.albedo && f.albedo < 1.0) {
                return Err(format!("furnace albedo {} outside (0, 1)", f.albedo));
            }
            if !(0.0 < f.emission && f.emission <= 1000.0) {
                return Err(format!("furnace emission {} outside (0, 1000]", f.emission));
            }
        }

        let copies = Copies::of(scene, opts.worth_sharing);
        let [images, sky] = MapBudget::of(gpu).shared(lighting.environment.as_deref());
        let MappedScene { gpu: mut gpu_scene, mut maps, edge: texture_edge, note: texture_note } =
            MappedScene::build(gpu, scene, ground, opts.furnace, images, &copies)?;
        let mut material_flags = 0;
        if opts.furnace.is_none() {
            let names = super::scene_gpu::material_names(scene, ground);
            super::scene_gpu::apply_material_ext(&mut gpu_scene, scene, &names, opts);
            material_flags = super::scene_gpu::material_photo_flags(opts);
            if let Some(a) = lambert_albedo(lighting, opts) {
                super::scene_gpu::apply_lambert(&mut gpu_scene, a);
                material_flags = 0;
            }
        }
        let pipelines = PtPipelines::shared(gpu, cache)?;
        let rq_build = if opts.rt && gpu.ray_query { RqBuild::build(gpu, &gpu_scene) } else { None };
        // A ray-query kernel that does not build renders the compute path, and says why (rt_error): until
        // 2026-11-03 `.ok()` dropped the error and the kernel had never compiled on any adapter.
        let (rq_pipelines, rt_error) = match rq_build.as_ref().map(|_| RqPtPipelines::shared(gpu, cache)) {
            Some(Ok(p)) => (Some(p), None),
            Some(Err(e)) => (None, Some(e)),
            None => (None, None),
        };
        let d = &gpu.device;

        let aov = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt aov"),
            size: pixels * 32,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let probes_buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt probes"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let vp = crate::camera::view_proj(camera, f64::from(w) / f64::from(h));
        let inv_vp = invert_mat4(&vp);

        let daylight = crate::exposure::daylight(lighting);
        let meter_night = lighting.meter_night;
        let exposure = match opts.exposure {
            Exposure::Fixed(x) => x,
            Exposure::Auto if opts.furnace.is_some() => 1.0,
            Exposure::Auto if daylight => DAY_EXPOSURE,
            Exposure::Auto => lighting.exposure,
        };

        let eye = camera.eye();
        let exposure0 = match opts.exposure {
            Exposure::Fixed(x) => x,
            Exposure::Auto if daylight => DAY_EXPOSURE,
            Exposure::Auto => lighting.exposure,
        };
        let mut frame = GpuFrame {
            inv_view_proj: inv_vp,
            eye: [eye.x as f32, eye.y as f32, eye.z as f32, 0.0],
            size: [w, h],
            sample_base: 0,
            seed: opts.seed,
            bounces: opts.bounces,
            light_count: gpu_scene.lights.len() as u32,
            flags: if ground { FRAME_GROUND } else { 0 },
            probe_count: 0,
            look: [1, 0, 0, 0],
            ..Default::default()
        };
        if let Some(limit) = opts.clamp {
            if limit.is_finite() && limit > 0.0 {
                frame.photo[0] |= PHOTO_CLAMP;
                frame.photo_f[2] = limit / exposure0;
            }
        }
        if opts.adaptive {
            frame.photo[0] |= PHOTO_ADAPTIVE;
        }
        let filtered_images = opts.denoise_mode == cadcraft_doc::arch::DenoiseMode::Filter && gpu_scene.tex[3] > 0;
        if opts.denoise && (opts.denoise_mode == cadcraft_doc::arch::DenoiseMode::Learned || filtered_images) {
            frame.photo[0] |= PHOTO_AOV_MEAN;
        }
        if let Some(f) = opts.furnace {
            frame.flags |= FRAME_FURNACE;
            frame.furnace = [f.albedo, f.emission, f.emission / (1.0 - f.albedo), 0.0];
            // The furnace keeps its own lighting but honours the tone curve (toneMap none reads linear).
            frame_look(&mut frame, lighting, opts);
        } else {
            frame_lighting(&mut frame, &mut gpu_scene.ies, lighting, Some(camera), opts);
        }
        let fits = |parts: u64| accum_bytes / 2 * parts <= max_binding;
        let stops = lighting.look.window_stops;
        let windows_note = frame_windows(&mut frame, &mut gpu_scene, scene, stops, fits);
        let picture_note = frame_picture(&mut frame, scene, &gpu_scene, fits);
        // A scene with copies has a compute kernel of its own; the ray-query kernel serves both.
        let extras =
            Extras { copies: !gpu_scene.copies.is_empty(), looks_out: parts(&frame) > 2, lamps: gpu_scene.has_lamps(), ..Default::default() };
        let trace = match &rq_pipelines {
            Some(rq) if extras.looks_out || extras.lamps => rq.with(gpu, cache, extras)?,
            Some(rq) => rq.rq_trace.clone(),
            None if extras == Extras::default() => pipelines.trace.clone(),
            None => pipelines.with(gpu, cache, "trace_main", extras)?,
        };
        let accum = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt accum"),
            size: pixels * 16 * parts(&frame),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if gpu_scene.tex != [0; 4] {
            frame.tex = gpu_scene.tex;
            frame.flags |= super::scene_gpu::FRAME_NORMAL_MAPS;
        }
        let sky_note = maps.bind_sky(gpu, &mut frame, lighting.environment.as_deref(), sky);
        let texture_note = [texture_note, sky_note, picture_note, windows_note].into_iter().flatten().reduce(|a, b| format!("{a}; {b}"));
        let env_visible = lighting.environment.as_ref().is_some_and(|e| e.visible && e.is_valid())
            && frame.flags & super::scene_gpu::FRAME_ENV != 0
            && frame.env[3] & 2 != 0;
        super::lens::fill_frame(&mut frame, lighting, camera, size);
        frame.lens2[2] = land_ends_at(scene, frame.eye[2]);
        super::edge_table::fill(&mut gpu_scene, &mut frame, opts);
        frame.photo[0] |= material_flags;
        gpu_scene.fits(scene, &d.limits())?;
        let buffers = SceneBuffers { maps, ..upload_scene(gpu, &gpu_scene) };

        Ok(PathTracer {
            size,
            status: PathStatus::Running { progress: 0.0, spp: 0 },
            stats: PathStats { rt: rq_pipelines.is_some(), rt_error, exposure, texture_edge, texture_note, ..PathStats::default() },
            cancelled: false,
            opts: opts.clone(),
            frame,
            daylight,
            meter_night,
            env_visible,
            exposure,
            exposure_fallback: lighting.exposure,
            buffers,
            accum,
            aov,
            probes_buf,
            pipelines,
            trace,
            rq_build,
            rq_pipelines,
            spp_done: 0,
            snapshot_idx: 0,
            backdrop: scene.backdrop.clone(),
            backdrop_pixels: Default::default(),
            backdrop_images: crate::backdrop::image_textures(scene.backdrop.as_ref(), &scene.textures),
            film: lighting.film.clone(),
            adaptive: super::adaptive::Adaptive::new(opts, size),
            started: std::time::Instant::now(),
            stopped: false,
            seconds_per_sample: None,
            last_pass: 1,
            warmed_up: false,
            created: std::time::Instant::now(),
            passes: Passes::new(size, gpu.info.adapter_type.eq_ignore_ascii_case("cpu")),
            pass_spp: None,
            pass_seconds: 0.0,
        })
    }

    /// Samples per pixel of the next pass.
    fn size_pass(&self, remaining: u32) -> u32 {
        let this_pass = remaining.min(self.opts.spp_per_step);
        // Under a time budget, shrink the pass so it is not expected to overrun what is left by more than 2 s.
        let Some(budget) = self.opts.time_budget else { return this_pass };
        match self.seconds_per_sample {
            Some(sps) if budget.is_finite() && sps.is_finite() && sps > 0.0 => {
                let left = (budget - self.started.elapsed().as_secs_f32()).max(0.0) + 0.25;
                // A pass is also kept to about a second, so a sudden slowdown (a contended device)
                // can overrun the budget by little before the next measurement sees it.
                let fit = (left.min(0.5) / sps).floor().clamp(1.0, u32::MAX as f32) as u32;
                // Grow gradually: one slow (contended) pass must not be followed by a huge one.
                this_pass.min(fit).min(self.last_pass.saturating_mul(2).max(1))
            }
            // No timing yet: a one-sample pass measures the speed without risking the budget.
            None => 1,
            _ => this_pass,
        }
    }

    fn budget_spent(&self) -> bool {
        self.opts.time_budget.is_some_and(|b| b.is_finite() && self.stats.seconds >= b)
    }

    /// Submit the samples of `frame` for the pixels of `tile`.
    fn trace_tile(&self, gpu: &ComputeGpu, frame: &GpuFrame, tile: ImageTile) -> Result<wgpu::SubmissionIndex, String> {
        let d = &gpu.device;
        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let frame_buf = d.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("pt frame"),
            contents: bytemuck::bytes_of(&GpuFrame { _pad: [tile.at[0], tile.at[1], 0], ..*frame }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let storage = [&frame_buf, &self.accum, &self.aov, &self.probes_buf];
        let rq = self.rq_build.as_ref().zip(self.rq_pipelines.as_ref());
        let layout = rq.map_or(&self.pipelines.kernel_layout, |(_, rq)| &rq.kernel_bind_group_layout);
        let bind = self.buffers.bind_group(d, layout, "pt trace", storage);
        let acc = rq.map(|(build, rq)| {
            let entries = &[wgpu::BindGroupEntry { binding: 0, resource: build.tlas.as_binding() }];
            d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("pt rq acc"), layout: &rq.acc_bind_group_layout, entries })
        });
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt trace") });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("pt trace"), timestamp_writes: None });
            pass.set_pipeline(&self.trace);
            pass.set_bind_group(0, &bind, &[]);
            if let Some(acc) = &acc {
                pass.set_bind_group(1, acc, &[]);
            }
            pass.dispatch_workgroups(tile.size[0].div_ceil(8), tile.size[1].div_ceil(8), 1);
        }
        let index = gpu.queue.submit([enc.finish()]);
        match futures::executor::block_on(scope.pop()) {
            Some(e) => Err(format!("{}trace dispatch: {e}", if rq.is_some() { "rq " } else { "" })),
            None => Ok(index),
        }
    }

    /// One bounded piece of work: up to `spp_per_step` samples per pixel, or, at the target, the
    /// resolve (and denoise). After `Done`, `Cancelled` or `Failed` it keeps returning that status.
    /// An error of the device, or its loss, is `Failed`: no picture stands for a part of the work.
    pub fn step(&mut self, gpu: &ComputeGpu) -> PathStatus {
        if !matches!(self.status, PathStatus::Running { .. }) {
            return self.status.clone();
        }
        let status = guarded(gpu, None, || match self.advance(gpu) {
            PathStatus::Failed(why) => Err(why),
            status => Ok(status),
        });
        if let Err(why) = &status {
            self.status = PathStatus::Failed(why.clone());
        }
        self.status.clone()
    }

    fn advance(&mut self, gpu: &ComputeGpu) -> PathStatus {
        if self.cancelled && matches!(self.status, PathStatus::Running { .. }) {
            self.status = PathStatus::Cancelled;
            return self.status.clone();
        }
        if !matches!(self.status, PathStatus::Running { .. }) {
            return self.status.clone();
        }

        let remaining = self.opts.spp - self.spp_done;
        if remaining == 0 || self.stopped {
            return self.finish(gpu);
        }
        // A pass begins; a slow card is given it over several steps.
        let this_pass = match self.pass_spp {
            Some(spp) => spp,
            None => {
                self.pass_seconds = 0.0;
                *self.pass_spp.insert(self.size_pass(remaining))
            }
        };
        let step_started = std::time::Instant::now();
        let mut passes = std::mem::take(&mut self.passes);
        let mut frame = self.frame;
        frame.sample_base = self.spp_done;
        let ran = passes.run(&mut TraceCard { tracer: self, gpu, frame }, this_pass);
        self.passes = passes;
        self.pass_seconds += step_started.elapsed().as_secs_f32();
        self.stats.seconds = self.started.elapsed().as_secs_f32();
        match ran {
            Err(e) => {
                self.status = PathStatus::Failed(e);
                return self.status.clone();
            }
            Ok(false) => {
                // A spent budget ends the still inside a pass too: every pixel is divided by its own count.
                if self.spp_done > 0 && self.budget_spent() {
                    self.stats.stop = super::StopReason::TimeBudget;
                    self.stopped = true;
                }
                let done = self.spp_done as f32 + self.passes.share() * this_pass as f32;
                let progress = if self.stopped { 1.0 } else { done / self.opts.spp as f32 };
                self.status = PathStatus::Running { progress, spp: self.spp_done };
                return self.status.clone();
            }
            Ok(true) => self.pass_spp = None,
        }

        if self.opts.time_budget.is_some() {
            if self.seconds_per_sample.is_none() && !self.warmed_up {
                // The first dispatch pays one-time costs (shader compilation on a software device,
                // which can take many seconds under load). That is set-up, not tracing: restart the
                // budget clock and measure the speed on the next one-sample pass.
                self.warmed_up = true;
                self.started = std::time::Instant::now();
            } else {
                // Keep the slower of the last two estimates: a lucky quick pass must not license a huge one.
                let sps = self.pass_seconds / this_pass.max(1) as f32;
                self.seconds_per_sample = Some(self.seconds_per_sample.map_or(sps, |old| if old.is_finite() { sps.max(old * 0.5) } else { sps }));
                self.last_pass = this_pass.max(1);
            }
        }

        self.spp_done += this_pass;
        self.stats.spp_done = self.spp_done;
        self.adaptive.stats(self.spp_done, &mut self.stats);
        self.stats.seconds = self.started.elapsed().as_secs_f32();

        // Check for a snapshot at this spp.
        if self.snapshot_idx < self.opts.snapshots.len() && self.spp_done >= self.opts.snapshots[self.snapshot_idx] {
            let snap_spp = self.opts.snapshots[self.snapshot_idx];
            if let Some(rgba) = self.over_backdrop(gpu) {
                self.stats.snapshots.push((snap_spp, rgba));
            }
            self.snapshot_idx += 1;
        }

        // Between passes: the adaptive sampler may end the still, and so may the time budget.
        if self.spp_done < self.opts.spp {
            let spent = self.budget_spent();
            // A spent budget ends the still without paying for a measurement readback first.
            let mut stop = if spent { None } else { self.adaptive.after_pass(gpu, &self.accum, &mut self.stats) };
            self.stats.seconds = self.started.elapsed().as_secs_f32();
            if stop.is_none() && spent {
                stop = Some(super::StopReason::TimeBudget);
            }
            if let Some(reason) = stop {
                self.stats.stop = reason;
                self.stopped = true;
            }
        }

        let progress = if self.stopped { 1.0 } else { self.spp_done as f32 / self.opts.spp as f32 };
        self.status = PathStatus::Running { progress, spp: self.spp_done };

        if self.spp_done >= self.opts.spp {
            // Return Running with progress 1.0. The next call to step() will see remaining == 0
            // and call finish(). This ensures progress rises to 1.0 in a Running state.
            return self.status.clone();
        }

        self.status.clone()
    }

    fn auto_exposure(&self, gpu: &ComputeGpu) -> f32 {
        match self.opts.exposure {
            Exposure::Fixed(x) => x,
            Exposure::Auto if self.frame.flags & super::scene_gpu::FRAME_FURNACE != 0 => 1.0,
            Exposure::Auto if self.daylight || self.meter_night => self.compute_auto_exposure(gpu),
            Exposure::Auto => self.exposure_fallback,
        }
    }

    fn compute_auto_exposure(&self, gpu: &ComputeGpu) -> f32 {
        let pixels = (self.size.0 * self.size.1) as usize;
        if pixels == 0 {
            return DAY_EXPOSURE;
        }
        let accum_bytes = (pixels * 32) as u64;
        let aov_bytes = (pixels * 32) as u64;
        let accum_data = match self.read_buffer(gpu, &self.accum, accum_bytes) {
            Ok(d) => d,
            Err(_) => return DAY_EXPOSURE,
        };
        let aov_data = match self.read_buffer(gpu, &self.aov, aov_bytes) {
            Ok(d) => d,
            Err(_) => return DAY_EXPOSURE,
        };
        let mut accum: Vec<[f32; 4]> = bytemuck::cast_slice(&accum_data).to_vec();
        // The meter sees the open air as it is: what the look takes from it does not change the room.
        for (p, taken) in accum.iter_mut().zip(self.part(gpu, PHOTO_WINDOWS)) {
            for (sum, t) in p.iter_mut().zip(&taken[..3]) {
                *sum += t;
            }
        }
        self.by_surface(&mut accum);
        let mut aov: Vec<[f32; 4]> = bytemuck::cast_slice(&aov_data).to_vec();
        if self.frame.photo[0] & PHOTO_AOV_MEAN != 0 {
            let counts: Vec<f32> = accum[..pixels].iter().map(|p| p[3]).collect();
            super::post::mean_guides(&mut aov, &counts);
        }
        let mean_of = |p: &[f32; 4]| {
            let n = p[3].max(1.0);
            [p[0] / n, p[1] / n, p[2] / n]
        };
        let radiance = if self.opts.denoise {
            let colors: Vec<[f32; 4]> = accum[..pixels]
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let [r, g, b] = mean_of(p);
                    let variance = Self::variance_of_mean(*p, accum[pixels + i][0]);
                    [r, g, b, variance]
                })
                .collect();
            match super::denoise::denoise(gpu, &colors, &aov, self.size) {
                Ok(denoised) => denoised,
                Err(_) => accum[..pixels].iter().map(|p| [mean_of(p)[0], mean_of(p)[1], mean_of(p)[2], 0.0]).collect(),
            }
        } else {
            accum[..pixels].iter().map(|p| [mean_of(p)[0], mean_of(p)[1], mean_of(p)[2], 0.0]).collect()
        };

        let lum: Vec<f32> = radiance
            .iter()
            .take(pixels)
            .map(|px| {
                let lum = super::luminance([px[0], px[1], px[2]]);
                if !lum.is_finite() || lum < 0.0 { 0.0 } else { lum }
            })
            .collect();
        // A pixel that shows a picture more than the scene has no light of its own to meter.
        let pictures = self.part(gpu, PHOTO_PICTURE);
        let picture = |i: usize| pictures.get(i).is_some_and(|b| super::luminance([b[0], b[1], b[2]]) > 0.5 * b[3].max(1.0));
        let hit: Vec<bool> = (0..pixels).map(|i| aov.get(2 * i).is_some_and(|p| p[3] > 0.5) && !picture(i)).collect();
        Self::metered_scale(&lum, &hit, self.daylight, self.meter_night, self.env_visible, self.exposure_fallback)
    }

    fn finish(&mut self, gpu: &ComputeGpu) -> PathStatus {
        let (w, h) = self.size;
        let pixels = (w * h) as usize;
        let accum_bytes = (pixels * 32) as u64;
        let aov_bytes = (pixels * 32) as u64;

        // Read back the full accumulator: the first half keeps the radiance sum, and the second
        // stores the luminance-squared sum used to estimate the per-pixel variance of the mean.
        let accum_data = match self.read_buffer(gpu, &self.accum, accum_bytes) {
            Ok(d) => d,
            Err(e) => {
                self.status = PathStatus::Failed(format!("read accum: {e}"));
                return self.status.clone();
            }
        };
        let accum: Vec<[f32; 4]> = bytemuck::cast_slice(&accum_data).to_vec();
        let colors_accum = &accum[..pixels];
        // The reply describes the image that is written: its real per-pixel counts and noise.
        if self.opts.adaptive || self.opts.noise_target.is_some() {
            super::adaptive::fill_stats(&accum, self.size, &mut self.stats);
        }
        // Each pixel holds its radiance summed over its samples, with the sample count in w.
        let mean_of = |p: &[f32; 4]| {
            let n = p[3].max(1.0);
            [p[0] / n, p[1] / n, p[2] / n]
        };

        // Compute radiance stats.
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        let mut sum = 0.0f64;
        for px in colors_accum {
            let l = super::luminance(mean_of(px));
            min = min.min(l);
            max = max.max(l);
            sum += l as f64;
        }
        let mean = if pixels > 0 { (sum / pixels as f64) as f32 } else { 0.0 };
        self.stats.radiance = Some(super::RadianceStats { min, max, mean, ..Default::default() });

        // The firefly clamp's share: what it removed over what it removed plus what was kept.
        let loss: f64 = accum[pixels..].iter().map(|p| f64::from(p[2])).filter(|v| v.is_finite()).sum();
        let kept: f64 = colors_accum.iter().map(|p| f64::from(super::luminance([p[0], p[1], p[2]]))).filter(|v| v.is_finite()).sum();
        self.stats.clamp_loss = if loss > 0.0 && kept + loss > 0.0 { (loss / (kept + loss)) as f32 } else { 0.0 };
        let shares = self.backdrop_shares(gpu, &accum);
        let mut accum = accum;
        self.by_surface(&mut accum);

        // Denoise as the options ask (`post`); a neutral film keeps the plain resolve below.
        let mut stats = self.stats.clone();
        let exposure = self.auto_exposure(gpu);
        self.exposure = exposure;
        stats.exposure = exposure;
        let result = super::post::finish_linear(
            gpu,
            &self.opts,
            &self.film,
            self.size,
            &accum,
            || {
                let data = self.read_buffer(gpu, &self.aov, aov_bytes)?;
                let mut aov = bytemuck::cast_slice::<u8, [f32; 4]>(&data).to_vec();
                // `finish_linear` divides the learned denoiser's sums itself.
                if self.frame.photo[0] & PHOTO_AOV_MEAN != 0 && self.opts.denoise_mode == cadcraft_doc::arch::DenoiseMode::Filter {
                    let counts: Vec<f32> = accum.iter().take(aov.len() / 2).map(|p| p[3]).collect();
                    super::post::mean_guides(&mut aov, &counts);
                }
                Ok(aov)
            },
            exposure,
            &mut stats,
        );
        self.stats = stats;
        let final_accum = match result {
            Ok(c) => c,
            Err(e) => {
                self.status = PathStatus::Failed(e);
                return self.status.clone();
            }
        };

        // Write denoised result back into the first half of accum so resolve reads it.
        let d = &gpu.device;
        let src = d.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("pt denoised"),
            contents: bytemuck::cast_slice(&final_accum),
            usage: wgpu::BufferUsages::COPY_SRC,
        });
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt write denoised") });
        enc.copy_buffer_to_buffer(&src, 0, &self.accum, 0, (pixels * 16) as u64);
        gpu.queue.submit([enc.finish()]);

        // Resolve.
        // A film that changes something resolves on the CPU; a neutral one keeps the GPU resolve.
        let resolved = if self.film.is_neutral() {
            self.resolve(gpu, None)
        } else {
            Some(super::post::film_rgba(&final_accum, self.exposure, self.frame.look[0], &self.film, self.size))
        };
        match resolved {
            Some(mut rgba) => {
                self.backdrop_composite(&shares, &mut rgba);
                self.status = PathStatus::Done { width: w, height: h, rgba };
            }
            None => {
                self.status = PathStatus::Failed("resolve failed".into());
            }
        }
        self.status.clone()
    }

    /// The part of the accumulator that `flag` (`PHOTO_PICTURE` or `PHOTO_WINDOWS`) adds; empty without it.
    fn part(&self, gpu: &ComputeGpu, flag: u32) -> Vec<[f32; 4]> {
        let bytes = self.size.0 as usize * self.size.1 as usize * 16;
        if self.frame.photo[0] & flag == 0 {
            return Vec::new();
        }
        let before = if flag == PHOTO_WINDOWS { parts(&self.frame) as usize - 1 } else { 2 };
        let all = self.read_buffer(gpu, &self.accum, (bytes * (before + 1)) as u64).unwrap_or_default();
        all.get(bytes * before..).and_then(|part| bytemuck::try_cast_slice(part).ok()).map(<[_]>::to_vec).unwrap_or_default()
    }

    /// With a picture behind the scene, count only the samples that hit the scene in `accum`: the others are the picture,
    /// which is no light, and a pixel's surface is not darker for being seen in a part of it.
    fn by_surface(&self, accum: &mut [[f32; 4]]) {
        if self.frame.photo[0] & PHOTO_PICTURE != 0 {
            let (sums, more) = accum.split_at_mut(accum.len() / 2);
            for (sum, more) in sums.iter_mut().zip(more).filter(|(_, more)| more[1] > 0.5) {
                sum[3] = more[1];
            }
        }
    }

    /// How much of the backdrop's picture arrives in each pixel (red, green, blue), and how much of the pixel the scene
    /// covers, for [`crate::backdrop::composite_shares`]: the picture fills the pixels whose camera rays all hit nothing
    /// (`accum[w * h + i].y` counts the others), and with glass or `windowStops` in the still (`PHOTO_PICTURE`) shows in the
    /// rest by what comes past the scene and through its glass. Empty without a picture.
    fn backdrop_shares(&self, gpu: &ComputeGpu, accum: &[[f32; 4]]) -> Vec<[f32; 4]> {
        if self.spp_done == 0 || !self.backdrop.as_ref().is_some_and(is_picture) {
            return Vec::new();
        }
        let (sums, more) = accum.split_at(accum.len() / 2);
        let pictures = self.part(gpu, PHOTO_PICTURE);
        let of = |(i, (sum, more)): (usize, (&[f32; 4], &[f32; 4]))| match pictures.get(i) {
            _ if more[1] < 0.5 => [1.0, 1.0, 1.0, 0.0],
            Some(b) => [b[0] / b[3].max(1.0), b[1] / b[3].max(1.0), b[2] / b[3].max(1.0), more[1] / sum[3].max(1.0)],
            None => [0.0, 0.0, 0.0, 1.0],
        };
        sums.iter().zip(more).enumerate().map(of).collect()
    }

    /// Lay the backdrop's picture behind the finished image. The colours are the shared CPU reference
    /// (`crate::backdrop::backdrop_rgb`), with the unjittered ray through each pixel centre for an equirect image.
    /// Lighting never sees the backdrop.
    fn backdrop_composite(&self, shares: &[[f32; 4]], rgba: &mut [u8]) {
        let Some(backdrop) = &self.backdrop else { return };
        let (w, h) = self.size;
        crate::backdrop::composite_shares(rgba, w, h, shares, backdrop, &self.backdrop_images, &self.ray_of());
    }

    fn ray_of(&self) -> impl Fn(u32, u32) -> [f32; 3] + use<> {
        let (inv_vp, (w, h)) = (self.frame.inv_view_proj, self.size);
        move |x: u32, y: u32| pixel_ray(&inv_vp, x, y, w, h)
    }

    /// The backdrop's picture as `preview` lays it behind the image.
    fn backdrop_buffer(&self, gpu: &ComputeGpu, backdrop: &Backdrop) -> &wgpu::Buffer {
        self.backdrop_pixels.get_or_init(|| {
            let (w, h) = self.size;
            let mut rgba = vec![0u8; w as usize * h as usize * 4];
            let all = vec![[1.0, 1.0, 1.0, 0.0]; w as usize * h as usize];
            crate::backdrop::composite_shares(&mut rgba, w, h, &all, backdrop, &self.backdrop_images, &self.ray_of());
            gpu.device.filled(&wgpu::util::BufferInitDescriptor { label: Some("pt backdrop"), contents: &rgba, usage: wgpu::BufferUsages::STORAGE })
        })
    }

    /// The accumulator's image in display colours, laid over `backdrop` where that is given ([`Self::backdrop_buffer`]).
    fn resolve(&self, gpu: &ComputeGpu, backdrop: Option<&wgpu::Buffer>) -> Option<Vec<u8>> {
        let (w, h) = self.size;
        let pixels = (w * h) as usize;
        let accum_bytes = (pixels * 16) as u64;
        let rgba_bytes = (pixels * 4) as u64;
        let d = &gpu.device;

        #[repr(C)]
        #[derive(Clone, Copy, Pod, bytemuck::Zeroable)]
        struct ResolveParams {
            size: [u32; 2],
            exposure: f32,
            tonemap: u32,
            backdrop: [u32; 4],
        }
        let exposure = self.exposure;
        let shares = self.frame.photo[0] & PHOTO_PICTURE != 0;
        let laid = backdrop.map_or(0, |_| if shares { 2 } else { 1 });
        let params = ResolveParams { size: [w, h], exposure, tonemap: self.frame.look[0], backdrop: [laid, 0, 0, 0] };

        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let uniform = d.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("pt resolve params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let none = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt no backdrop"),
            size: 4,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let pixels_buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt resolve out"),
            size: rgba_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pt resolve"),
            layout: &self.pipelines.resolve_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: self.accum.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: pixels_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: backdrop.unwrap_or(&none).as_entire_binding() },
            ],
        });
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt resolve") });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("pt resolve"), timestamp_writes: None });
            pass.set_pipeline(&self.pipelines.resolve);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        let read = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt resolve read"),
            size: rgba_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        enc.copy_buffer_to_buffer(&pixels_buf, 0, &read, 0, rgba_bytes);
        let index = gpu.queue.submit([enc.finish()]);
        if let Some(e) = futures::executor::block_on(scope.pop()) {
            return None;
        }
        let slice = read.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        super::passes::wait(d, index, "the picture").ok()?;
        let _ = rx.recv();
        let out: Vec<u8> = {
            let view = slice.get_mapped_range().ok()?;
            view.to_vec()
        };
        read.unmap();
        Some(out)
    }

    /// The accumulator as it stands (radiance sums and counts, then the luminance-squared sums and
    /// hit counts), for tests that compare the means of two renders.
    #[cfg(test)]
    pub(crate) fn accum_snapshot(&self, gpu: &ComputeGpu) -> Option<Vec<[f32; 4]>> {
        let bytes = (self.size.0 as usize).checked_mul(self.size.1 as usize)?.checked_mul(32)?;
        let data = self.read_buffer(gpu, &self.accum, bytes as u64).ok()?;
        Some(bytemuck::cast_slice(&data).to_vec())
    }

    /// The denoiser's guides: two entries a pixel, the first hit's albedo then its normal.
    #[cfg(test)]
    pub(crate) fn aov_snapshot(&self, gpu: &ComputeGpu) -> Option<Vec<[f32; 4]>> {
        let bytes = (self.size.0 as usize).checked_mul(self.size.1 as usize)?.checked_mul(32)?;
        let data = self.read_buffer(gpu, &self.aov, bytes as u64).ok()?;
        Some(bytemuck::cast_slice(&data).to_vec())
    }

    fn read_buffer(&self, gpu: &ComputeGpu, buf: &wgpu::Buffer, size: u64) -> Result<Vec<u8>, String> {
        let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt read"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt read") });
        enc.copy_buffer_to_buffer(buf, 0, &read, 0, size);
        let index = gpu.queue.submit([enc.finish()]);
        let slice = read.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        super::passes::wait(&gpu.device, index, "a readback")?;
        rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let out: Vec<u8> = {
            let view = slice.get_mapped_range().map_err(|e| e.to_string())?;
            view.to_vec()
        };
        read.unmap();
        Ok(out)
    }

    /// The image so far (resolved, not denoised, over the backdrop), for the pane while it refines.
    pub fn preview(&self, gpu: &ComputeGpu) -> Option<(u32, u32, Vec<u8>)> {
        if self.spp_done == 0 && self.passes.share() == 0.0 {
            return None;
        }
        if let PathStatus::Done { width, height, rgba } = &self.status {
            return Some((*width, *height, rgba.clone()));
        }
        Some((self.size.0, self.size.1, self.over_backdrop(gpu)?))
    }

    fn over_backdrop(&self, gpu: &ComputeGpu) -> Option<Vec<u8>> {
        let backdrop = self.backdrop.as_ref().filter(|b| is_picture(b)).map(|b| self.backdrop_buffer(gpu, b));
        self.resolve(gpu, backdrop)
    }

    /// Stop at the next step.
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn stats(&self) -> PathStats {
        self.stats.clone()
    }
}

/// Invert a 4x4 column-major matrix (the view-projection). Returns the inverse or an identity if
/// singular.
/// Fills the lighting fields of `frame` (and appends to `aux`, the f32 buffer at binding 5, whose IES
/// tables stay first) from `lighting`, the optional `camera` and `opts`. The one place the sun, sky,
/// environment, moon, view clip and look are set; `new` and `irradiance` both call it.
fn frame_lighting(frame: &mut GpuFrame, aux: &mut Vec<f32>, lighting: &Lighting, camera: Option<&Camera>, opts: &PathOptions) {
    frame_sun(frame, lighting);
    frame_environment(frame, aux, lighting);
    frame_moon(frame, lighting);
    frame_view(frame, lighting, camera);
    frame_look(frame, lighting, opts);
}

/// Sun and sky. The sun (`FRAME_SUN`, `sun_dir`, `sun_rgb` = the look's lux) only when it is on and
/// above the horizon, `FRAME_SUN_NO_SHADOW` when the look has cast shadows off; the gradient sky
/// (`FRAME_SKY`, `sky_zenith`, `sky_horizon`) only when the look's sky is on as well.
fn frame_sun(frame: &mut GpuFrame, lighting: &Lighting) {
    frame.photo[0] &= !super::scene_gpu::PHOTO_SUN_DISC;
    frame.photo_f[1] = 0.0;
    if let Some(sun) = lighting.sun {
        let d = sun.normalized().dir;
        // The moon as the raster's directional light is `frame_moon`'s, not a sun.
        if lighting.look.sun.on && d[2] > 0.0 && lighting.moon.is_none() {
            frame.flags |= FRAME_SUN;
            if !lighting.look.sun.shadows {
                frame.flags |= FRAME_SUN_NO_SHADOW;
            }
            // A hostile intensity is written as 0: a NaN would reach every pixel's light sum.
            let lux = lighting.look.sun.intensity;
            let lux = if lux.is_finite() { lux.max(0.0) as f32 } else { 0.0 };
            frame.sun_dir = [d[0] as f32, d[1] as f32, d[2] as f32, 0.0];
            frame.sun_rgb = [lux, lux, lux, 0.0];
            let disc = lighting.sun_disc_deg;
            if disc.is_finite() && disc > 0.0 {
                let half = (f64::from(disc.min(90.0)) / 2.0).to_radians();
                frame.photo[0] |= super::scene_gpu::PHOTO_SUN_DISC;
                frame.photo_f[1] = half.cos() as f32;
            }
        }
        if lighting.look.sky.on {
            frame.flags |= FRAME_SKY;
            frame.sky_zenith = [SKY_ZENITH_NITS; 4];
            frame.sky_horizon = [SKY_HORIZON_NITS; 4];
        }
    }
}

/// Environment map: appends the baked radiance and CDFs to `aux` and records `env` (the radiance
/// offset, width, height, then flags 1 plus 2 when visible),`env_aux` (marginal and conditional offsets),
/// `env_params.x` (total weight) and `FRAME_ENV` ([`MapTextures::bind_sky`] fills the rest), clearing
/// `FRAME_SKY` (the map replaces the gradient). Does nothing without a usable environment or in the furnace.
pub(super) fn frame_environment(frame: &mut GpuFrame, aux: &mut Vec<f32>, lighting: &Lighting) {
    if frame.flags & FRAME_FURNACE != 0 {
        return;
    }
    let Some(e) = &lighting.environment else { return };
    let table = super::env::env_table(e);
    if !table.is_usable() {
        return;
    }
    let (Ok(base), Ok(rad_len), Ok(cdf_len)) =
        (u32::try_from(aux.len()), u32::try_from(table.radiance.len()), u32::try_from(table.radiance.len() + table.marginal.len()))
    else {
        return;
    };
    let (Some(marginal), Some(conditional)) = (base.checked_add(rad_len), base.checked_add(cdf_len)) else { return };
    aux.extend(table.packed());
    frame.flags |= super::scene_gpu::FRAME_ENV;
    frame.flags &= !FRAME_SKY;
    frame.env = [base, table.width, table.height, 1 | if e.visible { 2 } else { 0 }];
    frame.env_aux = [marginal, conditional, 0, 0];
    frame.env_params[0] = table.total;
}

/// Whether `b` is a picture in display colours, which only stands behind the scene and lights nothing.
fn is_picture(b: &Backdrop) -> bool {
    !matches!(b, Backdrop::Sky | Backdrop::Hdri { .. })
}

/// The parts of a pixel's record in the accumulator.
fn parts(frame: &GpuFrame) -> u64 {
    2 + u64::from((frame.photo[0] & (PHOTO_PICTURE | PHOTO_WINDOWS)).count_ones())
}

/// `PHOTO_PICTURE` for a scene with a picture behind it that is seen through glass or beside what `PHOTO_WINDOWS` darkens.
/// Where the accumulator may not have so many parts (`fits`) the picture shows only beside the scene, and the note says so.
fn frame_picture(frame: &mut GpuFrame, scene: &Scene3d, gpu: &GpuScene, fits: impl Fn(u64) -> bool) -> Option<String> {
    let glazed = gpu.materials.iter().any(|m| m.flags & super::scene_gpu::MAT_GLASS != 0);
    let darkened = frame.photo[0] & PHOTO_WINDOWS != 0;
    if frame.flags & FRAME_FURNACE != 0 || !(glazed || darkened) || !scene.backdrop.as_ref().is_some_and(is_picture) {
        return None;
    }
    if !fits(parts(frame) + 1) {
        return Some("the image is too large to show the backdrop through glass".into());
    }
    frame.photo[0] |= PHOTO_PICTURE;
    None
}

/// The look's `windowStops` for a camera in a room: `PHOTO_WINDOWS`, the share it takes in `photo_f[3]` and the
/// scene's exits. `fits` says whether the accumulator may have so many parts. Says why where they change
/// nothing.
fn frame_windows(frame: &mut GpuFrame, gpu: &mut GpuScene, scene: &Scene3d, stops: f64, fits: impl Fn(u64) -> bool) -> Option<String> {
    if !(stops.is_finite() && stops > 0.0) || frame.flags & FRAME_FURNACE != 0 {
        return None;
    }
    let [x, y, z, _] = frame.eye.map(f64::from);
    let in_bay = || scene.bays.iter().any(|b| b.holds(cadcraft_geom::Vec2::new(x, y), z));
    if !crate::indoors::Indoors::all(scene).holds([frame.eye[0], frame.eye[1], frame.eye[2]]) && !in_bay() {
        return Some("windowStops changes nothing: the camera is not in a room with a ceiling".into());
    }
    if scene.exits.is_empty() {
        return Some("windowStops changes nothing: no window, glass wall or doorway leads outdoors".into());
    }
    if !fits(parts(frame) + 1) {
        return Some("the image is too large for windowStops".into());
    }
    frame.photo[0] |= PHOTO_WINDOWS;
    frame.photo_f[3] = 1.0 - (-stops).exp2() as f32;
    frame.photo[3] = super::scene_gpu::push_exits(gpu, &scene.exits);
    None
}

/// How far below the level line the land around the site ends for an eye at height `z`: the sine of the
/// angle and a little more, 0 without such land or where the eye is below it.
fn land_ends_at(scene: &Scene3d, z: f32) -> f32 {
    let Some(land) = &scene.horizon else { return 0.0 };
    let top = land.positions.iter().map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
    let reach = land.positions.iter().map(|p| p[0].abs().min(p[1].abs())).fold(0.0, f32::max);
    let low = 1.2 * (z - top) / reach;
    if low.is_finite() && low > 0.0 { low.min(0.1) } else { 0.0 }
}

/// Moon: set the directional moon light fields when the moon is the active directional light.
/// A moon that is not up, not lit, or not finite sets nothing, so no NaN reaches the kernel.
fn frame_moon(frame: &mut GpuFrame, lighting: &Lighting) {
    if let Some((dir, lux)) = lighting.moon {
        if !dir.iter().all(|v| v.is_finite()) || !lux.is_finite() || lux <= 0.0 {
            return;
        }
        frame.flags |= FRAME_MOON;
        let dir = [dir[0] as f32, dir[1] as f32, dir[2] as f32, 0.0];
        let rgb = [lux, lux, lux, 0.0];
        frame.moon_dir = dir;
        frame.moon_rgb = rgb;
    }
}

/// View: the look's clip box (`FRAME_CLIP`, `clip_min`, `clip_max`) and, when a camera is given, its
/// unit forward direction and the look's near clip in `view` (`xyz`, `w`). A near clip is camera-only
/// and needs the camera; an irradiance pass has none and keeps `view` zero.
fn frame_view(frame: &mut GpuFrame, lighting: &Lighting, camera: Option<&Camera>) {
    if let Some(c) = &lighting.look.clip {
        let ok = c.min.iter().chain(c.max.iter()).all(|v| v.is_finite());
        if ok {
            frame.flags |= FRAME_CLIP;
            frame.clip_min = [c.min[0] as f32, c.min[1] as f32, c.min[2] as f32, 0.0];
            frame.clip_max = [c.max[0] as f32, c.max[1] as f32, c.max[2] as f32, 0.0];
        }
    }
    if let (Some(camera), Some(near)) = (camera, lighting.look.near_clip) {
        let f = crate::camera::forward(camera);
        if near.is_finite() && near > 0.0 && f.x.is_finite() && f.y.is_finite() && f.z.is_finite() {
            frame.view = [f.x as f32, f.y as f32, f.z as f32, near as f32];
        }
    }
}

/// Look: sets the resolve's tone code (`look[0]` = `opts.tone_map`, one of `exposure::TONE_*`) and,
/// when a finite Lambert albedo is given (`opts.lambert`, else `lighting.lambert`), `FRAME_LAMBERT`.
/// The material override itself is CPU-side (`scene_gpu::apply_lambert`, called by `new` and `irradiance`).
fn frame_look(frame: &mut GpuFrame, lighting: &Lighting, opts: &PathOptions) {
    frame.look[0] = match opts.tone_map {
        crate::exposure::TONE_ACES | crate::exposure::TONE_HABLE | crate::exposure::TONE_NONE => opts.tone_map,
        _ => crate::exposure::TONE_ACES,
    };
    if lambert_albedo(lighting, opts).is_some() {
        frame.flags |= super::scene_gpu::FRAME_LAMBERT;
    }
}

/// The finite Lambert albedo in force: the path options' first, then the lighting's.
fn lambert_albedo(lighting: &Lighting, opts: &PathOptions) -> Option<f32> {
    opts.lambert.or(lighting.lambert).filter(|a| a.is_finite())
}

fn invert_mat4(m: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    // Standard 4x4 matrix inversion via cofactors.
    let a = m;
    let b00 = a[0][0] * a[1][1] - a[0][1] * a[1][0];
    let b01 = a[0][0] * a[1][2] - a[0][2] * a[1][0];
    let b02 = a[0][0] * a[1][3] - a[0][3] * a[1][0];
    let b03 = a[0][1] * a[1][2] - a[0][2] * a[1][1];
    let b04 = a[0][1] * a[1][3] - a[0][3] * a[1][1];
    let b05 = a[0][2] * a[1][3] - a[0][3] * a[1][2];
    let b06 = a[2][0] * a[3][1] - a[2][1] * a[3][0];
    let b07 = a[2][0] * a[3][2] - a[2][2] * a[3][0];
    let b08 = a[2][0] * a[3][3] - a[2][3] * a[3][0];
    let b09 = a[2][1] * a[3][2] - a[2][2] * a[3][1];
    let b10 = a[2][1] * a[3][3] - a[2][3] * a[3][1];
    let b11 = a[2][2] * a[3][3] - a[2][3] * a[3][2];

    let det = b00 * b11 - b01 * b10 + b02 * b09 + b03 * b08 - b04 * b07 + b05 * b06;
    if !det.is_finite() || det.abs() < 1e-12 {
        return [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    }
    let inv = 1.0 / det;
    let mut out = [[0.0f32; 4]; 4];
    out[0][0] = (a[1][1] * b11 - a[1][2] * b10 + a[1][3] * b09) * inv;
    out[0][1] = (a[0][2] * b10 - a[0][1] * b11 - a[0][3] * b09) * inv;
    out[0][2] = (a[3][1] * b05 - a[3][2] * b04 + a[3][3] * b03) * inv;
    out[0][3] = (a[2][2] * b04 - a[2][1] * b05 - a[2][3] * b03) * inv;
    out[1][0] = (a[1][2] * b08 - a[1][0] * b11 - a[1][3] * b07) * inv;
    out[1][1] = (a[0][0] * b11 - a[0][2] * b08 + a[0][3] * b07) * inv;
    out[1][2] = (a[3][2] * b02 - a[3][0] * b05 - a[3][3] * b01) * inv;
    out[1][3] = (a[2][0] * b05 - a[2][2] * b02 + a[2][3] * b01) * inv;
    out[2][0] = (a[1][0] * b10 - a[1][1] * b08 + a[1][3] * b06) * inv;
    out[2][1] = (a[0][1] * b08 - a[0][0] * b10 - a[0][3] * b06) * inv;
    out[2][2] = (a[3][0] * b04 - a[3][1] * b02 + a[3][3] * b00) * inv;
    out[2][3] = (a[2][1] * b02 - a[2][0] * b04 - a[2][3] * b00) * inv;
    out[3][0] = (a[1][1] * b07 - a[1][0] * b09 - a[1][2] * b06) * inv;
    out[3][1] = (a[0][0] * b09 - a[0][1] * b07 + a[0][2] * b06) * inv;
    out[3][2] = (a[3][1] * b01 - a[3][0] * b03 - a[3][2] * b00) * inv;
    out[3][3] = (a[2][0] * b03 - a[2][1] * b01 + a[2][2] * b00) * inv;
    out
}

/// Irradiance (linear RGB lux; `super::luminance` of it is the illuminance) at each probe
/// (`[point, unit normal]`) from the scene's lights, `lighting`'s sun and sky and, with
/// `opts.bounces > 0`, bounced light, averaged over `opts.spp` samples with `opts.seed`. At most
/// 4096 probes.
pub fn irradiance(
    gpu: &ComputeGpu,
    scene: &Scene3d,
    lighting: &Lighting,
    ground: bool,
    probes: &[[[f64; 3]; 2]],
    opts: &PathOptions,
) -> Result<Vec<[f32; 3]>, String> {
    guarded(gpu, Some(scene), || irradiance_at(gpu, scene, lighting, ground, probes, opts))
}

/// Run `work` on `gpu`; an error the device raised meanwhile, or its loss, is the result's.
fn guarded<T>(gpu: &ComputeGpu, scene: Option<&Scene3d>, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let watch = Watch::on(&gpu.device);
    let done = work();
    match watch.end().map(|f| f.explain(scene)).or_else(|| lost(&gpu.device)) {
        Some(why) => Err(why),
        None => done,
    }
}

fn irradiance_at(
    gpu: &ComputeGpu,
    scene: &Scene3d,
    lighting: &Lighting,
    ground: bool,
    probes: &[[[f64; 3]; 2]],
    opts: &PathOptions,
) -> Result<Vec<[f32; 3]>, String> {
    if probes.len() > 4096 {
        return Err(format!("{} probes exceeds the 4096 limit", probes.len()));
    }
    if opts.spp == 0 {
        return Err("spp must be at least 1".into());
    }

    let copies = Copies::of(scene, opts.worth_sharing);
    // Light at a point needs no fine detail: small images keep the colour of the bounce and the holes.
    let budget = MapBudget::of(gpu).at_most(PROBE_TEXTURE_EDGE);
    let MappedScene { gpu: mut gpu_scene, maps, .. } = MappedScene::build(gpu, scene, ground, opts.furnace, budget, &copies)?;
    if opts.furnace.is_none() {
        if let Some(a) = lambert_albedo(lighting, opts) {
            super::scene_gpu::apply_lambert(&mut gpu_scene, a);
        }
    }
    // As before, irradiance applies the sun whenever `lighting` has one, furnace or not.
    let mut lit = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
    frame_lighting(&mut lit, &mut gpu_scene.ies, lighting, None, opts);
    if gpu_scene.tex != [0; 4] {
        lit.tex = gpu_scene.tex;
        lit.flags |= super::scene_gpu::FRAME_NORMAL_MAPS;
    }
    gpu_scene.fits(scene, &gpu.device.limits())?;
    let buffers = SceneBuffers { maps, ..upload_scene(gpu, &gpu_scene) };
    let pipelines = PtPipelines::shared(gpu, None)?;
    let extras = Extras { copies: !gpu_scene.copies.is_empty(), lamps: gpu_scene.has_lamps(), ..Default::default() };
    let pipeline = if extras == Extras::default() { pipelines.irradiance.clone() } else { pipelines.with(gpu, None, "irradiance_main", extras)? };

    let gpu_probes: Vec<GpuProbe> = probes
        .iter()
        .map(|[point, normal]| GpuProbe {
            point: [point[0] as f32, point[1] as f32, point[2] as f32],
            _a: 0.0,
            normal: [normal[0] as f32, normal[1] as f32, normal[2] as f32],
            _b: 0.0,
            ..Default::default()
        })
        .collect();

    let n = gpu_probes.len().max(1);
    let d = &gpu.device;

    // Accumulate over passes of 64 samples.
    let accum_size = (n * 16) as u64;
    let accum = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pt irr accum"),
        size: accum_size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let aov = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pt irr aov"),
        size: (n * 16) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let probe_buf = d.filled(&wgpu::util::BufferInitDescriptor {
        label: Some("pt irr probes"),
        contents: bytemuck::cast_slice(&gpu_probes),
        usage: wgpu::BufferUsages::STORAGE,
    });

    let mut sample_base = 0u32;
    let mut remaining = opts.spp;
    while remaining > 0 {
        let this_pass = remaining.min(64);
        let frame = GpuFrame {
            inv_view_proj: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
            size: [1, 1],
            sample_base,
            seed: opts.seed,
            bounces: opts.bounces,
            light_count: gpu_scene.lights.len() as u32,
            spp_this_pass: this_pass,
            probe_count: gpu_probes.len() as u32,
            ..lit
        };

        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let frame_buf = d.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("pt irr frame"),
            contents: bytemuck::bytes_of(&frame),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind = buffers.bind_group(d, &pipelines.kernel_layout, "pt irradiance", [&frame_buf, &accum, &aov, &probe_buf]);
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt irradiance") });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("pt irradiance"), timestamp_writes: None });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups((n as u32).div_ceil(64), 1, 1);
        }
        let index = gpu.queue.submit([enc.finish()]);
        if let Some(e) = futures::executor::block_on(scope.pop()) {
            return Err(format!("irradiance dispatch: {e}"));
        }
        super::passes::wait(d, index, "a pass over the probes")?;
        sample_base += this_pass;
        remaining -= this_pass;
    }

    // Read back accum.
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pt irr read"),
        size: accum_size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt irr read") });
    enc.copy_buffer_to_buffer(&accum, 0, &read, 0, accum_size);
    let index = gpu.queue.submit([enc.finish()]);
    let slice = read.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    super::passes::wait(d, index, "a readback")?;
    rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let out: Vec<[f32; 4]> = {
        let view = slice.get_mapped_range().map_err(|e| e.to_string())?;
        bytemuck::cast_slice(&view).to_vec()
    };
    read.unmap();

    let spp = opts.spp as f32;
    let result: Vec<[f32; 3]> = out.into_iter().take(probes.len()).map(|v| [v[0] / spp, v[1] / spp, v[2] / spp]).collect();
    Ok(result)
}

/// A `GpuScene` in storage buffers (an empty list becomes one zeroed element: bindings cannot be empty).
pub struct SceneBuffers {
    pub nodes: wgpu::Buffer,
    pub tris: wgpu::Buffer,
    pub materials: wgpu::Buffer,
    pub lights: wgpu::Buffer,
    pub ies: wgpu::Buffer,
    /// The material images (one white texel each without any).
    pub maps: MapTextures,
    /// The scene has copies, which its kernel must know.
    pub copies: bool,
}

impl SceneBuffers {
    /// Group 0 of the kernel over the scene and `[frame, accum, aov, probes]`.
    pub fn bind_group(&self, d: &wgpu::Device, layout: &wgpu::BindGroupLayout, label: &str, pass: [&wgpu::Buffer; 4]) -> wgpu::BindGroup {
        let [frame, accum, aov, probes] = pass;
        let buffers = [frame, &self.nodes, &self.tris, &self.materials, &self.lights, &self.ies, accum, aov, probes];
        let mut entries: Vec<_> =
            buffers.iter().enumerate().map(|(k, b)| wgpu::BindGroupEntry { binding: k as u32, resource: b.as_entire_binding() }).collect();
        entries.extend([
            wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&self.maps.colour) },
            wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&self.maps.data) },
            wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::Sampler(&self.maps.sampler) },
            wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::TextureView(&self.maps.sky) },
        ]);
        d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries: &entries })
    }
}

/// Largest material image the irradiance probes trace with (pixels a side).
const PROBE_TEXTURE_EDGE: u32 = 256;

/// A scene's buffers with its material images, as large as the budget and the device allow.
pub(super) struct MappedScene {
    pub gpu: GpuScene,
    pub maps: MapTextures,
    /// Pixels a side of the larger array, 0 without images.
    pub edge: u32,
    /// Why images are smaller than they are, or left out.
    pub note: Option<String>,
}

impl MappedScene {
    /// Build `scene` ([`build_fitting`]) with its images, the geometry of `copies` held once; an error in
    /// words when the device has no room for it. A furnace has no images; those the device has no room
    /// for leave their materials' mean colour, roughness and metalness.
    pub fn build(
        gpu: &ComputeGpu,
        scene: &Scene3d,
        ground: bool,
        furnace: Option<super::Furnace>,
        budget: MapBudget,
        copies: &Copies,
    ) -> Result<Self, String> {
        let limits = gpu.device.limits();
        let bare = |note| {
            let built = build_fitting(scene, ground, furnace, &MapPlan::default(), copies, &limits)?;
            Ok(MappedScene { gpu: built, maps: MapTextures::none(gpu), edge: 0, note })
        };
        if furnace.is_some() {
            return bare(None);
        }
        let mut plan = MapPlan::of(scene, scene.meshes.iter().chain(&scene.horizon).map(|m| m.material.as_str()), budget);
        if plan.is_empty() {
            return bare(plan.note());
        }
        let mapped = build_fitting(scene, ground, None, &plan, copies, &limits)?;
        if mapped.tex[3] == 0 && !mapped.tris.is_empty() {
            return bare(Some("the scene has too many textured triangles: its material images are drawn as their mean".into()));
        }
        match MapTextures::upload(gpu, scene, &mut plan) {
            Some(maps) => Ok(MappedScene { gpu: mapped, maps, edge: plan.colour_edge.max(plan.data_edge), note: plan.note() }),
            None => bare(Some("the device has no memory for material images: they are drawn as their mean".into())),
        }
    }
}

/// The unit camera ray through the centre of pixel (x, y) of a w x h still: the kernel's primary ray (kernel.wgsl
/// `trace_main`) without its jitter. Straight up when the matrix gives no direction.
fn pixel_ray(inv_vp: &[[f32; 4]; 4], x: u32, y: u32, w: u32, h: u32) -> [f32; 3] {
    let ndc_x = 2.0 * (f64::from(x) + 0.5) / f64::from(w.max(1)) - 1.0;
    let ndc_y = 1.0 - 2.0 * (f64::from(y) + 0.5) / f64::from(h.max(1));
    // Column-major, as WGSL reads it: out[r] = sum over c of m[c][r] * v[c].
    let at = |z: f64| {
        let v = [ndc_x, ndc_y, z, 1.0];
        let mut o = [0.0f64; 4];
        for (c, vc) in v.iter().enumerate() {
            for (r, or) in o.iter_mut().enumerate() {
                *or += f64::from(inv_vp[c][r]) * vc;
            }
        }
        [o[0] / o[3], o[1] / o[3], o[2] / o[3]]
    };
    let (near, far) = (at(0.0), at(1.0));
    let d = [far[0] - near[0], far[1] - near[1], far[2] - near[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !(len.is_finite() && len > 0.0) {
        return [0.0, 0.0, 1.0];
    }
    [(d[0] / len) as f32, (d[1] / len) as f32, (d[2] / len) as f32]
}

fn storage<T: Copy + Pod + Default>(d: &wgpu::Device, label: &str, items: &[T]) -> wgpu::Buffer {
    let one = [T::default()];
    let data: &[T] = if items.is_empty() { &one } else { items };
    d.filled(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(data),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    })
}

/// Upload `scene` to `gpu`, without material images.
pub fn upload_scene(gpu: &ComputeGpu, scene: &GpuScene) -> SceneBuffers {
    let d = &gpu.device;
    SceneBuffers {
        nodes: storage(d, "pt nodes", &scene.nodes),
        tris: storage(d, "pt tris", &scene.tris),
        materials: storage(d, "pt materials", &scene.materials),
        lights: storage(d, "pt lights", &scene.lights),
        ies: storage(d, "pt ies", &scene.ies),
        maps: MapTextures::none(gpu),
        copies: !scene.copies.is_empty(),
    }
}

/// Dispatch the kernel module's `entry` (a `@workgroup_size(64)` entry over `frame.probe_count`
/// probes, e.g. `traverse_test_main`, `irradiance_main`, or a test entry a segment adds) once with
/// `frame` and `probes`, and read back `accum[0..probes.len()]` (zeroed before the dispatch).
/// The entry's pipeline is built on the first call and kept on the device (`ComputeGpu::entry_pipelines`;
/// `rq_entry_pipelines` for [`run_entry_rq`]).
pub fn run_entry(gpu: &ComputeGpu, buffers: &SceneBuffers, entry: &str, frame: &GpuFrame, probes: &[GpuProbe]) -> Result<Vec<[f32; 4]>, String> {
    run_entry_on(gpu, buffers, entry, frame, probes, None)
}

/// [`run_entry`] on the ray-query kernel module, with `scene`'s acceleration structure bound as group 1
/// (tests of the ray-query traversal against `trace_cpu`). Needs a device with ray queries.
#[cfg(test)]
pub(crate) fn run_entry_rq(
    gpu: &ComputeGpu,
    scene: &super::scene_gpu::GpuScene,
    buffers: &SceneBuffers,
    entry: &str,
    frame: &GpuFrame,
    probes: &[GpuProbe],
) -> Result<Vec<[f32; 4]>, String> {
    run_entry_on(gpu, buffers, entry, frame, probes, Some(scene))
}

fn run_entry_on(
    gpu: &ComputeGpu,
    buffers: &SceneBuffers,
    entry: &str,
    frame: &GpuFrame,
    probes: &[GpuProbe],
    rq_scene: Option<&super::scene_gpu::GpuScene>,
) -> Result<Vec<[f32; 4]>, String> {
    let d = &gpu.device;
    let n = probes.len().max(1);
    let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
    // The device's own pipelines (built once): only their kernel layout is used here.
    let pipelines = super::shaders::PtPipelines::shared(gpu, None)?;
    // With a ray-query scene: the rq module, its two-group layout and the scene's TLAS as group 1.
    let rq = match rq_scene {
        Some(scene) => {
            let build = RqBuild::build(gpu, scene).ok_or("no acceleration structure for this scene (empty, or no ray queries)")?;
            Some((build, RqPtPipelines::shared(gpu, None)?))
        }
        None => None,
    };
    let kernel_layout = rq.as_ref().map_or(&pipelines.kernel_layout, |(_, p)| &p.kernel_bind_group_layout);
    // An entry is built once per device and kept after a dispatch that raised no validation error:
    // the plain kernel's and the ray-query kernel's each in their own map (the ray-query layouts are
    // the device's shared ones, so a kept pipeline fits every later call's bind groups).
    let kept_entries = if rq.is_some() { &gpu.rq_entry_pipelines } else { &gpu.entry_pipelines };
    let kept = kept_entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(entry).cloned();
    let fresh = kept.is_none();
    let pipeline = match kept {
        _ if buffers.copies && rq.is_none() => pipelines.with(gpu, None, entry, Extras::COPIES)?,
        Some(p) => p,
        None => {
            let label = if rq.is_some() { "pt-rq-kernel" } else { "pt-kernel" };
            let module = crate::shader_registry::module(d, label).ok_or_else(|| format!("the {label} shader cannot be made"))?;
            let plain_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("pt test"),
                bind_group_layouts: &[Some(&pipelines.kernel_layout)],
                immediate_size: 0,
            });
            let layout = rq.as_ref().map_or(&plain_layout, |(_, p)| &p.rq_pipeline_layout);
            d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: if rq.is_some() { Extras::COPIES.options() } else { Default::default() },
                cache: None,
            })
        }
    };
    let frame_buf = d.filled(&wgpu::util::BufferInitDescriptor {
        label: Some("pt frame"),
        contents: bytemuck::bytes_of(frame),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let aov = storage(d, "pt aov", &[[0.0f32; 4]; 2]);
    let probe_buf = storage(d, "pt probes", probes);
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pt read"),
        size: (n * 32) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    // Buffers start zeroed. The trace kernel appends the luminance-squared moment to a second
    // per-pixel block, so the accumulator covers both the colour sum and the variance guide.
    let accum_src = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pt accum"),
        size: (n * 32) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let bind = buffers.bind_group(d, kernel_layout, "pt test", [&frame_buf, &accum_src, &aov, &probe_buf]);
    let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt test") });
    {
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some(entry), timestamp_writes: None });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind, &[]);
        let acc = rq.as_ref().map(|(build, p)| {
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pt test acc"),
                layout: &p.acc_bind_group_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: build.tlas.as_binding() }],
            })
        });
        if let Some(acc) = acc.as_ref() {
            pass.set_bind_group(1, acc, &[]);
        }
        pass.dispatch_workgroups((n as u32).div_ceil(64), 1, 1);
    }
    enc.copy_buffer_to_buffer(&accum_src, 0, &read, 0, (n * 32) as u64);
    let index = gpu.queue.submit([enc.finish()]);
    if let Some(e) = futures::executor::block_on(scope.pop()) {
        return Err(e.to_string());
    }
    if fresh && (rq.is_some() || !buffers.copies) {
        kept_entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(entry.to_string(), pipeline.clone());
    }
    let slice = read.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    super::passes::wait(d, index, "a kernel entry")?;
    rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let out: Vec<[f32; 4]> = {
        let view = slice.get_mapped_range().map_err(|e| e.to_string())?;
        bytemuck::cast_slice(&view).to_vec()
    };
    read.unmap();
    Ok(out.into_iter().take(probes.len()).collect())
}

#[cfg(test)]
mod tests {
    use super::super::scene_gpu::{FRAME_ENV, FRAME_LAMBERT};
    use super::super::*;
    use super::*;
    use crate::backdrop::CLEAR_RGB;
    use crate::camera::{Camera, Orbit};
    use crate::lit_frame::Lighting;
    use crate::types::{ArchId, Mesh, Scene3d};
    use cadcraft_doc::arch::backdrop::Backdrop;
    use cadcraft_geom::{Vec2, Vec3};

    fn floor() -> Mesh {
        let mut m = Mesh::new("floor", ArchId(1));
        let r = [Vec2::new(-8.0, -8.0), Vec2::new(8.0, -8.0), Vec2::new(8.0, 8.0), Vec2::new(-8.0, 8.0)];
        m.push_prism(&r, -0.1, 0.0);
        m
    }

    fn scene() -> Scene3d {
        let m = floor();
        Scene3d { bounds: m.bounds(), meshes: vec![m], lights: Vec::new(), ..Default::default() }
    }

    fn camera() -> Camera {
        Camera::Orbit(Orbit::at_origin(0.0, 30.0, 20.0, 45.0))
    }

    /// The software adapter's device with ray queries asked for (llvmpipe has them); `None` (the test skips)
    /// when there is no compute device, `ray_query` false when the adapter offers none.
    fn compute_rq() -> Option<ComputeGpu> {
        let gpu = crate::gputest::shared_compute_rq();
        if gpu.is_none() {
            eprintln!("SKIP: no compute device");
        }
        gpu
    }

    fn compute() -> Option<ComputeGpu> {
        let gpu = crate::gputest::shared_compute();
        if gpu.is_none() {
            eprintln!("SKIP: no compute device");
        }
        gpu
    }

    #[test]
    fn variance_of_mean_of_four_samples() {
        assert!(
            (PathTracer::variance_of_mean([1.0, 1.0, 1.0, 4.0], 1.0) - 0.046875).abs() <= 1e-6,
            "{:?}",
            PathTracer::variance_of_mean([1.0, 1.0, 1.0, 4.0], 1.0)
        );
        assert!(PathTracer::variance_of_mean([2.0, 2.0, 2.0, 4.0], 1.0).abs() <= 1e-6, "constant pixel is variance 0");
        assert!(PathTracer::variance_of_mean([0.0, 0.0, 0.0, 0.0], 1.0).is_finite(), "w = 0 is treated as one sample");
    }

    #[test]
    fn variance_of_mean_handles_edge_cases() {
        // All zeros
        assert_eq!(PathTracer::variance_of_mean([0.0, 0.0, 0.0, 4.0], 0.0), 0.0);
        // Large values stay finite
        let v = PathTracer::variance_of_mean([1e6, 1e6, 1e6, 4.0], 1e12);
        assert!(v.is_finite());
        // sum_sq too small: variance clamps to 0, not negative
        let v = PathTracer::variance_of_mean([1.0, 1.0, 1.0, 4.0], 0.2);
        assert_eq!(v, 0.0, "negative variance clamps to 0");
        // NaN luminance components
        let v = PathTracer::variance_of_mean([f32::NAN, 0.0, 0.0, 4.0], 1.0);
        assert!(v.is_finite(), "NaN radiance gives finite variance");
    }

    #[test]
    fn variance_of_mean_f32_max_returns_zero() {
        // f32::MAX luminance squared overflows f32 to inf; the clamp must return 0.0
        // (a finite, well-defined value) rather than NaN or -inf leaking through.
        assert_eq!(PathTracer::variance_of_mean([f32::MAX, f32::MAX, f32::MAX, 1.0], f32::MAX), 0.0, "tri-channel f32::MAX, n=1");
        assert_eq!(PathTracer::variance_of_mean([f32::MAX, 0.0, 0.0, 1.0], f32::MAX), 0.0, "single-channel f32::MAX, n=1");
        assert_eq!(PathTracer::variance_of_mean([f32::MAX, f32::MAX, 0.0, 4.0], f32::MAX), 0.0, "two-channel f32::MAX, n=4");
    }

    #[test]
    fn metered_scale_keeps_the_legacy_night() {
        let lum = vec![0.0, 1.0, 100.0, 1e-3];
        let hit = vec![true, false, true, false];
        assert_eq!(PathTracer::metered_scale(&lum, &hit, false, false, true, 0.01), 0.01);
        assert_eq!(PathTracer::metered_scale(&[], &[], false, false, true, 0.01), 0.01);
    }

    #[test]
    fn metered_scale_meters_a_moonlit_ground() {
        let lum = vec![0.1 / std::f32::consts::PI * 0.25; 64];
        let hit = vec![true; 64];
        let got = PathTracer::metered_scale(&lum, &hit, false, true, false, 0.01);
        assert!((got - 22.6195).abs() < 0.005 * 22.6195, "moonlit ground exposure {got}");
    }

    #[test]
    fn metered_scale_stops_an_unlit_night_at_ev_minus_6() {
        let lum = vec![0.0; 64];
        let hit = vec![true; 64];
        assert_eq!(PathTracer::metered_scale(&lum, &hit, false, true, false, 0.01), crate::exposure::NIGHT_AUTO_MAX);
    }

    #[test]
    fn metered_scale_meters_a_backdrop_only_frame() {
        let lum = vec![2.0; 64];
        let hit = vec![false; 64];
        let env = PathTracer::metered_scale(&lum, &hit, true, true, true, 0.01);
        assert!((env - 0.09).abs() < 1e-6, "backdrop env exposure {env}");
        assert_eq!(PathTracer::metered_scale(&lum, &hit, true, true, false, 0.01), crate::pathtrace::DAY_EXPOSURE);
        let hit = vec![true; 64];
        let lum = vec![1591.5; 64];
        let got = PathTracer::metered_scale(&lum, &hit, true, true, false, 0.01);
        assert!((got - 1.131e-4).abs() < 1e-6, "daylit hits exposure {got}");
    }

    #[test]
    fn metered_scale_handles_mismatched_lengths() {
        // lum longer than hit: uses the shorter (5), no panic
        let lum = vec![1.0f32; 10];
        let hit = vec![true; 5];
        let got = PathTracer::metered_scale(&lum, &hit, true, false, false, 0.01);
        assert!(got.is_finite() && got > 0.0, "lum longer: {got}");

        // hit longer than lum: uses the shorter (5), no panic
        let lum = vec![1.0f32; 5];
        let hit = vec![true; 10];
        let got = PathTracer::metered_scale(&lum, &hit, true, false, false, 0.01);
        assert!(got.is_finite() && got > 0.0, "hit longer: {got}");
    }

    #[test]
    fn metered_scale_treats_non_finite_as_zero() {
        let lum = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 1.0];
        let hit = vec![true; 5];
        let got = PathTracer::metered_scale(&lum, &hit, true, false, false, 0.01);
        // Four pixels treated as 0.0 (non-finite or negative), one as 1.0
        let lavg = ((4.0 * (1e-4_f64).ln() + (1e-4_f64 + 1.0).ln()) / 5.0).exp() as f32;
        let want = crate::exposure::auto_scale(Some(lavg), true, false);
        assert!((got - want).abs() < 1e-6, "non-finite treated as zero: {got} vs {want}");
    }

    #[test]
    fn metered_scale_empty_slices() {
        let got = PathTracer::metered_scale(&[], &[], true, false, false, 0.01);
        assert_eq!(got, crate::pathtrace::DAY_EXPOSURE, "empty slices: {got}");
    }

    #[test]
    fn metered_scale_mixed_hits_and_misses() {
        let lum = vec![1.0f32, 2.0, 3.0];
        let hit = vec![true, false, true];
        let got = PathTracer::metered_scale(&lum, &hit, true, false, false, 0.01);
        // Only indices 0 and 2 are hit
        let lavg = ((1e-4_f64 + 1.0).ln() + (1e-4_f64 + 3.0).ln()) / 2.0;
        let lavg = lavg.exp() as f32;
        let want = crate::exposure::auto_scale(Some(lavg), true, false);
        assert!((got - want).abs() < 1e-6, "mixed hits: {got} vs {want}");
    }

    #[test]
    fn metered_scale_env_visible_no_positive_luminance() {
        // No hit pixels, env_visible true, but all luminances are zero or non-finite
        let lum = vec![0.0f32, f32::NAN, -1.0];
        let hit = vec![false, false, false];
        let got = PathTracer::metered_scale(&lum, &hit, true, false, true, 0.01);
        // Falls through to auto_scale(None, true, false)
        assert_eq!(got, crate::pathtrace::DAY_EXPOSURE, "no positive lum with env visible: {got}");
    }

    #[test]
    fn metered_scale_huge_luminance() {
        let lum = vec![1e10f32];
        let hit = vec![true];
        let got = PathTracer::metered_scale(&lum, &hit, true, false, false, 0.01);
        // Should not overflow or panic
        assert!(got.is_finite() && got > 0.0, "huge lum: {got}");
    }

    #[test]
    fn run_entry_reads_back_a_probe_per_ray() {
        let Some(gpu) = compute() else { return };
        let buffers = upload_scene(&gpu, &GpuScene::default());
        let probes = vec![GpuProbe { normal: [0.0, 0.0, 1.0], ..Default::default() }; 3];
        let frame = GpuFrame { probe_count: 3, ..Default::default() };
        match run_entry(&gpu, &buffers, "traverse_test_main", &frame, &probes) {
            Ok(out) => {
                assert_eq!(out.len(), 3);
                assert!(out.iter().all(|h| h[0] < 0.0), "an empty scene misses every ray: {out:?}");
            }
            Err(e) => assert!(false, "{e}"),
        }
    }

    /// Run `opts` on the floor to the end: (the radiance stats' mean, the resolved image's mean byte).
    fn finished(gpu: &ComputeGpu, opts: &PathOptions) -> (f32, f64) {
        let mut t = PathTracer::new(gpu, &scene(), &camera(), &Lighting::default(), false, (16, 16), opts, None).unwrap();
        loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => {
                    let rgb: Vec<f64> = rgba.chunks_exact(4).flat_map(|p| p[..3].iter().map(|&c| f64::from(c))).collect();
                    let mean = t.stats().radiance.expect("radiance stats").mean;
                    return (mean, rgb.iter().sum::<f64>() / rgb.len() as f64);
                }
                other => panic!("the render ended {other:?}"),
            }
        }
    }

    #[test]
    fn radiance_stats_do_not_grow_with_the_sample_count() {
        let Some(gpu) = compute() else { return };
        let (four, _) = finished(&gpu, &PathOptions { spp: 4, denoise: false, ..Default::default() });
        let (sixteen, _) = finished(&gpu, &PathOptions { spp: 16, denoise: false, ..Default::default() });
        assert!(four > 0.0, "the floor is lit: {four}");
        let ratio = sixteen / four;
        assert!((0.8..=1.25).contains(&ratio), "the stats are per-sample means: spp 4 {four}, spp 16 {sixteen}");
    }

    #[test]
    fn the_denoised_still_keeps_the_raw_brightness() {
        let Some(gpu) = compute() else { return };
        let (_, raw) = finished(&gpu, &PathOptions { spp: 16, denoise: false, ..Default::default() });
        let (_, denoised) = finished(&gpu, &PathOptions { spp: 16, denoise: true, ..Default::default() });
        assert!(raw > 5.0 && raw < 250.0, "the raw floor is neither black nor white: {raw}");
        assert!((denoised - raw).abs() <= 0.15 * raw, "denoising keeps the brightness: raw {raw:.1}, denoised {denoised:.1}");
    }

    #[test]
    fn steps_accumulate_to_the_target_spp() {
        let Some(gpu) = compute() else { return };
        let opts = PathOptions { spp: 10, spp_per_step: 4, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (16, 16), &opts, None).unwrap();
        let mut steps = 0;
        while matches!(t.step(&gpu), PathStatus::Running { .. }) {
            steps += 1;
            assert!(steps < 20, "too many steps");
        }
        assert_eq!(steps, 3, "spp 10, spp_per_step 4 -> 3 steps");
        assert_eq!(t.stats().spp_done, 10);
    }

    #[test]
    fn progress_rises_and_ends_done() {
        let Some(gpu) = compute() else { return };
        let opts = PathOptions { spp: 8, spp_per_step: 2, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        let mut last_progress = 0.0f32;
        loop {
            let s = t.step(&gpu);
            match s {
                PathStatus::Running { progress, .. } => {
                    assert!(progress > last_progress, "progress must rise");
                    last_progress = progress;
                }
                PathStatus::Done { .. } => break,
                other => panic!("unexpected status: {other:?}"),
            }
        }
        assert!((last_progress - 1.0).abs() < 1e-6 || last_progress >= 0.99, "final progress {last_progress}");
    }

    #[test]
    fn cancel_stops_at_the_next_step() {
        let Some(gpu) = compute() else { return };
        let opts = PathOptions { spp: 100, spp_per_step: 1, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        t.step(&gpu);
        t.cancel();
        let s = t.step(&gpu);
        assert!(matches!(s, PathStatus::Cancelled), "expected Cancelled, got {s:?}");
    }

    #[test]
    fn the_same_seed_gives_the_same_bytes() {
        let Some(gpu) = compute() else { return };
        let opts = PathOptions { spp: 4, spp_per_step: 4, seed: 42, denoise: false, ..Default::default() };
        let mut t1 = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        loop {
            match t1.step(&gpu) {
                PathStatus::Done { rgba, .. } => {
                    let mut t2 = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
                    loop {
                        match t2.step(&gpu) {
                            PathStatus::Done { rgba: rgba2, .. } => {
                                assert_eq!(rgba, rgba2, "same seed must give same bytes");
                                return;
                            }
                            PathStatus::Running { .. } => {}
                            other => panic!("unexpected: {other:?}"),
                        }
                    }
                }
                PathStatus::Running { .. } => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
    }

    #[test]
    fn snapshots_are_kept_at_their_spp() {
        let Some(gpu) = compute() else { return };
        let opts = PathOptions { spp: 8, spp_per_step: 2, snapshots: vec![2, 6], denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        loop {
            match t.step(&gpu) {
                PathStatus::Done { .. } => break,
                PathStatus::Running { .. } => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
        let stats = t.stats();
        assert_eq!(stats.snapshots.len(), 2, "two snapshots kept");
        assert_eq!(stats.snapshots[0].0, 2, "first snapshot at spp 2");
        assert_eq!(stats.snapshots[1].0, 6, "second snapshot at spp 6");
    }

    #[test]
    fn irradiance_answers_per_probe() {
        let Some(gpu) = compute() else { return };
        let probes = vec![[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]], [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]];
        let opts = PathOptions { spp: 4, ..Default::default() };
        match irradiance(&gpu, &scene(), &Lighting::default(), false, &probes, &opts) {
            Ok(out) => {
                assert_eq!(out.len(), 2, "one value per probe");
            }
            Err(e) => panic!("irradiance failed: {e}"),
        }
    }

    #[test]
    fn options_out_of_range_are_refused() {
        let Some(gpu) = compute() else { return };
        let s = scene();
        let c = camera();
        let l = Lighting::default();
        let size = (8, 8);

        // spp 0
        let opts = PathOptions { spp: 0, ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "spp 0 refused");

        // spp too large
        let opts = PathOptions { spp: MAX_SPP + 1, ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "spp > MAX_SPP refused");

        // bounces too large
        let opts = PathOptions { bounces: super::super::MAX_BOUNCES + 1, ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "bounces > MAX refused");

        // spp_per_step 0
        let opts = PathOptions { spp_per_step: 0, ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "spp_per_step 0 refused");

        // snapshots not ascending
        let opts = PathOptions { spp: 10, snapshots: vec![5, 3], ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "non-ascending snapshots refused");

        // snapshot 0
        let opts = PathOptions { spp: 10, snapshots: vec![0], ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "snapshot 0 refused");

        // snapshot > spp
        let opts = PathOptions { spp: 5, snapshots: vec![10], ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "snapshot > spp refused");

        // too many snapshots
        let opts = PathOptions { spp: 100, snapshots: vec![1, 2, 3, 4, 5, 6, 7, 8, 9], ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "too many snapshots refused");

        // furnace albedo out of range
        let opts = PathOptions { furnace: Some(super::super::Furnace { albedo: 1.0, emission: 1.0, ..Default::default() }), ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "furnace albedo 1.0 refused");

        // furnace emission out of range
        let opts = PathOptions { furnace: Some(super::super::Furnace { albedo: 0.5, emission: 0.0, ..Default::default() }), ..Default::default() };
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, size, &opts, None).is_err(), "furnace emission 0 refused");

        // size 0
        let opts = PathOptions::default();
        assert!(PathTracer::new(&gpu, &s, &c, &l, false, (0, 8), &opts, None).is_err(), "size 0 refused");
    }

    fn render_to_rgba_stats(gpu: &ComputeGpu, opts: &PathOptions) -> (Vec<u8>, PathStats) {
        let s = scene();
        let c = camera();
        let l = Lighting::default();
        let mut t = PathTracer::new(&gpu, &s, &c, &l, false, (16, 16), opts, None).unwrap();
        loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => return (rgba, t.stats()),
                PathStatus::Cancelled => panic!("unexpected cancel"),
                PathStatus::Failed(e) => panic!("failed: {e}"),
            }
        }
    }

    /// A fixed-seed image, with `photo` flags forced on the frame after the tracer is built.
    fn seeded_image(gpu: &ComputeGpu, photo: u32) -> (Vec<u8>, PathStats) {
        let opts = PathOptions { spp: 8, spp_per_step: 4, seed: 7, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(gpu, &scene(), &camera(), &Lighting::default(), false, (16, 16), &opts, None).unwrap();
        t.frame.photo[0] |= photo;
        loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => return (rgba, t.stats()),
                other => panic!("unexpected: {other:?}"),
            }
        }
    }

    #[test]
    fn inert_hooks_keep_a_fixed_seed_image() {
        use super::super::scene_gpu::*;
        let Some(gpu) = compute() else { return };
        let (plain, stats) = seeded_image(&gpu, 0);
        assert_eq!(stats.clamp_loss, 0.0, "nothing is clamped");
        // Every flag on a stub changes nothing; adaptive sampling's own-count index equals the uniform one.
        let all = PHOTO_EDGES | PHOTO_MATERIALS | PHOTO_VARIATION | PHOTO_SUN_DISC | PHOTO_CLAMP | PHOTO_ADAPTIVE;
        let (flagged, _) = seeded_image(&gpu, all);
        assert_eq!(plain, flagged, "the hook stubs draw no random number and change no arithmetic");
        let (again, _) = seeded_image(&gpu, 0);
        assert_eq!(plain, again, "the same seed gives the same image");
    }

    #[test]
    fn uniform_render_reports_spp_stats_and_stop_samples() {
        let Some(gpu) = compute() else { return };
        let opts = PathOptions { spp: 8, spp_per_step: 4, denoise: false, ..Default::default() };
        let (_, stats) = render_to_rgba_stats(&gpu, &opts);
        assert_eq!(stats.stop, super::super::StopReason::Samples);
        assert_eq!((stats.spp_done, stats.spp_min, stats.spp_max), (8, 8, 8));
        assert_eq!(stats.spp_mean, 8.0);
        assert_eq!(stats.samples_total, 16 * 16 * 8);
        assert!(stats.seconds >= 0.0 && stats.seconds.is_finite());
        assert_eq!(stats.clamp_loss, 0.0);
        // A time budget already spent stops after the first pass, and says so.
        let spent = PathOptions { spp: 64, spp_per_step: 4, time_budget: Some(0.0), denoise: false, ..Default::default() };
        let (_, stats) = render_to_rgba_stats(&gpu, &spent);
        assert_eq!(stats.stop, super::super::StopReason::TimeBudget);
        // The first pass under a budget is one sample: it measures the speed.
        assert_eq!((stats.spp_done, stats.spp_min, stats.spp_max), (1, 1, 1));
        assert_eq!(stats.samples_total, 16 * 16);
    }

    #[test]
    fn learned_request_falls_back_to_the_filter_and_says_so() {
        use cadcraft_doc::arch::DenoiseMode;
        let Some(gpu) = compute() else { return };
        let learned = PathOptions { spp: 4, denoise: true, denoise_mode: DenoiseMode::Learned, ..Default::default() };
        let (_, stats) = render_to_rgba_stats(&gpu, &learned);
        // The learned denoiser runs where the device can; where it cannot, the filter stands in and says why.
        assert!(stats.denoised);
        assert_eq!(stats.denoiser == DenoiseMode::Filter, stats.denoise_fallback.is_some());
        let filter = PathOptions { denoise_mode: DenoiseMode::Filter, ..learned.clone() };
        let (_, stats) = render_to_rgba_stats(&gpu, &filter);
        assert_eq!((stats.denoiser, stats.denoise_fallback), (DenoiseMode::Filter, None));
        let none = PathOptions { denoise_mode: DenoiseMode::None, ..learned };
        let (_, stats) = render_to_rgba_stats(&gpu, &none);
        assert_eq!((stats.denoiser, stats.denoised, stats.denoise_fallback), (DenoiseMode::None, false, None));
    }

    /// Render `scene` to the end and return the image, the guides left in the AOV buffer and the flags.
    fn render_aov(gpu: &ComputeGpu, scene: &Scene3d, size: (u32, u32), opts: &PathOptions) -> (Vec<u8>, Vec<[f32; 4]>, u32) {
        let mut t = PathTracer::new(gpu, scene, &camera(), &Lighting::default(), false, size, opts, None).unwrap();
        let rgba = loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => break rgba,
                other => panic!("unexpected: {other:?}"),
            }
        };
        let bytes = u64::from(size.0 * size.1) * 32;
        let aov = bytemuck::cast_slice::<u8, [f32; 4]>(&t.read_buffer(gpu, &t.aov, bytes).unwrap()).to_vec();
        (rgba, aov, t.frame.photo[0])
    }

    #[test]
    fn aov_means_are_off_unless_learned() {
        use cadcraft_doc::arch::DenoiseMode;
        let Some(gpu) = compute() else { return };
        let size = (16, 16);
        let filter = PathOptions { spp: 8, spp_per_step: 4, seed: 7, denoise: true, denoise_mode: DenoiseMode::Filter, ..Default::default() };
        let (rgba, aov, photo) = render_aov(&gpu, &scene(), size, &filter);
        assert_eq!(photo & PHOTO_AOV_MEAN, 0, "the filter does not ask for averaged guides");
        // Today's expectation: the first sample's albedo, the material's own (the centre pixel is on the floor).
        let centre = 8 * 16 + 8;
        let albedo = super::super::scene_gpu::material_for("floor").albedo;
        for c in 0..3 {
            assert!((aov[2 * centre][c] - albedo[c]).abs() < 1e-6, "{:?} vs {albedo:?}", aov[2 * centre]);
        }
        assert!(aov[2 * centre][3] > 1.0 - 1e-6, "a hit carries 1 + roughness");
        let (rgba2, aov2, _) = render_aov(&gpu, &scene(), size, &filter);
        assert_eq!((&rgba, &aov), (&rgba2, &aov2), "the same seed gives the same guides and bytes");
        let none = PathOptions { denoise: false, ..filter.clone() };
        assert_eq!(render_aov(&gpu, &scene(), size, &none).1, aov, "the guides do not depend on the filter");
        // Learned: the guides are sums over the 8 samples; the hit flag and distance stay sample 0's.
        let learned = PathOptions { denoise_mode: DenoiseMode::Learned, ..filter };
        let (_, sums, photo) = render_aov(&gpu, &scene(), size, &learned);
        assert_eq!(photo & PHOTO_AOV_MEAN, PHOTO_AOV_MEAN);
        for c in 0..3 {
            assert!((sums[2 * centre][c] - 8.0 * albedo[c]).abs() < 1e-4, "{:?}", sums[2 * centre]);
        }
        assert_eq!(sums[2 * centre][3], aov[2 * centre][3]);
        assert_eq!(sums[2 * centre + 1][3], aov[2 * centre + 1][3]);
    }

    #[test]
    fn aov_mean_antialiases_an_edge() {
        use cadcraft_doc::arch::DenoiseMode;
        let Some(gpu) = compute() else { return };
        let (a, b) = (super::super::scene_gpu::material_for("floor").albedo, super::super::scene_gpu::material_for("brick").albedo);
        assert_ne!(a, b, "the two surfaces need different albedos");
        // Two coloured slabs meeting at x = 0, which runs through the middle of the image.
        let mut left = Mesh::new("floor", ArchId(1));
        left.push_prism(&[Vec2::new(-8.0, -8.0), Vec2::new(0.0, -8.0), Vec2::new(0.0, 8.0), Vec2::new(-8.0, 8.0)], -0.1, 0.0);
        let mut right = Mesh::new("brick", ArchId(2));
        right.push_prism(&[Vec2::new(0.0, -8.0), Vec2::new(8.0, -8.0), Vec2::new(8.0, 8.0), Vec2::new(0.0, 8.0)], -0.1, 0.0);
        let scene = Scene3d { bounds: left.bounds(), meshes: vec![left, right], lights: Vec::new(), ..Default::default() };
        let opts = PathOptions { spp: 64, spp_per_step: 16, seed: 3, denoise: true, denoise_mode: DenoiseMode::Learned, ..Default::default() };
        let (_, sums, _) = render_aov(&gpu, &scene, (16, 16), &opts);
        let mut mixed = 0;
        for i in 0..256 {
            let mean = [sums[2 * i][0] / 64.0, sums[2 * i][1] / 64.0, sums[2 * i][2] / 64.0];
            let c = (0..3).max_by(|&p, &q| (a[p] - b[p]).abs().total_cmp(&(a[q] - b[q]).abs())).unwrap_or(0);
            let (lo, hi) = (a[c].min(b[c]), a[c].max(b[c]));
            // Fully covered pixels only: the camera sees slab on both sides of x = 0 near the middle.
            let (x, y) = (i % 16, i / 16);
            if (4..12).contains(&x) && (4..12).contains(&y) && mean[c] > lo + 1e-3 && mean[c] < hi - 1e-3 {
                mixed += 1;
            }
            // A sample that misses adds zero, so a blend never exceeds the brighter albedo.
            assert!(mean[c] <= hi + 1e-4, "pixel {i}: {mean:?}");
        }
        assert!(mixed >= 1, "some pixel on the edge holds a blend of the two albedos");
    }

    fn mean_luminance(rgba: &[u8], w: u32, h: u32) -> f32 {
        let n = (w * h) as usize;
        (0..n)
            .map(|i| {
                let b = i * 4;
                luminance([rgba[b] as f32 / 255.0, rgba[b + 1] as f32 / 255.0, rgba[b + 2] as f32 / 255.0])
            })
            .sum::<f32>()
            / n as f32
    }

    #[test]
    fn rt_falls_back_to_compute_without_ray_queries() {
        let Some(gpu) = compute() else { return };
        if gpu.ray_query {
            eprintln!("SKIP: device has ray queries (fallback not exercisable)");
            return;
        }
        let opts_rt = PathOptions { spp: 8, spp_per_step: 4, seed: 7, denoise: false, rt: true, ..Default::default() };
        let (rgba_rt, stats_rt) = render_to_rgba_stats(&gpu, &opts_rt);
        let opts_comp = PathOptions { spp: 8, spp_per_step: 4, seed: 7, denoise: false, ..Default::default() };
        let (rgba_comp, _stats_comp) = render_to_rgba_stats(&gpu, &opts_comp);
        assert!(!stats_rt.rt, "stats.rt must be false when the device lacks ray queries");
        assert_eq!(rgba_rt, rgba_comp, "fallback must produce the same bytes as the compute path");
    }

    #[test]
    fn rt_image_matches_the_compute_path_within_noise() {
        let Some(gpu) = compute_rq() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        if !gpu.ray_query {
            eprintln!("SKIP: no ray queries on this device");
            return;
        }
        let opts_rt = PathOptions { spp: 16, spp_per_step: 8, seed: 42, denoise: false, rt: true, ..Default::default() };
        let (rgba_rt, stats_rt) = render_to_rgba_stats(&gpu, &opts_rt);
        assert!(stats_rt.rt, "stats.rt must be true when ray queries are available");
        let opts_comp = PathOptions { spp: 16, spp_per_step: 8, seed: 42, denoise: false, ..Default::default() };
        let (rgba_comp, _stats_comp) = render_to_rgba_stats(&gpu, &opts_comp);
        let l1 = mean_luminance(&rgba_rt, 16, 16);
        let l2 = mean_luminance(&rgba_comp, 16, 16);
        assert!((l1 - l2).abs() < 2.0, "rt mean {l1} vs compute {l2} (diff {:.3} exceeds 2 levels)", (l1 - l2).abs());
    }

    /// 2026-11-03: the ray-query kernel never compiled (its `enable` directive came after common.wgsl, then
    /// attributes after the type and an invented ray-query API) and `.ok()` hid it, so `rt` silently rendered
    /// the compute path on every adapter. The software adapter used by the gates (llvmpipe) offers ray
    /// queries; its pipelines must build.
    #[test]
    fn rq_pipelines_build_on_a_ray_query_device() {
        let Some(gpu) = compute_rq() else { return };
        if !gpu.ray_query {
            eprintln!("SKIP: the software adapter offers no ray queries ({})", gpu.info.name);
            return;
        }
        // The device's one build: a failed build is returned and never kept, so this still fails when
        // the ray-query kernel does not compile.
        if let Err(e) = super::super::shaders::RqPtPipelines::shared(&gpu, None) {
            panic!("the ray-query pipelines must build: {e}");
        }
    }

    #[test]
    fn rt_kernel_source_replaces_only_the_traversal() {
        let compute_src = super::super::shaders::kernel_source();
        let rq_src = super::super::shaders::rq_kernel_source();
        assert_ne!(compute_src, rq_src, "rq source must differ from compute source");
        assert!(rq_src.contains("rayQueryInitialize"), "rq source must use rayQueryInitialize");
        assert!(!compute_src.contains("rayQueryInitialize"), "compute source must not use rayQueryInitialize");
        // The bsdf + lights + kernel modules must be byte-identical.
        let marker = "fn bsdf_sample";
        let c_idx = compute_src.find(marker).expect("fn bsdf_sample not found in compute source");
        let r_idx = rq_src.find(marker).expect("fn bsdf_sample not found in rq source");
        assert_eq!(&compute_src[c_idx..], &rq_src[r_idx..], "everything after the BSDF module must be byte-identical between compute and rq sources");
    }

    #[test]
    fn rq_stats_rt_is_true_when_ray_queries_used() {
        let Some(gpu) = compute_rq() else { return };
        if !gpu.ray_query {
            eprintln!("SKIP: no ray queries on this device");
            return;
        }
        let opts = PathOptions { spp: 4, spp_per_step: 4, rt: true, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        assert_eq!(t.stats().rt_error, None, "the ray-query pipelines must build");
        assert!(t.stats().rt, "stats.rt must be true when ray queries are available");
    }

    #[test]
    fn rq_path_works_with_empty_scene() {
        let Some(gpu) = compute_rq() else { return };
        if !gpu.ray_query {
            eprintln!("SKIP: no ray queries on this device");
            return;
        }
        let empty = Scene3d::default();
        let opts = PathOptions { spp: 4, spp_per_step: 4, rt: true, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &empty, &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        loop {
            match t.step(&gpu) {
                PathStatus::Done { .. } => break,
                PathStatus::Running { .. } => {}
                other => panic!("unexpected status: {other:?}"),
            }
        }
    }

    #[test]
    fn rq_path_works_with_single_triangle() {
        let Some(gpu) = compute_rq() else { return };
        if !gpu.ray_query {
            eprintln!("SKIP: no ray queries on this device");
            return;
        }
        let mut m = Mesh::new("tri", ArchId(1));
        m.push_prism(&[Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)], 0.0, 0.1);
        let s = Scene3d { bounds: m.bounds(), meshes: vec![m], lights: Vec::new(), ..Default::default() };
        let opts = PathOptions { spp: 4, spp_per_step: 4, rt: true, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &s, &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        loop {
            match t.step(&gpu) {
                PathStatus::Done { .. } => break,
                PathStatus::Running { .. } => {}
                other => panic!("unexpected status: {other:?}"),
            }
        }
    }

    /// Render `scene` with the given options, returning (rgba bytes, stats).
    fn render_to_rgba_scene(gpu: &ComputeGpu, scene: &Scene3d, opts: &PathOptions) -> (Vec<u8>, PathStats) {
        let c = camera();
        let l = Lighting::default();
        let mut t = PathTracer::new(gpu, scene, &c, &l, false, (16, 16), opts, None).unwrap();
        loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => return (rgba, t.stats()),
                PathStatus::Cancelled => panic!("unexpected cancel"),
                PathStatus::Failed(e) => panic!("failed: {e}"),
            }
        }
    }

    #[test]
    fn path_traced_backdrop_missing_image_shows_clear() {
        let Some(gpu) = compute() else { return };
        let backdrop = Backdrop::Image { item: "missing".into(), projection: Projection::Flat, horizon: 0.0 };
        let m = floor();
        let scene = Scene3d { bounds: m.bounds(), meshes: vec![m], lights: Vec::new(), backdrop: Some(backdrop), ..Default::default() };
        let opts = PathOptions { spp: 4, seed: 42, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene, &camera(), &Lighting::default(), false, (16, 12), &opts, None).unwrap();
        let rgba = loop {
            match t.step(&gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => break rgba,
                s => panic!("{s:?}"),
            }
        };
        // A missing image backdrop shows the clear colour on miss pixels.
        let n = rgba.len() / 4;
        let mut found_clear = false;
        for i in 0..n {
            let p = &rgba[i * 4..i * 4 + 4];
            if p.iter().take(3).zip(CLEAR_RGB).all(|(a, b)| a.abs_diff(b) <= 1) {
                found_clear = true;
                break;
            }
        }
        assert!(found_clear, "missing image backdrop must show clear colour on miss pixels");
    }

    #[test]
    fn path_traced_backdrop_composite_is_deterministic() {
        let Some(gpu) = compute() else { return };
        let backdrop = Backdrop::Colour { colour: [200, 100, 50] };
        let m = floor();
        let scene = Scene3d { bounds: m.bounds(), meshes: vec![m], lights: Vec::new(), backdrop: Some(backdrop), ..Default::default() };
        let opts = PathOptions { spp: 4, seed: 99, denoise: false, ..Default::default() };
        let mut t1 = PathTracer::new(&gpu, &scene, &camera(), &Lighting::default(), false, (16, 12), &opts, None).unwrap();
        let rgba1 = loop {
            match t1.step(&gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => break rgba,
                s => panic!("{s:?}"),
            }
        };
        let mut t2 = PathTracer::new(&gpu, &scene, &camera(), &Lighting::default(), false, (16, 12), &opts, None).unwrap();
        let rgba2 = loop {
            match t2.step(&gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => break rgba,
                s => panic!("{s:?}"),
            }
        };
        assert_eq!(rgba1, rgba2, "same seed must give identical backdrop composite");
    }

    #[test]
    fn path_traced_misses_show_the_backdrop() {
        let Some(gpu) = compute() else { return };
        let backdrop = Backdrop::Colour { colour: [255, 0, 0] };
        let m = floor();
        let scene = Scene3d { bounds: m.bounds(), meshes: vec![m], lights: Vec::new(), backdrop: Some(backdrop), ..Default::default() };
        let opts = PathOptions { spp: 4, denoise: false, ..Default::default() };
        let (rgba, _) = render_to_rgba_scene(&gpu, &scene, &opts);
        let n = rgba.len() / 4;
        let mut found_red = false;
        let mut found_not_red = false;
        for i in 0..n {
            let (r, g, b) = (rgba[i * 4] as f32, rgba[i * 4 + 1] as f32, rgba[i * 4 + 2] as f32);
            if (r - 255.0).abs() < 5.0 && (g - 0.0).abs() < 5.0 && (b - 0.0).abs() < 5.0 {
                found_red = true;
            } else {
                found_not_red = true;
            }
        }
        assert!(found_red, "expected some backdrop (red) pixels for missed rays");
        assert!(found_not_red, "expected some floor (non-red) pixels for hit rays");
    }

    #[test]
    fn path_traced_hits_are_unchanged() {
        let Some(gpu) = compute() else { return };
        let m = floor();
        let backdrop = Backdrop::Colour { colour: [255, 0, 0] };
        let scene_no_bg = Scene3d { bounds: m.bounds(), meshes: vec![m.clone()], lights: Vec::new(), ..Default::default() };
        let scene_with_bg = Scene3d { bounds: m.bounds(), meshes: vec![m], lights: Vec::new(), backdrop: Some(backdrop), ..Default::default() };
        let opts = PathOptions { spp: 4, seed: 42, denoise: false, ..Default::default() };
        let (rgba1, _) = render_to_rgba_scene(&gpu, &scene_no_bg, &opts);
        let (rgba2, _) = render_to_rgba_scene(&gpu, &scene_with_bg, &opts);
        let n = rgba1.len() / 4;
        let mut compared = 0;
        let mut mismatch = 0;
        for i in 0..n {
            let lum = luminance([rgba1[i * 4] as f32 / 255.0, rgba1[i * 4 + 1] as f32 / 255.0, rgba1[i * 4 + 2] as f32 / 255.0]);
            if lum > 0.02 {
                let dr = (rgba1[i * 4] as i32 - rgba2[i * 4] as i32).abs() as f32;
                let dg = (rgba1[i * 4 + 1] as i32 - rgba2[i * 4 + 1] as i32).abs() as f32;
                let db = (rgba1[i * 4 + 2] as i32 - rgba2[i * 4 + 2] as i32).abs() as f32;
                if (dr + dg + db) / 3.0 > 2.0 {
                    mismatch += 1;
                }
                compared += 1;
            }
        }
        assert!(compared > 0, "no hit pixels to compare");
        assert!(mismatch == 0, "hit pixels changed: {mismatch} of {compared} differ");
    }

    #[test]
    fn frame_look_sets_the_tone_code_from_options() {
        use crate::exposure::{TONE_ACES, TONE_HABLE, TONE_NONE};
        for code in [TONE_ACES, TONE_HABLE, TONE_NONE] {
            let opts = PathOptions { tone_map: code, ..Default::default() };
            let mut f = GpuFrame { look: [0, 0, 0, 0], ..Default::default() };
            frame_look(&mut f, &Lighting::default(), &opts);
            assert_eq!(f.look[0], code);
            assert_eq!(f.flags & FRAME_LAMBERT, 0, "no albedo, no Lambert flag");
        }
        // An unknown code falls back to ACES.
        let opts = PathOptions { tone_map: 99, ..Default::default() };
        let mut f = GpuFrame::default();
        frame_look(&mut f, &Lighting::default(), &opts);
        assert_eq!(f.look[0], TONE_ACES);
    }

    #[test]
    fn furnace_frame_carries_the_tone_code() {
        // The furnace branch of `new` calls frame_look; mirror its frame setup without a device.
        let opts = PathOptions {
            furnace: Some(super::super::Furnace { albedo: 0.5, ..Default::default() }),
            tone_map: crate::exposure::TONE_NONE,
            ..Default::default()
        };
        let mut f = GpuFrame { look: [1, 0, 0, 0], flags: FRAME_FURNACE, ..Default::default() };
        frame_look(&mut f, &Lighting::default(), &opts);
        assert_eq!(f.look[0], crate::exposure::TONE_NONE);
        assert_ne!(f.flags & FRAME_FURNACE, 0);
        assert_eq!(f.flags & !FRAME_FURNACE, 0, "the furnace frame gains no sun or sky");
    }

    #[test]
    fn frame_look_sets_lambert_when_albedo_given() {
        let opts = PathOptions { lambert: Some(0.5), ..Default::default() };
        let mut f = GpuFrame::default();
        frame_look(&mut f, &Lighting::default(), &opts);
        assert_ne!(f.flags & FRAME_LAMBERT, 0);
        let lit = Lighting { lambert: Some(0.4), ..Lighting::default() };
        let mut g = GpuFrame::default();
        frame_look(&mut g, &lit, &PathOptions::default());
        assert_ne!(g.flags & FRAME_LAMBERT, 0);
        let nan = PathOptions { lambert: Some(f32::NAN), ..Default::default() };
        let mut h = GpuFrame::default();
        frame_look(&mut h, &Lighting::default(), &nan);
        assert_eq!(h.flags & FRAME_LAMBERT, 0);
    }

    #[test]
    fn frame_lighting_matches_old_setup() {
        let opts = PathOptions::default();
        let base = GpuFrame { flags: FRAME_GROUND, look: [1, 0, 0, 0], ..Default::default() };

        // (a) a sun sets exactly the old fields; every reserved field stays zero; aux is untouched.
        let lighting = Lighting::default();
        let Some(sun) = lighting.sun else { panic!("default lighting has a sun") };
        let d = sun.normalized().dir;
        let want = GpuFrame {
            flags: FRAME_GROUND | FRAME_SUN | FRAME_SKY,
            sun_dir: [d[0] as f32, d[1] as f32, d[2] as f32, 0.0],
            sun_rgb: [SUN_LUX, SUN_LUX, SUN_LUX, 0.0],
            sky_zenith: [SKY_ZENITH_NITS; 4],
            sky_horizon: [SKY_HORIZON_NITS; 4],
            look: [1, 0, 0, 0],
            ..Default::default()
        };
        let mut f = base;
        let mut aux = vec![1.0f32, 2.0, 3.0];
        frame_lighting(&mut f, &mut aux, &lighting, None, &opts);
        assert_eq!(f, want);
        assert_eq!(aux, [1.0, 2.0, 3.0]);

        // (b) no sun: nothing changes.
        let dark = Lighting { sun: None, ..Lighting::default() };
        let mut f = base;
        let mut aux = vec![1.0f32, 2.0, 3.0];
        frame_lighting(&mut f, &mut aux, &dark, None, &opts);
        assert_eq!(f, base);
        assert_eq!(aux, [1.0, 2.0, 3.0]);

        // (c) a camera makes no difference yet.
        let mut g = base;
        let mut aux = vec![1.0f32, 2.0, 3.0];
        frame_lighting(&mut g, &mut aux, &lighting, Some(&camera()), &opts);
        assert_eq!(g, want);
        assert_eq!(aux, [1.0, 2.0, 3.0]);
    }

    fn frame_for(look: cadcraft_doc::arch::Look) -> GpuFrame {
        let lighting = Lighting { look, ..Lighting::default() };
        let mut f = GpuFrame::default();
        frame_sun(&mut f, &lighting);
        f
    }

    #[test]
    fn frame_sun_follows_intensity_and_no_shadow_flag() {
        let mut look = cadcraft_doc::arch::Look::default();
        let f = frame_for(look.clone());
        assert_eq!(f.flags, FRAME_SUN | FRAME_SKY);
        assert_eq!(f.sun_rgb, [100_000.0, 100_000.0, 100_000.0, 0.0]);
        look.sun.intensity = 50_000.0;
        look.sun.shadows = false;
        let f = frame_for(look.clone());
        assert_eq!(f.flags, FRAME_SUN | FRAME_SKY | FRAME_SUN_NO_SHADOW);
        assert_eq!(f.sun_rgb, [50_000.0, 50_000.0, 50_000.0, 0.0]);
        look.sun.on = false;
        let f = frame_for(look);
        assert_eq!(f.flags & (FRAME_SUN | FRAME_SUN_NO_SHADOW), 0, "sun off: no sun flags");
        assert_eq!(f.sun_rgb, [0.0; 4]);
    }

    /// The sun's disc is a look value carried into the frame as the cosine of half its angular
    /// radius: 0° is no disc at all, a radius past 90° is clamped to 90°, and a non-finite or
    /// negative one is not a disc (so nothing hostile reaches the kernel).
    #[test]
    fn frame_sun_carries_the_disc_cosine_and_drops_a_hostile_disc() {
        let disc = |deg: f64| {
            let mut look = cadcraft_doc::arch::Look::default();
            look.sun.disc = deg;
            let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
            // `lighting_for` carries the look's disc into the lighting; the frame reads that field.
            frame_sun(&mut f, &Lighting { sun_disc_deg: deg as f32, look, ..Lighting::default() });
            let flag = super::super::scene_gpu::PHOTO_SUN_DISC;
            assert_ne!(f.flags & super::super::scene_gpu::FRAME_SUN, 0, "the sun is still a sun");
            // The disc is a photo flag (`frame_sun` writes `photo[0]`), not a frame flag.
            (f.photo[0] & flag, f.photo_f[1])
        };
        let (off, zero) = disc(0.0);
        assert_eq!((off, zero), (0, 0.0), "no disc, no cosine");
        let (on, cos) = disc(0.53);
        assert_ne!(on, 0, "a disc is a disc");
        assert!((f64::from(cos) - (0.265f64.to_radians().cos())).abs() < 1e-6, "{cos}");
        // A radius past 90° is the whole hemisphere's worth: clamped to 90°, cos 45°.
        let (wide, cos90) = disc(180.0);
        assert_ne!(wide, 0);
        assert!((f64::from(cos90) - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-6, "{cos90}");
        // A negative or non-finite radius sets nothing.
        for hostile in [f64::NAN, f64::INFINITY, -1.0] {
            let (flag, c) = disc(hostile);
            assert_eq!((flag, c), (0, 0.0), "{hostile} must not be a disc");
        }
    }

    /// A radius that is not a disc leaves the frame's photo flags untouched: no `PHOTO_SUN_DISC` bit
    /// and no cosine, at 0, at a negative and at every non-finite value. A finite positive one sets
    /// both, with the cosine of half its (clamped) angular radius.
    #[test]
    fn frame_sun_never_sets_the_disc_bit_for_a_radius_that_is_not_a_disc() {
        let flag = super::super::scene_gpu::PHOTO_SUN_DISC;
        for deg in [0.0f64, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut look = cadcraft_doc::arch::Look::default();
            look.sun.disc = deg;
            let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
            frame_sun(&mut f, &Lighting { sun_disc_deg: deg as f32, look, ..Lighting::default() });
            assert_eq!(f.photo[0] & flag, 0, "{deg} is not a disc");
            assert_eq!(f.photo_f[1], 0.0, "{deg} leaves no cosine");
        }
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.disc = 0.53;
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        frame_sun(&mut f, &Lighting { sun_disc_deg: 0.53, look, ..Lighting::default() });
        assert_ne!(f.photo[0] & flag, 0, "0.53° is a disc");
        assert!((f64::from(f.photo_f[1]) - (0.265f64.to_radians().cos())).abs() < 1e-6, "{}", f.photo_f[1]);
    }

    /// The gradient sky is the look's, not the sun's: a look whose sun is below the horizon has no
    /// sun in the frame and so no sky flag either (the environment package lights instead).
    #[test]
    fn frame_sun_sets_no_sky_when_the_sun_is_below_the_horizon() {
        let mut look = cadcraft_doc::arch::Look::default();
        assert!(look.sky.on, "the default look has a sky");
        let lighting = crate::look::lighting_for(&look, Some([0.0, 0.0, -1.0]), 4);
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![1.0f32];
        frame_lighting(&mut f, &mut aux, &lighting, None, &PathOptions::default());
        assert_eq!(f.flags & FRAME_SUN, 0, "a sun below the horizon is no sun");
        assert_eq!(f.flags & FRAME_SKY, 0, "and no gradient sky comes with it");
        assert_eq!(f.sun_rgb, [0.0; 4]);
    }

    #[test]
    fn sky_off_leaves_only_the_sun() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = false;
        let f = frame_for(look);
        assert_eq!(f.flags, FRAME_SUN, "no sky flag, the sun stays");
        assert_eq!(f.sky_zenith, [0.0; 4]);
        assert_eq!(f.sky_horizon, [0.0; 4]);
    }

    #[test]
    fn sun_without_shadows_passes_occluders() {
        // The sun's visibility returns 1 without tracing when FRAME_SUN_NO_SHADOW is set.
        let src = super::super::shaders::kernel_source();
        assert!(src.contains("if ((frame.flags & FRAME_SUN_NO_SHADOW) != 0u) { return vec3<f32>(1.0); }"));
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.shadows = false;
        assert_ne!(frame_for(look).flags & FRAME_SUN_NO_SHADOW, 0);
    }

    /// A path-traced 4-spp still of `scene` from `camera` at `size`, under the default (sunlit) lighting: camera
    /// rays that miss see the sky, so a miss is as bright as the sky there, not black.
    fn sunlit_still(gpu: &ComputeGpu, scene: &Scene3d, camera: &Camera, size: (u32, u32)) -> Vec<u8> {
        let opts = PathOptions { spp: 4, seed: 7, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(gpu, scene, camera, &Lighting::default(), false, size, &opts, None).unwrap();
        loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => return rgba,
                s => panic!("{s:?}"),
            }
        }
    }

    /// From 1.5 m above the floor, looking straight up (40° field of view): every camera ray misses.
    fn looking_up() -> Camera {
        Camera::Full(crate::camera::FullCamera::new(Vec3::new(0.0, 0.0, 1.5), Vec3::new(0.0, 0.001, 30.0), 40.0))
    }

    /// From the centre of the 1×1×1 furnace box, looking at a wall (40° field of view): every ray
    /// hits an emissive interior face, so the steady-state radiance is the furnace's.
    fn looking_inside() -> Camera {
        Camera::Full(crate::camera::FullCamera::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 40.0))
    }

    /// From 1.2 m above the floor, looking level along +y (40° field of view): the floor below the middle, the sky
    /// above it.
    fn looking_level() -> Camera {
        Camera::Full(crate::camera::FullCamera::new(Vec3::new(0.0, -6.0, 1.2), Vec3::new(0.0, 6.0, 1.2), 40.0))
    }

    fn with_backdrop(backdrop: Backdrop, textures: BTreeMap<String, ImageRgba>) -> Scene3d {
        let m = floor();
        Scene3d { bounds: m.bounds(), meshes: vec![m], backdrop: Some(backdrop), textures, ..Default::default() }
    }

    /// Phase-14 check 09 at 11-04 18:16: a "#204060" backdrop behind a sunlit room read back (108, 108, 108), the
    /// sky. Every miss under a sky is about as bright as the others, and the composite only painted misses darker
    /// than 0.9 × their mean.
    #[test]
    fn path_traced_sky_misses_show_the_colour_backdrop() {
        let Some(gpu) = compute() else { return };
        let rgba = sunlit_still(&gpu, &with_backdrop(Backdrop::Colour { colour: [32, 64, 96] }, BTreeMap::new()), &looking_up(), (16, 12));
        let wrong: Vec<usize> = (0..16 * 12).filter(|i| rgba[i * 4..i * 4 + 4] != [32, 64, 96, 255]).collect();
        assert!(wrong.is_empty(), "{} of 192 sky pixels are not the backdrop, e.g. {:?}", wrong.len(), &rgba[wrong[0] * 4..wrong[0] * 4 + 4]);
    }

    /// The same with the denoiser on (the CLI's default): the denoised colours replace the radiance sums before the
    /// composite, and the misses still show the backdrop.
    #[test]
    fn path_traced_sky_misses_show_the_colour_backdrop_when_denoised() {
        let Some(gpu) = compute() else { return };
        let scene = with_backdrop(Backdrop::Colour { colour: [32, 64, 96] }, BTreeMap::new());
        let opts = PathOptions { spp: 4, seed: 7, denoise: true, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene, &looking_up(), &Lighting::default(), false, (16, 12), &opts, None).unwrap();
        let rgba = loop {
            match t.step(&gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => break rgba,
                s => panic!("{s:?}"),
            }
        };
        assert!(t.stats().denoised, "the denoiser ran");
        let wrong = (0..16 * 12).filter(|i| rgba[i * 4..i * 4 + 4] != [32, 64, 96, 255]).count();
        assert_eq!(wrong, 0, "sky pixels that are not the backdrop, e.g. {:?}", &rgba[0..4]);
    }

    #[test]
    fn path_traced_misses_beside_a_sunlit_floor_show_the_backdrop_and_hits_keep_their_shading() {
        let Some(gpu) = compute() else { return };
        let (w, h) = (32u32, 24u32);
        let with = sunlit_still(&gpu, &with_backdrop(Backdrop::Colour { colour: [32, 64, 96] }, BTreeMap::new()), &looking_level(), (w, h));
        let without = sunlit_still(&gpu, &scene(), &looking_level(), (w, h));
        for x in [0, w / 2, w - 1] {
            let i = x as usize * 4;
            assert_eq!(&with[i..i + 4], &[32, 64, 96, 255], "top row pixel {x}: the sky shows through");
            let j = ((h - 1) * w + x) as usize * 4;
            assert_eq!(&with[j..j + 4], &without[j..j + 4], "bottom row pixel {x} sees the floor: unchanged by the backdrop");
            assert_ne!(&with[j..j + 3], &[32, 64, 96], "bottom row pixel {x} is the floor, not the backdrop");
        }
    }

    /// A flat image is stretched over the view: every pixel of an all-miss still is the shared CPU reference
    /// (`crate::backdrop::backdrop_rgb`), which the raster backdrop pass matches too.
    #[test]
    fn path_traced_flat_image_backdrop_is_the_shared_reference() {
        let Some(gpu) = compute() else { return };
        let img =
            ImageRgba { width: 2, height: 2, rgba: vec![255, 0, 0, 255, 0, 0, 255, 255, 0, 255, 0, 255, 255, 255, 255, 255], ..Default::default() };
        let textures = BTreeMap::from([("item:pic".to_string(), img)]);
        let b = Backdrop::Image { item: "pic".into(), projection: Projection::Flat, horizon: 0.0 };
        let (w, h) = (16u32, 12u32);
        let rgba = sunlit_still(&gpu, &with_backdrop(b.clone(), textures.clone()), &looking_up(), (w, h));
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize * 4;
                let want = crate::backdrop::backdrop_rgb(&b, &textures, x, y, w, h, [0.0, 0.0, 1.0]);
                assert_eq!(&rgba[i..i + 3], &want, "pixel ({x}, {y})");
            }
        }
        assert_eq!(&rgba[0..3], &[255, 0, 0], "top-left is the image's top-left");
    }

    /// A uniform environment of radiance 1 under a manual EV100 0 and no tone curve, visible or light-only.
    fn env_lighting(visible: bool) -> Lighting {
        let mut look = cadcraft_doc::arch::Look::default();
        look.exposure = cadcraft_doc::arch::ExposureSetting::Manual { ev100: 0.0 };
        look.tone_map = cadcraft_doc::arch::ToneMap::None;
        look.sky.on = false;
        let mut e = crate::environment::Environment::uniform([1.0; 3], 16, 8);
        e.visible = visible;
        e.intensity = 1.0;
        Lighting { sun: None, look, environment: Some(std::sync::Arc::new(e)), ..Lighting::default() }
    }

    /// A flat 1x1x1 box lit by a white furnace (radiance 2.0), so every centre pixel converges to 2.0.
    fn furnace_scene() -> Scene3d {
        let mut m = Mesh::new("furnace", ArchId(1));
        m.push_prism(&[Vec2::new(-0.5, -0.5), Vec2::new(0.5, -0.5), Vec2::new(0.5, 0.5), Vec2::new(-0.5, 0.5)], -0.5, 0.5);
        Scene3d { bounds: m.bounds(), meshes: vec![m], lights: Vec::new(), ..Default::default() }
    }

    /// The sRGB8 byte of a linear [0,1] value (matches `resolve.wgsl` `srgb`).
    fn srgb8(v: f32) -> u8 {
        let c = v.clamp(0.0, 1.0);
        if c <= 0.0031308 { (c * 12.92 * 255.0 + 0.5) as u8 } else { ((1.055 * c.powf(1.0 / 2.4) - 0.055) * 255.0 + 0.5) as u8 }
    }

    #[test]
    fn srgb8_is_correct_at_key_points() {
        assert_eq!(srgb8(0.0), 0);
        assert_eq!(srgb8(1.0), 255);
        let crossover = srgb8(0.0031308);
        assert_eq!(crossover, 10, "crossover at 0.0031308 should be 10 in 8-bit: {crossover}");
        let mid = srgb8(0.5);
        assert_eq!(mid, 188, "srgb8(0.5) should be 188: {mid}");
    }

    #[test]
    fn srgb8_clamps_out_of_range() {
        assert_eq!(srgb8(-0.5), 0, "negative values clamp to 0");
        assert_eq!(srgb8(1.5), 255, "values above 1 clamp to 255");
    }

    #[test]
    fn hable_curve_formula_matches_exposure_module() {
        fn hable_curve(x: f32) -> f32 {
            (x * (0.15 * x + 0.05) + 0.004) / (x * (0.15 * x + 0.5) + 0.06) - 0.02 / 0.3
        }
        fn hable(x: f32) -> f32 {
            let x = x.max(0.0);
            (hable_curve(2.0 * x) / hable_curve(11.2)).clamp(0.0, 1.0)
        }
        for v in [0.0f32, 0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0] {
            let wgsl = hable(v);
            let rust = crate::exposure::tone_map(v, crate::exposure::TONE_HABLE);
            assert!((wgsl - rust).abs() <= 1e-6, "v={v}: wgsl={wgsl} rust={rust}");
        }
    }

    #[test]
    fn aces_tone_map_matches_rust_reference() {
        fn aces(x: f32) -> f32 {
            (x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
        }
        for v in [0.0f32, 0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0] {
            let wgsl = aces(v);
            let rust = crate::exposure::tone_map(v, crate::exposure::TONE_ACES);
            assert!((wgsl - rust).abs() <= 1e-6, "v={v}: wgsl={wgsl} rust={rust}");
        }
    }

    /// Run a furnace still to completion and return its centre pixel.
    fn furnace_still(gpu: &ComputeGpu, opts: &PathOptions) -> (u8, u8, u8) {
        let mut t = PathTracer::new(gpu, &furnace_scene(), &looking_inside(), &Lighting::default(), false, (16, 12), opts, None).unwrap();
        let rgba = loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => break rgba,
                s => panic!("{s:?}"),
            }
        };
        let i = ((12 / 2) * 16 + 16 / 2) as usize * 4;
        (rgba[i] as u8, rgba[i + 1] as u8, rgba[i + 2] as u8)
    }

    #[test]
    fn furnace_none_is_linear_srgb() {
        let Some(gpu) = compute() else { return };
        let e = 0.5f32;
        let opts = PathOptions {
            furnace: Some(super::super::Furnace { emission: 1.0, albedo: 0.5, ..Default::default() }),
            exposure: Exposure::Fixed(e),
            tone_map: crate::exposure::TONE_NONE,
            spp: 64,
            bounces: 8,
            ..Default::default()
        };
        let (r, g, b) = furnace_still(&gpu, &opts);
        let want = srgb8(2.0 * e);
        assert!((r as i32 - want as i32).abs() <= 2, "r={r} want={want}");
        assert!((g as i32 - want as i32).abs() <= 2, "g={g} want={want}");
        assert!((b as i32 - want as i32).abs() <= 2, "b={b} want={want}");
    }

    #[test]
    fn furnace_resolves_through_the_hable_curve() {
        let Some(gpu) = compute() else { return };
        for e in [0.1f32, 0.25f32, 0.5f32] {
            for code in [crate::exposure::TONE_HABLE, crate::exposure::TONE_NONE, crate::exposure::TONE_ACES] {
                let opts = PathOptions {
                    // Closed box: steady-state radiance = emission / (1 - albedo) = 1.0 / 0.5 = 2.0.
                    furnace: Some(super::super::Furnace { emission: 1.0, albedo: 0.5, ..Default::default() }),
                    exposure: Exposure::Fixed(e),
                    tone_map: code,
                    spp: 64,
                    bounces: 8,
                    ..Default::default()
                };
                let (r, g, b) = furnace_still(&gpu, &opts);
                let want = srgb8(crate::exposure::tone_map(2.0 * e, code));
                assert!((r as i32 - want as i32).abs() <= 2, "e={e} tone={code} r={r} want={want}");
                assert!((g as i32 - want as i32).abs() <= 2, "e={e} tone={code} g={g} want={want}");
                assert!((b as i32 - want as i32).abs() <= 2, "e={e} tone={code} b={b} want={want}");
            }
        }
    }

    fn env_still(gpu: &ComputeGpu, scene: &Scene3d, lighting: &Lighting) -> Vec<u8> {
        // EV100 0 is a scale of 1/1.2; the tone code 3 is no curve.
        let opts = PathOptions {
            spp: 4,
            seed: 7,
            denoise: false,
            exposure: Exposure::Fixed(1.0 / 1.2),
            tone_map: crate::exposure::TONE_NONE,
            ..Default::default()
        };
        let mut t = PathTracer::new(gpu, scene, &looking_up(), lighting, false, (16, 12), &opts, None).unwrap();
        assert_eq!(t.frame.look[0], 3);
        loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => return rgba,
                s => panic!("{s:?}"),
            }
        }
    }

    /// A light-only environment lights the scene but camera rays that miss still show the picture backdrop.
    #[test]
    fn invisible_environment_keeps_camera_misses() {
        let Some(gpu) = compute() else { return };
        let scene = with_backdrop(Backdrop::Colour { colour: [32, 64, 96] }, BTreeMap::new());
        let rgba = env_still(&gpu, &scene, &env_lighting(false));
        let wrong = (0..16 * 12).filter(|i| rgba[i * 4..i * 4 + 4] != [32, 64, 96, 255]).count();
        assert_eq!(wrong, 0, "misses that are not the backdrop, e.g. {:?}", &rgba[0..4]);
    }

    #[test]
    fn a_moonlit_night_path_still_is_metered() {
        let Some(gpu) = compute() else { return };
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        look.sky.on = false;
        look.tone_map = cadcraft_doc::arch::ToneMap::None;
        let mut scene = Scene3d::default();
        let mut m = Mesh::new("ground", ArchId(1));
        let r = [Vec2::new(-5.0, -5.0), Vec2::new(5.0, -5.0), Vec2::new(5.0, 5.0), Vec2::new(-5.0, 5.0)];
        m.push_prism(&r, -0.1, 0.0);
        scene.bounds = m.bounds();
        scene.meshes = vec![m];
        let lighting =
            Lighting { sun: None, moon: Some(([0.0, 0.0, 1.0], 0.25)), lambert: Some(0.1), meter_night: true, look, ..Lighting::default() };
        let camera = Camera::Full(crate::camera::FullCamera::new(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, 0.0), 90.0));
        let opts =
            PathOptions { spp: 16, bounces: 0, denoise: false, exposure: Exposure::Auto, tone_map: crate::exposure::TONE_NONE, ..Default::default() };
        let mut tracer = PathTracer::new(&gpu, &scene, &camera, &lighting, false, (10, 10), &opts, None).unwrap();
        let mut rgba = Vec::new();
        loop {
            match tracer.step(&gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba: out, .. } => {
                    rgba = out;
                    break;
                }
                s => panic!("{s:?}"),
            }
        }
        let stats = tracer.stats();
        assert!((stats.exposure - 22.62).abs() / 22.62 < 0.03, "stats.exposure {}", stats.exposure);
        let center = (5 * 10 + 5) * 4;
        let srgb = rgba[center] as f32 / 255.0;
        let linear = if srgb <= 0.04045 { srgb / 12.92 } else { ((srgb + 0.055) / 1.055).powf(2.4) };
        assert!((linear - 0.18).abs() / 0.18 < 0.03, "centre linear {linear}");

        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        look.sky.on = false;
        look.tone_map = cadcraft_doc::arch::ToneMap::None;
        let lighting =
            Lighting { sun: None, moon: Some(([0.0, 0.0, 1.0], 0.25)), lambert: Some(0.1), meter_night: false, look, ..Lighting::default() };
        let mut tracer = PathTracer::new(&gpu, &scene, &camera, &lighting, false, (10, 10), &opts, None).unwrap();
        loop {
            match tracer.step(&gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba: out, .. } => {
                    assert!((tracer.stats().exposure - 0.01).abs() < 1e-6, "legacy night exposure {}", tracer.stats().exposure);
                    assert!(tracer.stats().exposure < 1.0, "legacy night should stay at 0.01");
                    let _ = out;
                    break;
                }
                s => panic!("{s:?}"),
            }
        }
    }

    /// A visible environment under a Sky backdrop stays in the image: radiance 1 x 1/1.2 = 0.8333, sRGB 235.
    #[test]
    fn visible_environment_shows_through_a_sky_backdrop() {
        let Some(gpu) = compute() else { return };
        let scene = with_backdrop(Backdrop::Sky, BTreeMap::new());
        let rgba = env_still(&gpu, &scene, &env_lighting(true));
        for i in 0..16 * 12 {
            let p = &rgba[i * 4..i * 4 + 4];
            assert_ne!(&p[..3], &crate::backdrop::CLEAR_RGB, "pixel {i} is the clear colour");
            for c in &p[..3] {
                assert!((i32::from(*c) - 235).abs() <= 4, "pixel {i}: {p:?}");
            }
        }
    }

    /// An equirect image is looked up by view direction: looking up, the centre is the zenith (the image's top row);
    /// looking level, the top-centre pixel is 20° above the horizon (v = 0.5 - 20/180).
    #[test]
    fn path_traced_equirect_image_backdrop_follows_the_view() {
        let Some(gpu) = compute() else { return };
        // 4 x 4, every row one red level: 240, 160, 80, 0 from the top.
        let rgba: Vec<u8> = [240u8, 160, 80, 0].iter().flat_map(|&r| [r, 0, 0, 255].repeat(4)).collect();
        let textures = BTreeMap::from([("item:sky".to_string(), ImageRgba { width: 4, height: 4, rgba, ..Default::default() })]);
        let b = Backdrop::Image { item: "sky".into(), projection: Projection::Equirect, horizon: 0.0 };
        let (w, h) = (32u32, 24u32);
        let up = sunlit_still(&gpu, &with_backdrop(b.clone(), textures.clone()), &looking_up(), (w, h));
        let c = ((h / 2) * w + w / 2) as usize * 4;
        assert!(up[c] >= 238 && up[c + 1] == 0, "looking up, the centre is the zenith row: {:?}", &up[c..c + 3]);
        let level = sunlit_still(&gpu, &with_backdrop(b, textures), &looking_level(), (w, h));
        let t = (w / 2) as usize * 4;
        // v = 0.5 - 20/180 = 0.3889: texel row 4v - 0.5 = 1.056, between rows 1 (160) and 2 (80).
        let want = 160.0 - 80.0 * (4.0 * (0.5 - 20.0 / 180.0) - 1.5);
        assert!((f64::from(level[t]) - want).abs() <= 3.0, "looking level, top centre: {:?}, expected red {want:.0}", &level[t..t + 3]);
    }

    /// The moon sets FRAME_MOON, moon_dir and moon_rgb when lighting has a moon.
    #[test]
    fn frame_moon_sets_directional_light_fields() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        let lighting = Lighting { sun: None, moon: Some(([0.0, 0.0, 1.0], 1000.0)), look, ..Lighting::default() };
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![1.0f32, 2.0, 3.0];
        frame_lighting(&mut f, &mut aux, &lighting, None, &PathOptions::default());
        assert_ne!(f.flags & FRAME_MOON, 0, "FRAME_MOON must be set");
        assert_eq!(f.moon_dir, [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(f.moon_rgb, [1000.0, 1000.0, 1000.0, 0.0]);
        assert_eq!(aux, [1.0, 2.0, 3.0], "aux must be untouched");
    }

    /// A clip box in the look sets FRAME_CLIP, clip_min and clip_max.
    #[test]
    fn frame_view_sets_clip_box_and_forward() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        look.clip = Some(cadcraft_doc::arch::ClipBox { min: [0.0, 0.0, 0.0], max: [10.0, 10.0, 10.0], ..Default::default() });
        look.near_clip = Some(0.1);
        let lighting = Lighting { sun: None, look, ..Lighting::default() };
        let cam = camera();
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![];
        frame_lighting(&mut f, &mut aux, &lighting, Some(&cam), &PathOptions::default());
        assert_ne!(f.flags & FRAME_CLIP, 0, "FRAME_CLIP must be set");
        assert_eq!(f.clip_min, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(f.clip_max, [10.0, 10.0, 10.0, 0.0]);
        // view.w should be the near clip
        assert!((f.view[3] - 0.1).abs() < 1e-6, "view.w must be near clip: {}", f.view[3]);
        // view.xyz should be the camera forward
        let fwd = crate::camera::forward(&cam);
        assert!((f.view[0] - fwd.x as f32).abs() < 1e-6, "view.x must be forward.x");
        assert!((f.view[1] - fwd.y as f32).abs() < 1e-6, "view.y must be forward.y");
        assert!((f.view[2] - fwd.z as f32).abs() < 1e-6, "view.z must be forward.z");
    }

    /// A NaN clip box is rejected (no FRAME_CLIP flag).
    #[test]
    fn frame_view_rejects_nan_clip_box() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        look.clip = Some(cadcraft_doc::arch::ClipBox { min: [0.0, f64::NAN, 0.0], max: [10.0, 10.0, 10.0], ..Default::default() });
        let lighting = Lighting { sun: None, look, ..Lighting::default() };
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![];
        frame_lighting(&mut f, &mut aux, &lighting, None, &PathOptions::default());
        assert_eq!(f.flags & FRAME_CLIP, 0, "NaN clip box must not set FRAME_CLIP");
    }

    /// Zero-intensity sun still sets the sun flags and fields.
    #[test]
    fn zero_intensity_sun_still_sets_flags() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.intensity = 0.0;
        let lighting = Lighting { look, ..Lighting::default() };
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![];
        frame_lighting(&mut f, &mut aux, &lighting, None, &PathOptions::default());
        assert_ne!(f.flags & FRAME_SUN, 0, "zero-intensity sun must still set FRAME_SUN");
        assert_eq!(f.sun_rgb, [0.0, 0.0, 0.0, 0.0]);
    }

    /// frame_lighting is idempotent: calling it twice with the same inputs gives the same frame.
    #[test]
    fn frame_lighting_is_idempotent() {
        let lighting = Lighting::default();
        let opts = PathOptions::default();
        let mut f1 = GpuFrame { flags: FRAME_GROUND, look: [1, 0, 0, 0], ..Default::default() };
        let mut f2 = GpuFrame { flags: FRAME_GROUND, look: [1, 0, 0, 0], ..Default::default() };
        let mut aux1 = vec![1.0f32, 2.0, 3.0];
        let mut aux2 = vec![1.0f32, 2.0, 3.0];
        frame_lighting(&mut f1, &mut aux1, &lighting, None, &opts);
        frame_lighting(&mut f2, &mut aux2, &lighting, None, &opts);
        assert_eq!(f1, f2, "two calls must give identical frames");
        assert_eq!(aux1, aux2, "two calls must give identical aux");
    }

    #[test]
    fn lambert_albedo_opts_take_precedence_over_lighting() {
        let lighting = Lighting { lambert: Some(0.4), ..Lighting::default() };
        let opts = PathOptions { lambert: Some(0.6), ..Default::default() };
        assert_eq!(lambert_albedo(&lighting, &opts), Some(0.6), "opts wins over lighting");
        let opts2 = PathOptions::default();
        assert_eq!(lambert_albedo(&lighting, &opts2), Some(0.4), "lighting used when opts is None");
        assert_eq!(lambert_albedo(&Lighting::default(), &PathOptions::default()), None, "neither set: None");
        let inf = PathOptions { lambert: Some(f32::INFINITY), ..Default::default() };
        assert_eq!(lambert_albedo(&Lighting::default(), &inf), None, "infinity is not finite");
    }

    #[test]
    fn frame_environment_returns_early_in_furnace() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        let lighting = Lighting { sun: None, look, ..Lighting::default() };
        let mut f = GpuFrame { flags: FRAME_FURNACE, look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![1.0f32, 2.0];
        frame_environment(&mut f, &mut aux, &lighting);
        assert_eq!(f.flags, FRAME_FURNACE, "furnace: no FRAME_ENV added");
        assert_eq!(aux, [1.0, 2.0], "furnace: aux untouched");
    }

    #[test]
    fn frame_environment_clears_sky_flag() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        let mut e = crate::environment::Environment::uniform([1.0; 3], 16, 8);
        e.visible = true;
        let lighting = Lighting { sun: None, look, environment: Some(std::sync::Arc::new(e)), ..Lighting::default() };
        let mut f = GpuFrame { flags: FRAME_SKY, look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![];
        frame_environment(&mut f, &mut aux, &lighting);
        assert_ne!(f.flags & FRAME_ENV, 0, "FRAME_ENV must be set");
        assert_eq!(f.flags & FRAME_SKY, 0, "FRAME_SKY must be cleared");
        assert!(!aux.is_empty(), "env table must be appended to aux");
    }

    #[test]
    fn frame_sun_not_set_when_moon_present() {
        let look = cadcraft_doc::arch::Look::default();
        let lighting = Lighting { moon: Some(([0.0, 0.0, 1.0], 1000.0)), look, ..Lighting::default() };
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        frame_sun(&mut f, &lighting);
        assert_eq!(f.flags & FRAME_SUN, 0, "moon present: no FRAME_SUN");
        assert_ne!(f.flags & FRAME_SKY, 0, "sky still on when moon is present");
    }

    #[test]
    fn frame_view_rejects_nan_near_clip() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        look.near_clip = Some(f64::NAN);
        let lighting = Lighting { sun: None, look, ..Lighting::default() };
        let cam = camera();
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![];
        frame_lighting(&mut f, &mut aux, &lighting, Some(&cam), &PathOptions::default());
        assert_eq!(f.view, [0.0; 4], "NaN near clip: view must stay zero");
    }

    /// Between the end of the land, kilometres off, and the level line there is sky, no black line.
    #[test]
    fn no_black_line_where_the_land_ends() {
        let Some(gpu) = compute() else { return };
        let mut land = Mesh::new("terrain", ArchId(0));
        land.positions = vec![[-9500.0, -9500.0, 0.0], [9500.0, -9500.0, 0.0], [9500.0, 9500.0, 0.0], [-9500.0, 9500.0, 0.0]];
        land.indices = vec![0, 1, 2, 0, 2, 3];
        let scene = Scene3d { horizon: Some(land), ..Default::default() };
        // From 30 m up the land ends 0.18 degrees below the level line: nine pixels of these.
        let camera = Camera::Full(cadcraft_arch3d::camera::FullCamera {
            eye: Vec3::new(0.0, 0.0, 30.0),
            target: Vec3::new(0.0, 100.0, 30.0),
            fov_deg: 1.0,
            ..Default::default()
        });
        let opts =
            PathOptions { spp: 4, bounces: 0, denoise: false, keep_linear: Some(super::super::LinearStage::Radiance), ..PathOptions::default() };
        let map = |below: f32| {
            let mut e = crate::environment::Environment::uniform([3000.0; 3], 64, 32);
            e.rgb.iter_mut().skip(64 * 16).for_each(|c| *c = [below; 3]);
            e.visible = true;
            e.key = e.compute_key();
            e
        };
        for environment in [None, Some(std::sync::Arc::new(map(0.0)))] {
            let lighting = Lighting { sun: Some(crate::light::Light::DEFAULT), environment, ..Lighting::default() };
            let mut t = PathTracer::new(&gpu, &scene, &camera, &lighting, false, (8, 48), &opts, None).unwrap();
            while matches!(t.step(&gpu), PathStatus::Running { .. }) {}
            let rows: Vec<f32> =
                t.stats().linear.unwrap().chunks(8).map(|r| r.iter().map(|p| crate::pathtrace::luminance(*p)).sum::<f32>() / 8.0).collect();
            let (sky, land) = (rows[0], rows[47]);
            assert!(sky > 1000.0 && land > 100.0, "{rows:?}");
            assert!(rows.iter().all(|l| *l > 0.9 * sky.min(land)), "{rows:?}");
        }
    }

    #[test]
    fn horizon_plane_is_lit_like_near_terrain() {
        let Some(gpu) = compute() else { return };

        // Small terrain quad at z = 0, 4x4 m, centred at the origin.
        let mut terrain = Mesh::new("terrain", ArchId(1));
        terrain.positions = vec![[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]];
        terrain.indices = vec![0, 1, 2, 0, 2, 3];

        // Horizon mesh, kilometres across, at z = 0.
        let mut horizon = Mesh::new("terrain", ArchId(0));
        horizon.positions = vec![[-9500.0, -9500.0, 0.0], [9500.0, -9500.0, 0.0], [9500.0, 9500.0, 0.0], [-9500.0, 9500.0, 0.0]];
        horizon.indices = vec![0, 1, 2, 0, 2, 3];

        let scene = Scene3d { bounds: terrain.bounds(), meshes: vec![terrain], horizon: Some(horizon), lights: Vec::new(), ..Default::default() };

        // Camera looking level, seeing both the near terrain and the far horizon.
        let camera =
            Camera::Full(crate::camera::FullCamera::new(cadcraft_geom::Vec3::new(0.0, -5.0, 1.6), cadcraft_geom::Vec3::new(0.0, 1000.0, 1.6), 60.0));

        let opts = PathOptions { spp: 4, seed: 0, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene, &camera, &Lighting::default(), false, (32, 24), &opts, None).unwrap();
        let rgba = loop {
            match t.step(&gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => break rgba,
                s => panic!("{s:?}"),
            }
        };

        let w = 32;
        // The horizon line is near the middle of the image; the near terrain is below it.
        let mut horizon_sum = 0.0f32;
        let mut horizon_count = 0;
        let mut terrain_sum = 0.0f32;
        let mut terrain_count = 0;

        for x in 4..w - 4 {
            // Horizon: middle row.
            let i_h = (12 * w + x) as usize * 4;
            horizon_sum += (rgba[i_h] as f32 + rgba[i_h + 1] as f32 + rgba[i_h + 2] as f32) / 3.0;
            horizon_count += 1;

            // Near terrain: below the middle.
            let i_t = (18 * w + x) as usize * 4;
            terrain_sum += (rgba[i_t] as f32 + rgba[i_t + 1] as f32 + rgba[i_t + 2] as f32) / 3.0;
            terrain_count += 1;
        }

        let horizon_mean = horizon_sum / horizon_count as f32;
        let terrain_mean = terrain_sum / terrain_count as f32;

        // The horizon plane must be lit like the near terrain: within 12 per channel.
        assert!(
            (horizon_mean - terrain_mean).abs() < 12.0,
            "horizon {horizon_mean:.1} vs terrain {terrain_mean:.1}: the horizon plane must be lit like the near terrain"
        );
    }

    /// Creating a PathTracer must populate the gpu's shared pipelines slot, so subsequent
    /// PathTracers or irradiance() calls on the same gpu reuse the compiled pipelines.
    #[test]
    fn path_tracer_populates_the_shared_slot() {
        let Some(gpu) = compute() else { return };
        let slot_before = gpu.pipelines.lock().unwrap().is_some();
        let _t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &PathOptions::default(), None).unwrap();
        let slot_after = gpu.pipelines.lock().unwrap().is_some();
        if !slot_before {
            assert!(slot_after, "creating a PathTracer must populate the shared pipelines slot");
        }
    }

    /// irradiance() and PathTracer must share the same compiled pipelines on the same gpu:
    /// whichever runs first builds them, the other reuses them.
    #[test]
    fn irradiance_and_tracer_share_pipelines() {
        let Some(gpu) = compute() else { return };
        // Call irradiance first to build the pipelines.
        let probes = vec![[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]];
        irradiance(&gpu, &scene(), &Lighting::default(), false, &probes, &PathOptions { spp: 1, ..Default::default() }).unwrap();
        let after_irr = gpu.pipelines.lock().unwrap().as_ref().map(|p| std::sync::Arc::as_ptr(p));
        assert!(after_irr.is_some(), "irradiance must populate the shared pipelines slot");

        // Now create a PathTracer and verify it uses the same pipelines.
        let _t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &PathOptions::default(), None).unwrap();
        let after_tracer = gpu.pipelines.lock().unwrap().as_ref().map(|p| std::sync::Arc::as_ptr(p));
        assert_eq!(after_irr, after_tracer, "irradiance and PathTracer must share the same pipelines");
    }

    /// Separate ComputeGpu instances (even wrapping the same wgpu device) must have
    /// independent pipeline caches: building on one must not populate the other.
    #[test]
    fn invert_mat4_identity() {
        let m = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let inv = invert_mat4(&m);
        for i in 0..4 {
            for j in 0..4 {
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!((inv[i][j] - expected).abs() < 1e-6, "inv[{}][{}] = {}", i, j, inv[i][j]);
            }
        }
    }

    #[test]
    fn invert_mat4_translation() {
        // Column-major translation matrix.
        let m = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [3.0, 4.0, 5.0, 1.0]];
        let inv = invert_mat4(&m);
        // The inverse should be a translation by (-3, -4, -5).
        assert!((inv[3][0] - (-3.0)).abs() < 1e-6, "inv[3][0] = {}", inv[3][0]);
        assert!((inv[3][1] - (-4.0)).abs() < 1e-6, "inv[3][1] = {}", inv[3][1]);
        assert!((inv[3][2] - (-5.0)).abs() < 1e-6, "inv[3][2] = {}", inv[3][2]);
        assert!((inv[3][3] - 1.0).abs() < 1e-6, "inv[3][3] = {}", inv[3][3]);
    }

    #[test]
    fn invert_mat4_singular_returns_identity() {
        // A singular matrix (zero determinant).
        let m = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let inv = invert_mat4(&m);
        // Should return the identity.
        for i in 0..4 {
            for j in 0..4 {
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!((inv[i][j] - expected).abs() < 1e-6, "inv[{}][{}] = {}", i, j, inv[i][j]);
            }
        }
    }

    #[test]
    fn pixel_ray_centre_of_image() {
        // Identity inverse view-projection matrix.
        let inv_vp = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        // Center pixel of a 3x3 image.
        let ray = pixel_ray(&inv_vp, 1, 1, 3, 3);
        // With an identity matrix, the center pixel should give a ray pointing in the +z direction.
        assert!((ray[0] - 0.0).abs() < 1e-6, "ray[0] = {}", ray[0]);
        assert!((ray[1] - 0.0).abs() < 1e-6, "ray[1] = {}", ray[1]);
        assert!((ray[2] - 1.0).abs() < 1e-6, "ray[2] = {}", ray[2]);
    }

    #[test]
    fn separate_compute_gpu_instances_have_independent_pipeline_slots() {
        let Some(gpu) = compute() else { return };
        let own1 =
            ComputeGpu::new(gpu.device.clone(), gpu.queue.clone(), gpu.info.clone(), gpu.ray_query, gpu.pipeline_cache, gpu.adapter_key.clone());
        let own2 =
            ComputeGpu::new(gpu.device.clone(), gpu.queue.clone(), gpu.info.clone(), gpu.ray_query, gpu.pipeline_cache, gpu.adapter_key.clone());

        // Build pipelines for own1 only.
        let p1 = super::super::shaders::PtPipelines::shared(&own1, None).unwrap();
        assert!(own1.pipelines.lock().unwrap().is_some(), "own1 must have pipelines after shared()");
        assert!(own2.pipelines.lock().unwrap().is_none(), "own2 must not have pipelines yet");

        // Now build for own2; they must be different Arc instances.
        let p2 = super::super::shaders::PtPipelines::shared(&own2, None).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&p1, &p2), "separate ComputeGpu instances must have independent pipeline caches");
    }

    #[test]
    fn single_pixel_render() {
        let Some(gpu) = compute() else { return };
        let opts = PathOptions { spp: 4, spp_per_step: 2, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (1, 1), &opts, None).unwrap();
        loop {
            match t.step(&gpu) {
                PathStatus::Done { width, height, rgba } => {
                    assert_eq!(width, 1);
                    assert_eq!(height, 1);
                    assert_eq!(rgba.len(), 4);
                    return;
                }
                PathStatus::Running { .. } => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
    }

    #[test]
    fn furnace_extreme_values() {
        let Some(gpu) = compute() else { return };
        // Albedo near 0
        let opts1 =
            PathOptions { furnace: Some(super::super::Furnace { albedo: 0.001, emission: 1.0, ..Default::default() }), spp: 4, ..Default::default() };
        let mut t1 = PathTracer::new(&gpu, &furnace_scene(), &looking_inside(), &Lighting::default(), false, (8, 8), &opts1, None).unwrap();
        loop {
            match t1.step(&gpu) {
                PathStatus::Done { .. } => break,
                PathStatus::Running { .. } => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
        // Albedo near 1
        let opts2 =
            PathOptions { furnace: Some(super::super::Furnace { albedo: 0.999, emission: 1.0, ..Default::default() }), spp: 4, ..Default::default() };
        let mut t2 = PathTracer::new(&gpu, &furnace_scene(), &looking_inside(), &Lighting::default(), false, (8, 8), &opts2, None).unwrap();
        loop {
            match t2.step(&gpu) {
                PathStatus::Done { .. } => break,
                PathStatus::Running { .. } => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
        // Emission near 0
        let opts3 =
            PathOptions { furnace: Some(super::super::Furnace { albedo: 0.5, emission: 0.001, ..Default::default() }), spp: 4, ..Default::default() };
        let mut t3 = PathTracer::new(&gpu, &furnace_scene(), &looking_inside(), &Lighting::default(), false, (8, 8), &opts3, None).unwrap();
        loop {
            match t3.step(&gpu) {
                PathStatus::Done { .. } => break,
                PathStatus::Running { .. } => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
        // Emission near 1000
        let opts4 =
            PathOptions { furnace: Some(super::super::Furnace { albedo: 0.5, emission: 999.0, ..Default::default() }), spp: 4, ..Default::default() };
        let mut t4 = PathTracer::new(&gpu, &furnace_scene(), &looking_inside(), &Lighting::default(), false, (8, 8), &opts4, None).unwrap();
        loop {
            match t4.step(&gpu) {
                PathStatus::Done { .. } => break,
                PathStatus::Running { .. } => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
    }

    #[test]
    fn empty_scene_with_backdrop() {
        let Some(gpu) = compute() else { return };
        let backdrop = Backdrop::Colour { colour: [100, 150, 200] };
        let empty = Scene3d { backdrop: Some(backdrop), ..Default::default() };
        let opts = PathOptions { spp: 4, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &empty, &looking_up(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        let rgba = loop {
            match t.step(&gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => break rgba,
                s => panic!("{s:?}"),
            }
        };
        // All pixels should be the backdrop color since the scene is empty
        for i in 0..8 * 8 {
            let p = &rgba[i * 4..i * 4 + 4];
            assert_eq!(p[0], 100, "pixel {i} red");
            assert_eq!(p[1], 150, "pixel {i} green");
            assert_eq!(p[2], 200, "pixel {i} blue");
        }
    }

    #[test]
    fn preview_none_before_samples_some_after() {
        let Some(gpu) = compute() else { return };
        let opts = PathOptions { spp: 4, spp_per_step: 2, denoise: false, ..Default::default() };
        let mut t = PathTracer::new(&gpu, &scene(), &camera(), &Lighting::default(), false, (8, 8), &opts, None).unwrap();
        // Before any samples, preview should be None
        assert!(t.preview(&gpu).is_none(), "preview before samples should be None");
        // After one step, preview should be Some
        t.step(&gpu);
        assert!(t.preview(&gpu).is_some(), "preview after samples should be Some");
    }

    /// A hostile sun intensity is written as 0 lux; the flags still say the sun is there.
    #[test]
    fn frame_sun_ignores_a_non_finite_intensity() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.intensity = f64::NAN;
        let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        frame_sun(&mut f, &Lighting { look, ..Lighting::default() });
        assert_ne!(f.flags & FRAME_SUN, 0, "a NaN intensity is still a sun");
        assert_eq!(f.sun_rgb, [0.0; 4], "a NaN intensity must never reach the kernel");
        let mut neg = cadcraft_doc::arch::Look::default();
        neg.sun.intensity = -50_000.0;
        let mut g = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        frame_sun(&mut g, &Lighting { look: neg, ..Lighting::default() });
        assert_eq!(g.sun_rgb, [0.0; 4], "a negative intensity is written as 0");
    }

    /// A moon that is not lit, not finite, or points at nothing sets no moon fields.
    #[test]
    fn frame_moon_ignores_a_non_positive_or_non_finite_lux() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = false;
        for moon in [
            Some(([0.0, 0.0, 1.0], 0.0)),
            Some(([0.0, 0.0, 1.0], f32::NAN)),
            Some(([f64::NAN, 0.0, 1.0], 0.25)),
            Some(([0.0, f64::INFINITY, 1.0], 0.25)),
            Some(([0.0, 0.0, 1.0], -0.25)),
        ] {
            let mut f = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
            let mut aux = vec![1.0f32, 2.0];
            frame_lighting(&mut f, &mut aux, &Lighting { sun: None, moon, look: look.clone(), ..Lighting::default() }, None, &PathOptions::default());
            assert_eq!(f.flags & FRAME_MOON, 0, "{moon:?} must set no moon flag");
            assert_eq!(f.moon_rgb, [0.0; 4], "{moon:?}");
            assert_eq!(aux, [1.0, 2.0], "aux is untouched");
        }
    }

    /// `frame_environment` appends the baked table to the aux buffer and records the three offsets
    /// the kernel binary-searches (`env`, `env_aux`, `env_params.x`), the visible bit, and it clears
    /// the gradient sky the map replaces.
    #[test]
    fn frame_environment_offsets_point_at_the_packed_table() {
        use super::super::scene_gpu::{FRAME_ENV, FRAME_SKY};
        let e = crate::environment::Environment::uniform([0.25, 0.5, 1.0], 16, 8);
        let table = super::super::env::env_table(&e);
        let packed = table.packed();
        let lighting = Lighting {
            sun: None,
            look: cadcraft_doc::arch::Look::default(),
            environment: Some(std::sync::Arc::new(e.clone())),
            ..Lighting::default()
        };
        let mut f = GpuFrame { flags: FRAME_SKY, look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![7.0f32, 8.0];
        super::frame_environment(&mut f, &mut aux, &lighting);
        assert_ne!(f.flags & FRAME_ENV, 0, "FRAME_ENV must be set");
        assert_eq!(f.flags & FRAME_SKY, 0, "the map replaces the gradient sky");
        assert_eq!(f.env[0], 2, "the table starts after the floats already in aux");
        assert_eq!((f.env[1], f.env[2]), (table.width, table.height));
        assert_eq!(f.env[3], 3, "present and visible");
        let rad = table.radiance.len() as u32;
        assert_eq!(f.env_aux[0], 2 + rad);
        assert_eq!(f.env_aux[1], 2 + rad + table.marginal.len() as u32);
        assert_eq!((f.env_aux[2], f.env_aux[3]), (0, 0));
        assert_eq!(f.env_params[0], table.total);
        assert_eq!(&aux[..2], [7.0, 8.0], "the IES tables stay first");
        let base = f.env[0] as usize;
        assert_eq!(&aux[base..base + packed.len()], packed.as_slice(), "aux holds the packed table");

        // A light-only environment keeps the present bit and drops the visible one.
        let light_only = crate::environment::Environment { visible: false, ..e };
        let lighting = Lighting {
            sun: None,
            look: cadcraft_doc::arch::Look::default(),
            environment: Some(std::sync::Arc::new(light_only)),
            ..Lighting::default()
        };
        let mut g = GpuFrame { look: [1, 0, 0, 0], ..Default::default() };
        let mut aux2 = vec![];
        super::frame_environment(&mut g, &mut aux2, &lighting);
        assert_ne!(g.flags & FRAME_ENV, 0);
        assert_eq!(g.env[3] & 2u32, 0, "a light-only environment is not the picture background");
    }

    /// An environment with nothing in it (no weight anywhere) sets no frame fields and leaves the
    /// gradient sky and the aux buffer alone.
    #[test]
    fn frame_environment_ignores_an_unusable_environment() {
        use super::super::scene_gpu::FRAME_SKY;
        let dark = crate::environment::Environment::uniform([0.0; 3], 8, 4);
        assert!(super::super::env::env_table(&dark).total == 0.0, "a dark map has nothing to sample");
        let lighting = Lighting { sun: None, environment: Some(std::sync::Arc::new(dark)), ..Lighting::default() };
        let mut f = GpuFrame { flags: FRAME_SKY, look: [1, 0, 0, 0], ..Default::default() };
        let mut aux = vec![1.0f32];
        super::frame_environment(&mut f, &mut aux, &lighting);
        assert_eq!(f.flags, FRAME_SKY, "nothing is added");
        assert_eq!(f.env, [0; 4]);
        assert_eq!(f.env_aux, [0; 4]);
        assert_eq!(f.env_params, [0.0; 4]);
        assert_eq!(aux, [1.0], "the aux buffer is untouched");
    }

    /// The unit ray through a pixel centre of a view-projection that carries no direction (a
    /// singular or degenerate matrix) is straight up, and every component of every ray is finite.
    #[test]
    fn pixel_ray_falls_back_when_the_matrix_carries_no_direction() {
        for singular in
            [[[0.0; 4]; 4], [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]], [[f64::MAX as f32; 4]; 4]]
        {
            let vp: [[f32; 4]; 4] = singular.map(|row| row.map(|v| v as f32));
            let inv = invert_mat4(&vp);
            for (x, y) in [(0, 0), (1, 1), (7, 3)] {
                let ray = pixel_ray(&inv, x, y, 8, 8);
                assert!(ray.iter().all(|c| c.is_finite()), "{vp:?} at ({x}, {y}): {ray:?}");
                let len = (ray[0] * ray[0] + ray[1] * ray[1] + ray[2] * ray[2]).sqrt();
                assert!((len - 1.0).abs() < 1e-6, "{vp:?} at ({x}, {y}): length {len}");
            }
        }
        // A 1x1 still: the guards on the size mean no division by zero.
        let inv = invert_mat4(&[[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);
        let ray = pixel_ray(&inv, 0, 0, 1, 1);
        assert!(ray.iter().all(|c| c.is_finite()), "{ray:?}");
    }
}
