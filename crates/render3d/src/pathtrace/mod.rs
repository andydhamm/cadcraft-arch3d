//! Path-traced Finalize Render (phase 11): a wgpu compute path tracer over a BVH of the scene's
//! triangles, progressive (samples accumulate and the image refines until a target or a cancel),
//! with bounced light, the sun and sky, every fixture (shadow rays toward the lights), rectangular
//! area lights, emissive materials, glossy and mirror reflections from the PBR roughness and
//! metalness, glass with refraction and Fresnel, IES distributions, and an edge-aware denoiser
//! guided by albedo and normal buffers. The phase-10 shadow-mapped still stays as the raster
//! Finalize, the only one where the device has no compute shaders (the web build's WebGL2).
//!
//! Units: radiance in cd/m² (nits). A fixture of intensity `I` cd gives `I·cos/d²` lux; the sun
//! gives [`SUN_LUX`] on a surface facing it; the sky's radiance runs from [`SKY_HORIZON_NITS`] at the
//! horizon to [`SKY_ZENITH_NITS`] overhead. A fixture's RGB is its colour divided by the colour's
//! [`luminance`], so its luminance is its candela and `illuminance` in lux is the luminance of the
//! irradiance. Pixels are `ACES(L · exposure)`, sRGB-encoded: the night exposure is the scene's
//! (`lights::DEFAULT_EXPOSURE`, as raster), with the sun on it is [`DAY_EXPOSURE`] (a white surface
//! facing the sun reads white).
//!
//! Modules: [`device`] (the compute device), [`scene_gpu`] (the scene as GPU buffers and a CPU
//! reference traversal), [`shaders`] (the WGSL and its pipelines), [`tracer`] (the progressive
//! driver and the irradiance probes), [`denoise`] (the à-trous filter), [`cache`] (the on-disk
//! pipeline cache).

mod adaptive;
#[cfg(test)]
mod adaptive_tests;
#[cfg(test)]
mod bsdf_tests;
#[cfg(test)]
mod bsdf_trans_tests;
pub mod cache;
pub mod denoise;
pub mod device;
mod edge_table;
pub mod env;
#[cfg(test)]
mod glass_tests;
mod glow;
pub mod learned;
mod lens;
pub mod maps;
#[cfg(test)]
mod maps_tests;
#[cfg(test)]
mod outlook_tests;
mod passes;
mod post;
pub mod rt;
pub mod scene_gpu;
pub mod shaders;
pub mod spec_albedo;
pub mod tracer;

#[cfg(test)]
mod traverse_tests;

#[cfg(test)]
mod bsdf_ext_tests;

pub use device::{ComputeGpu, request_compute};
pub use tracer::{PathTracer, irradiance};

/// Samples per pixel a Finalize aims for, and the most a request may ask for.
pub const DEFAULT_SPP: u32 = 256;
pub const MAX_SPP: u32 = 65_536;
/// Bounces traced in full before Russian roulette takes over, and the most a request may ask for.
/// `0` = direct light only (no bounce, no roulette).
pub const DEFAULT_BOUNCES: u32 = 4;
pub const MAX_BOUNCES: u32 = 32;
/// Hard cap on a path's length, roulette included.
pub const MAX_PATH_DEPTH: u32 = 64;
/// Samples per pixel one step adds (a step stays short so the pane keeps drawing).
pub const DEFAULT_SPP_PER_STEP: u32 = 4;
/// Most intermediate images a request may write (`snapshots`).
pub const MAX_SNAPSHOTS: usize = 8;
/// Daylight: the sun's illuminance on a surface facing it (lx), the sky's radiance (nits).
pub const SUN_LUX: f32 = 100_000.0;
pub const SKY_ZENITH_NITS: f32 = 2_500.0;
pub const SKY_HORIZON_NITS: f32 = 5_000.0;
/// Exposure with the sun on: a white Lambertian surface facing the sun reads 1.0 before tone mapping.
pub const DAY_EXPOSURE: f32 = std::f32::consts::PI / SUN_LUX;
pub const NIGHT_EXPOSURE: f32 = crate::lights::DEFAULT_EXPOSURE;

/// How the path tracer chooses the still's exposure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Exposure {
    /// Auto-expose from the rendered image when the sun is on; otherwise keep the night exposure.
    #[default]
    Auto,
    /// Use this fixed display exposure directly.
    Fixed(f32),
}

/// The white-furnace test: every surface diffuse with `albedo`, emitting `emission` nits, the
/// lights, sun and sky off and the environment at `emission / (1 − albedo)` (what a closed box
/// converges to), so every pixel converges to that value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Furnace {
    pub albedo: f32,
    pub emission: f32,
}

impl Furnace {
    /// The radiance every pixel converges to.
    pub fn expected(&self) -> f32 {
        self.emission / (1.0 - self.albedo)
    }
}

/// What a path-traced render does.
#[derive(Clone, Debug, PartialEq)]
pub struct PathOptions {
    /// Samples per pixel to reach (1..=[`MAX_SPP`]).
    pub spp: u32,
    /// Full bounces before Russian roulette (0..=[`MAX_BOUNCES`]).
    pub bounces: u32,
    /// The random sequence: the same seed gives the same image on the same adapter.
    pub seed: u32,
    /// Run the denoiser on the final image.
    pub denoise: bool,
    /// Use hardware ray queries where the adapter has them (the image must match the compute path).
    pub rt: bool,
    /// Exposure used to resolve the image to display output.
    pub exposure: Exposure,
    /// Samples per pixel each [`PathTracer::step`] adds.
    pub spp_per_step: u32,
    pub furnace: Option<Furnace>,
    /// Sample counts at which [`PathTracer::step`] keeps an image (ascending, each <= `spp`).
    pub snapshots: Vec<u32>,
    /// The tone curve of the resolve (`exposure::TONE_ACES`, `TONE_HABLE`, `TONE_NONE`); the
    /// furnace test uses it too. Default ACES.
    pub tone_map: u32,
    /// The Lambert calibration albedo: every surface becomes pure Lambert with this albedo
    /// (`scene_gpu::apply_lambert`, filled by p19-exposure-2).
    pub lambert: Option<f32>,
    /// Edge rounding (default off).
    pub edges: cadcraft_doc::arch::EdgeMode,
    /// The full layered material model.
    pub materials_full: bool,
    /// Procedural material variation.
    pub variation: bool,
    /// Firefly clamp in display units at the still's starting exposure; `None` = none.
    pub clamp: Option<f32>,
    /// Adaptive sampling: `spp` is the per-pixel cap.
    pub adaptive: bool,
    /// Adaptive noise target; `None` = none.
    pub noise_target: Option<f32>,
    /// Adaptive time budget in seconds; `None` = unlimited.
    pub time_budget: Option<f32>,
    /// Which denoiser runs (used only when `denoise` is true).
    pub denoise_mode: cadcraft_doc::arch::DenoiseMode,
    /// Which learned denoiser model.
    pub denoise_model: cadcraft_doc::arch::DenoiseModel,
    /// Feed a roughness guide to the denoiser.
    pub roughness_guide: bool,
    /// Keep the linear image in [`PathStats::linear`] at this stage.
    pub keep_linear: Option<LinearStage>,
    /// The triangles sharing the geometry of copies must save (`arch3d::copies::Copies::of`).
    pub worth_sharing: usize,
    /// The style and the inks of the raster still that stands in where there are no compute shaders
    /// ([`crate::FinalRender::in_style`]). A path-traced picture has no style.
    pub fallback_style: (crate::Style, crate::Inks),
}

/// Which linear image [`PathOptions::keep_linear`] keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinearStage {
    /// The radiance before exposure and film.
    Radiance,
    /// After exposure and film, before tone mapping.
    Film,
}

/// Why a render stopped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StopReason {
    /// It reached its samples per pixel.
    #[default]
    Samples,
    /// The noise estimate fell below the target.
    NoiseTarget,
    /// The time budget ran out.
    TimeBudget,
}

impl StopReason {
    /// `samples`, `noise target` or `time budget`.
    pub fn name(self) -> &'static str {
        match self {
            StopReason::Samples => "samples",
            StopReason::NoiseTarget => "noise target",
            StopReason::TimeBudget => "time budget",
        }
    }
}

impl Default for PathOptions {
    fn default() -> Self {
        PathOptions {
            spp: DEFAULT_SPP,
            bounces: DEFAULT_BOUNCES,
            seed: 0,
            denoise: true,
            rt: false,
            exposure: Exposure::Auto,
            spp_per_step: DEFAULT_SPP_PER_STEP,
            furnace: None,
            snapshots: Vec::new(),
            tone_map: crate::exposure::TONE_ACES,
            lambert: None,
            edges: cadcraft_doc::arch::EdgeMode::Off,
            materials_full: false,
            variation: false,
            clamp: None,
            adaptive: false,
            noise_target: None,
            time_budget: None,
            denoise_mode: cadcraft_doc::arch::DenoiseMode::Filter,
            denoise_model: cadcraft_doc::arch::DenoiseModel::Auto,
            roughness_guide: false,
            keep_linear: None,
            worth_sharing: cadcraft_arch3d::copies::WORTH_SHARING,
            fallback_style: Default::default(),
        }
    }
}

/// Linear radiance over a still's pixels, before exposure (the furnace test reads it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RadianceStats {
    pub min: f32,
    pub max: f32,
    pub mean: f32,
}

/// Whether the compiled pipelines came from the disk cache.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheOutcome {
    /// The backend has no pipeline cache (anything but Vulkan), or no cache directory.
    #[default]
    Unsupported,
    /// There was no cache file for this adapter; one is written after the render.
    Miss,
    /// The pipelines were created from this adapter's cache file.
    Hit,
}

impl CacheOutcome {
    /// `unsupported`, `miss` or `hit` (the reply's `pipelineCache`).
    pub fn name(self) -> &'static str {
        match self {
            CacheOutcome::Unsupported => "unsupported",
            CacheOutcome::Miss => "miss",
            CacheOutcome::Hit => "hit",
        }
    }
}

/// What a path-traced render did.
#[derive(Clone, Debug, PartialEq)]
pub struct PathStats {
    /// Samples per pixel accumulated so far.
    pub spp_done: u32,
    pub denoised: bool,
    /// Hardware ray queries were used.
    pub rt: bool,
    /// Why `rt` was asked for on a device with ray queries but the compute path rendered instead (the
    /// ray-query pipelines failed to build); `None` when they were used or not asked for.
    pub rt_error: Option<String>,
    pub pipeline_cache: CacheOutcome,
    /// The display exposure used for the final image.
    pub exposure: f32,
    /// Linear radiance over the pixels (every render reports it; the furnace test checks it).
    pub radiance: Option<RadianceStats>,
    /// `(spp, rgba)` images kept at the requested `snapshots`.
    pub snapshots: Vec<(u32, Vec<u8>)>,
    /// Why the render stopped.
    pub stop: StopReason,
    /// The final noise estimate (0 when not measured).
    pub noise: f32,
    /// Mean, least and most samples per pixel.
    pub spp_mean: f32,
    pub spp_min: u32,
    pub spp_max: u32,
    /// Samples taken over all pixels.
    pub samples_total: u64,
    /// Seconds spent tracing.
    pub seconds: f32,
    /// Fraction of radiance the firefly clamp removed.
    pub clamp_loss: f32,
    /// The denoiser that ran; `None` when nothing ran.
    pub denoiser: cadcraft_doc::arch::DenoiseMode,
    /// Why the requested denoiser fell back to another, if it did.
    pub denoise_fallback: Option<String>,
    /// Seconds spent denoising.
    pub denoise_seconds: f32,
    /// Pixels a side of the material images as drawn, 0 without any.
    pub texture_edge: u32,
    /// Why material images are drawn smaller than they are, or as their mean colour.
    pub texture_note: Option<String>,
    /// The kept linear image (`keep_linear`), row 0 at the top.
    pub linear: Option<Vec<[f32; 3]>>,
}

impl Default for PathStats {
    fn default() -> Self {
        PathStats {
            spp_done: 0,
            denoised: false,
            rt: false,
            rt_error: None,
            pipeline_cache: CacheOutcome::default(),
            exposure: 0.0,
            radiance: None,
            snapshots: Vec::new(),
            stop: StopReason::Samples,
            noise: 0.0,
            spp_mean: 0.0,
            spp_min: 0,
            spp_max: 0,
            samples_total: 0,
            seconds: 0.0,
            clamp_loss: 0.0,
            // `None`: nothing ran (the doc enum's own default is the filter).
            denoiser: cadcraft_doc::arch::DenoiseMode::None,
            denoise_fallback: None,
            denoise_seconds: 0.0,
            texture_edge: 0,
            texture_note: None,
            linear: None,
        }
    }
}

/// Where a path-traced render is.
#[derive(Clone, Debug, PartialEq)]
pub enum PathStatus {
    /// Still working: `progress` 0..1 and the samples per pixel reached.
    Running {
        progress: f32,
        spp: u32,
    },
    /// Finished: the RGBA8 pixels (`width·height·4`, rows top to bottom).
    Done {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Cancelled,
    Failed(String),
}

/// Rec. 709 luminance of linear RGB.
pub fn luminance(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

pub use crate::exposure::auto_exposure_from_luminances;

#[cfg(test)]
mod lights_tests;

#[cfg(test)]
mod clamp_tests;

#[cfg(test)]
mod kernel_tests;

#[cfg(test)]
mod lens_tests;

#[cfg(test)]
mod sun_disc_tests;

#[cfg(test)]
mod edges_tests;

#[cfg(test)]
mod variation_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_options_defaults_are_todays() {
        use cadcraft_doc::arch::{DenoiseMode, DenoiseModel, EdgeMode};
        let o = PathOptions::default();
        assert_eq!((o.spp, o.bounces, o.denoise), (DEFAULT_SPP, DEFAULT_BOUNCES, true));
        assert_eq!(o.edges, EdgeMode::Off);
        assert!(!o.materials_full && !o.variation && !o.adaptive && !o.roughness_guide);
        assert!(o.clamp.is_none() && o.noise_target.is_none() && o.time_budget.is_none() && o.keep_linear.is_none());
        assert_eq!((o.denoise_mode, o.denoise_model), (DenoiseMode::Filter, DenoiseModel::Auto));
        let s = PathStats::default();
        assert_eq!(s.stop, StopReason::Samples);
        assert_eq!(s.denoiser, DenoiseMode::None);
        assert!(s.linear.is_none() && s.denoise_fallback.is_none());
        assert_eq!(StopReason::NoiseTarget.name(), "noise target");
        assert_eq!(StopReason::TimeBudget.name(), "time budget");
        assert_eq!(StopReason::Samples.name(), "samples");
    }

    #[test]
    fn furnace_converges_to_emission_over_one_minus_albedo() {
        let f = Furnace { albedo: 0.5, emission: 1.0 };
        assert!((f.expected() - 2.0).abs() < 1e-6);
    }

    #[test]
    fn day_exposure_maps_full_sun_on_white_to_one() {
        let radiance = SUN_LUX / std::f32::consts::PI;
        assert!((radiance * DAY_EXPOSURE - 1.0).abs() < 1e-6);
        assert!((luminance([1.0, 1.0, 1.0]) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn cache_outcomes_have_reply_names() {
        assert_eq!([CacheOutcome::Unsupported, CacheOutcome::Miss, CacheOutcome::Hit].map(|c| c.name()), ["unsupported", "miss", "hit"]);
    }

    #[test]
    fn auto_exposure_lifts_a_dim_daylit_still() {
        let lum = [0.01, 0.01, 0.1];
        let e = auto_exposure_from_luminances(&lum, &[true, true, true]);
        assert!(e > DAY_EXPOSURE, "auto exposure kept the daylit setting: {e}");
        assert!(e <= NIGHT_EXPOSURE, "auto exposure exceeded the night ceiling: {e}");
    }

    #[test]
    fn a_fixed_exposure_is_used_as_given() {
        let e = match Exposure::Fixed(0.25) {
            Exposure::Fixed(x) => x,
            Exposure::Auto => panic!("auto exposure should not be chosen here"),
        };
        assert_eq!(e, 0.25);
    }

    #[test]
    fn night_keeps_the_night_exposure() {
        let lum = [1.0, 2.0, 5.0];
        let e = auto_exposure_from_luminances(&lum, &[true, true, true]);
        assert_eq!(e, NIGHT_EXPOSURE, "bright hits should clamp to the night exposure: {e}");
    }

    #[test]
    fn apply_lambert_makes_every_material_diffuse() {
        use super::scene_gpu::{GpuMaterial, GpuScene, LENS_NITS, MAT_EMIT_CAMERA_ONLY, apply_lambert};

        let mut scene = GpuScene::default();
        scene.materials.push(GpuMaterial {
            albedo: [0.1, 0.2, 0.3],
            metallic: 0.5,
            roughness: 0.2,
            ior: 1.5,
            transmission: 0.5,
            emission: [0.1, 0.2, 0.3],
            flags: 0,
            ..Default::default()
        });
        scene.materials.push(GpuMaterial {
            albedo: [0.5, 0.5, 0.5],
            metallic: 1.0,
            roughness: 0.0,
            ior: 1.0,
            transmission: 1.0,
            emission: [LENS_NITS, LENS_NITS, LENS_NITS],
            flags: MAT_EMIT_CAMERA_ONLY,
            ..Default::default()
        });

        apply_lambert(&mut scene, 0.5);

        // Every material is now a pure Lambert.
        for m in &scene.materials {
            assert_eq!(m.albedo, [0.5, 0.5, 0.5]);
            assert_eq!(m.metallic, 0.0);
            assert_eq!(m.roughness, 1.0);
            assert_eq!(m.ior, 1.0);
            assert_eq!(m.transmission, 0.0);
        }

        // Emission is kept only on light lenses (MAT_EMIT_CAMERA_ONLY).
        assert_eq!(scene.materials[0].emission, [0.0, 0.0, 0.0], "non-lens emission cleared");
        assert_eq!(scene.materials[1].emission, [LENS_NITS, LENS_NITS, LENS_NITS], "lens emission kept");
        assert_eq!(scene.materials[1].flags, MAT_EMIT_CAMERA_ONLY, "lens flag kept");
    }

    /// Furnace with albedo 0: expected equals emission (no bounce).
    #[test]
    fn furnace_with_albedo_zero() {
        let f = Furnace { albedo: 0.0, emission: 2.0 };
        assert!((f.expected() - 2.0).abs() < 1e-6, "albedo 0: expected = emission");
    }

    /// Furnace with albedo near 1: expected is very large but finite.
    #[test]
    fn furnace_with_albedo_near_one() {
        let f = Furnace { albedo: 0.99, emission: 1.0 };
        let expected = f.expected();
        assert!((expected - 100.0).abs() < 1e-3, "albedo 0.99: expected = 100 * emission, got {}", expected);
        assert!(expected.is_finite(), "expected must be finite");

        // Very close to 1
        let f2 = Furnace { albedo: 0.999, emission: 1.0 };
        let expected2 = f2.expected();
        assert!((expected2 - 1000.0).abs() < 1.0, "albedo 0.999: expected = 1000 * emission, got {}", expected2);
        assert!(expected2.is_finite(), "expected must be finite");
    }

    /// Furnace with albedo 1.0: division by zero, expected is infinite.
    #[test]
    fn furnace_albedo_one_diverges() {
        let f = Furnace { albedo: 1.0, emission: 1.0 };
        assert!(f.expected().is_infinite(), "albedo 1.0: expected must be infinite");
    }

    /// Furnace with albedo > 1.0: expected is negative (unphysical but defined).
    #[test]
    fn furnace_albedo_greater_than_one() {
        let f = Furnace { albedo: 1.5, emission: 1.0 };
        let expected = f.expected();
        assert!(expected < 0.0, "albedo > 1.0: expected must be negative, got {}", expected);
        assert!((expected - (-2.0)).abs() < 1e-6, "albedo 1.5: expected = -2 * emission, got {}", expected);
    }
}
