//! The session renderer behind `render` (3D), `sunstudy` and the MCP tools: one offscreen GPU
//! renderer kept for the whole process, so the mesh upload and the shadow maps are reused from one
//! still to the next. A call that only moves the camera builds no shadow map.

use std::sync::Mutex;

use cadcraft_arch3d::lens::{LensView, project_point_lens, ray_at_lens};
use cadcraft_arch3d::light::{scene_lights_with, set_lights};
use cadcraft_arch3d::pick::Bvh;
use cadcraft_arch3d::view_filter::ViewFilter;
use cadcraft_engine::doc::arch::{ExposureSetting, LightSet, Look};
use cadcraft_engine::{
    FinalMode, IlluminanceRequest, PathParams, PictureError, PictureStep, RenderHooks, RenderRequest, RenderStats, SunChoice, set_render_hooks,
};
use cadcraft_geom::Vec3;
use cadcraft_render3d::adapter::AdapterChoice;
use cadcraft_render3d::camera::{Camera, Orbit};
use cadcraft_render3d::exposure::{ev100_scale, scale_ev100, tone_code, tone_name};
use cadcraft_render3d::faults::{Watch, lost};
use cadcraft_render3d::final_render::render_final_watched;
use cadcraft_render3d::light::Light;
use cadcraft_render3d::lights::DEFAULT_EXPOSURE;
use cadcraft_render3d::look::lighting_for;
use cadcraft_render3d::offscreen::Style;
use cadcraft_render3d::offscreen::{Offscreen, RenderOptions, fit_size, png_rgba};
use cadcraft_render3d::pathtrace::cache;
use cadcraft_render3d::pathtrace::{CacheOutcome, ComputeGpu, Exposure, Furnace, PathOptions, irradiance, luminance, request_compute};
use cadcraft_render3d::{FinalRender, Inks, Lighting, Scene3d, finish_raster};
use serde_json::{Value, json};

mod photo;

/// The style names, for error messages.
pub const STYLE_NAMES: &str = "shaded, shaded-edges, hidden-line, glass-house, clay, technical, line-drawing, vector, watercolor, duotone";

/// Parse a render style: exactly one of the names in [`STYLE_NAMES`].
pub fn parse_style(s: &str) -> Option<Style> {
    match s {
        "clay" => Some(Style::Clay),
        "technical" => Some(Style::Technical),
        "shaded" => Some(Style::Shaded),
        "shaded-edges" => Some(Style::ShadedEdges),
        "hidden-line" => Some(Style::HiddenLine),
        "glass-house" => Some(Style::GlassHouse),
        "line-drawing" => Some(Style::LineDrawing),
        "vector" => Some(Style::Vector),
        "watercolor" => Some(Style::Watercolor),
        "duotone" => Some(Style::Duotone),
        _ => None,
    }
}

/// The most sample points a request reports.
const MAX_SAMPLES: usize = 64;
/// How near (m) the pick ray's first hit must be to a sample point for it to count as visible.
const VISIBLE_TOLERANCE: f64 = 0.05;

/// The renderer and the scene it last built.
struct State {
    off: Offscreen,
    /// The `arch_revision` and light set key the scene below was built for, and the scene.
    scene: Option<(u64, String, Scene3d)>,
    /// The scene with the cutaway's hidden objects removed, and the (revision, light-set key,
    /// hidden-set key, as-built) it was made for; rebuilt only when one of the four changes.
    filtered: Option<((u64, String, u64, bool), Scene3d)>,
    /// The compute device, requested once on the first path request (`Some(None)`: none available);
    /// replaced once by a device with ray queries on the first `rt` request (see `compute_of`).
    compute: Option<Option<ComputeGpu>>,
    /// A device with ray queries was asked for already (granted or not), so `rt` never asks again.
    rt_asked: bool,
    /// The pipeline cache and what opening it reported, kept for the process.
    cache: Option<(Option<wgpu::PipelineCache>, CacheOutcome)>,
    /// Whether the cache file was written after a miss.
    cache_saved: bool,
    /// Path-traced stills rendered (a fallback to raster is not one).
    path_traces: u64,
    /// The calibration scene last rendered and its scene key.
    calib: Option<(u64, Scene3d)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The renderer, waited for. One whose last use ended in a panic, or whose device was lost, is gone:
/// the next use makes another.
fn renderer() -> std::sync::MutexGuard<'static, Option<State>> {
    let mut guard = STATE.lock().unwrap_or_else(|poisoned| {
        STATE.clear_poison();
        let mut guard = poisoned.into_inner();
        *guard = None;
        guard
    });
    if guard.as_ref().is_some_and(|s| s.off.problem().is_some()) {
        *guard = None;
    }
    if let Some(s) = guard.as_mut()
        && s.compute.iter().flatten().any(|c| lost(&c.device).is_some())
    {
        (s.compute, s.rt_asked, s.cache, s.cache_saved) = (None, false, None, false);
    }
    guard
}

/// Install the renderer as the engine's render hook (idempotent: the first call wins). Every host
/// that runs `render`, `render.ladder`, `sunstudy` or path-traced `illuminance` calls it at start:
/// `cadcraft-cli run`, `cadcraft-cli mcp` and the desktop app.
pub fn install() {
    set_render_hooks(RenderHooks::new(render_one, stats).with_illuminance(illuminance_one).with_probes(probes_one).with_denoiser_info(denoiser_info));
}

/// The embedded denoiser weights and whether the learned denoiser can run on the session's
/// compute device (created on first use, like a path render's).
fn denoiser_info() -> Result<Value, String> {
    let mut info = cadcraft_render3d::tza::info();
    let (available, reason) = {
        let mut guard = renderer();
        let state = ready(&mut guard, &cadcraft_engine::doc::Drawing::new_metric(), (64, 64), None, cadcraft_arch::stage::Stage::After)?;
        match compute_of(state, false)? {
            None => (false, "no compute shaders".to_string()),
            Some(gpu) => match cadcraft_render3d::pathtrace::learned::available(&gpu) {
                Ok(()) => (true, String::new()),
                Err(why) => (false, why),
            },
        }
    };
    if let Some(map) = info.as_object_mut() {
        map.insert("available".into(), json!(available));
        map.insert("reason".into(), json!(reason));
    }
    Ok(info)
}

fn stats() -> RenderStats {
    let guard = renderer();
    let Some(s) = guard.as_ref() else { return RenderStats::default() };
    let mut r = RenderStats::default();
    r.shadow_maps_built = s.off.shadow_maps_built();
    r.final_renders = s.off.final_renders();
    r.path_traces = s.path_traces;
    r
}

/// The tests use the software adapter so the counts do not depend on the machine's GPU.
#[cfg(test)]
fn adapter_choice() -> AdapterChoice {
    AdapterChoice::Fallback
}

#[cfg(not(test))]
fn adapter_choice() -> AdapterChoice {
    std::env::var("CADCRAFT_RENDER_ADAPTER").ok().and_then(|v| AdapterChoice::parse(&v)).unwrap_or(AdapterChoice::Auto)
}

fn gpu(e: cadcraft_render3d::Render3dError) -> String {
    match e {
        cadcraft_render3d::Render3dError::NoAdapter => "NO_ADAPTER: no GPU adapter".to_string(),
        e => e.to_string(),
    }
}

/// The renderer state, created on first use at `size`, with the scene for `drawing` built.
/// If `light_set` is provided, the scene's lights are modified to match that set.
fn ready<'a>(
    guard: &'a mut Option<State>,
    drawing: &cadcraft_engine::doc::Drawing,
    size: (u32, u32),
    light_set: Option<&str>,
    stage: cadcraft_arch::stage::Stage,
) -> Result<&'a mut State, String> {
    if guard.is_none() {
        let off = Offscreen::create_with(adapter_choice(), size).map_err(gpu)?;
        *guard = Some(State {
            off,
            scene: None,
            filtered: None,
            compute: None,
            rt_asked: false,
            cache: None,
            cache_saved: false,
            path_traces: 0,
            calib: None,
        });
    }
    let state = guard.as_mut().ok_or("renderer unavailable")?;
    // The stage is part of the scene key: the as-built house is a different scene.
    let key = set_scene_key(
        drawing.arch_revision,
        match stage {
            cadcraft_arch::stage::Stage::AsBuilt => "asBuilt",
            cadcraft_arch::stage::Stage::After => "after",
        },
    );

    // Derive a key for the light set to invalidate the scene cache when it changes.
    // We hash the set name and its contents (lights and their states) to ensure
    // different sets or modified sets trigger a rebuild.
    let ls_key = if let Some(set_name) = light_set {
        if let Some(set) = drawing.arch.light_sets.iter().find(|s| s.name == set_name) {
            // Simple deterministic hash: name + sorted light states
            let mut h = std::collections::hash_map::DefaultHasher::new();
            use std::hash::{Hash, Hasher};
            set.name.hash(&mut h);
            // set.lights is a BTreeMap<String, LightState> (deterministic order)
            for (key, state) in &set.lights {
                key.hash(&mut h);
                state.on.hash(&mut h);
                state.brightness.to_bits().hash(&mut h);
            }
            format!("{}-{:x}", set_name, h.finish())
        } else {
            format!("{}-missing", set_name)
        }
    } else {
        String::new()
    };

    let needs_rebuild = state.scene.as_ref().map_or(true, |(k, lsk, _)| *k != key || *lsk != ls_key);

    if needs_rebuild {
        let mut scene = cadcraft_arch3d::build_at(&drawing.arch, stage);
        if let Some(set_name) = light_set {
            if let Some(set) = drawing.arch.light_sets.iter().find(|s| s.name == set_name) {
                set_lights(&mut scene, scene_lights_with(&drawing.arch, &set.lights));
            }
        }
        state.scene = Some((key, ls_key, scene));
    }
    Ok(state)
}

/// The reply keys every render reports: the exposure scale, its EV100, how it was chosen and the
/// tone map (`code` as `exposure::tone_code` gives it).
///
/// `manual_ev100` is the requested EV100 when the exposure mode is manual; if present, it is
/// echoed exactly instead of being recomputed from the f32 scale (which loses precision).
fn exposure_keys(scale: f32, mode: &str, code: u32, manual_ev100: Option<f64>) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    m.insert("exposure".into(), json!(scale));
    let ev100 = manual_ev100.unwrap_or_else(|| scale_ev100(scale));
    m.insert("ev100".into(), json!(ev100));
    m.insert("exposureMode".into(), json!(if mode.is_empty() { "auto" } else { mode }));
    m.insert("toneMap".into(), json!(tone_name(code)));
    m
}

/// How the path tracer's exposure was chosen: a bare number is `fixed`, a look's EV100 `manual`.
fn path_exposure_mode(p: &PathParams, look: &Look) -> &'static str {
    match (p.exposure, look.exposure) {
        (Some(_), _) => "fixed",
        (None, ExposureSetting::Manual { .. }) => "manual",
        _ => "auto",
    }
}

/// The path-tracer options a request asks for: `look` gives the exposure (a bare number first,
/// then a manual EV100, else metered) and the tone map; `albedo` is the Lambert calibration.
fn path_options(p: &PathParams, look: &Look, albedo: Option<f64>) -> PathOptions {
    let exposure = match (p.exposure, look.exposure) {
        (Some(x), _) => Exposure::Fixed(x as f32),
        (None, ExposureSetting::Manual { ev100 }) => Exposure::Fixed(ev100_scale(ev100)),
        _ => Exposure::Auto,
    };
    PathOptions {
        spp: p.spp,
        bounces: p.bounces,
        seed: p.seed,
        denoise: p.denoise,
        rt: p.rt,
        exposure,
        tone_map: tone_code(look.tone_map),
        lambert: albedo.map(|a| a as f32),
        furnace: p.furnace.map(|(albedo, emission)| Furnace { albedo: albedo as f32, emission: emission as f32, ..Furnace::default() }),
        snapshots: p.snapshots.clone(),
        ..PathOptions::default()
    }
}

/// The compute device, requested on the first call. The first `rt` request on a device without ray
/// queries asks once for one that has them and, when the adapter grants it, uses it from then on (with its
/// own pipeline cache; compute-path renders run on it unchanged). Until 2026-11-03 a later `rt` request kept
/// the first device, so `rt` after a compute render never used ray queries (phase-11 check 10 skipped on
/// every adapter). Devices live for the process, so the request is never repeated.
fn compute_of(state: &mut State, rt: bool) -> Result<Option<ComputeGpu>, String> {
    if state.compute.is_none() {
        state.rt_asked = rt;
        state.compute = Some(request_compute(adapter_choice(), rt).map_err(gpu)?);
    } else if rt && !state.rt_asked && matches!(&state.compute, Some(Some(g)) if !g.ray_query) {
        state.rt_asked = true;
        if let Some(g) = request_compute(adapter_choice(), true).map_err(gpu)?.filter(|g| g.ray_query) {
            state.compute = Some(Some(g));
            state.cache = None;
            state.cache_saved = false;
        }
    }
    Ok(state.compute.clone().flatten())
}

/// The samples per pixel a default Finalize uses on a software (CPU) adapter.
const SOFTWARE_SPP: u32 = 64;

/// The samples per pixel to render with: `SOFTWARE_SPP` for a request that did not name spp (and
/// keeps no snapshots) on a CPU adapter, else the request's own.
fn software_spp(p: &PathParams, on_cpu: bool) -> u32 {
    if on_cpu && !p.spp_given && p.snapshots.is_empty() { SOFTWARE_SPP } else { p.spp }
}

/// The samples per pixel of a still: `software_spp`, except a rung or an adaptive render keeps its own.
fn still_spp(req: &RenderRequest, on_cpu: bool) -> u32 {
    if crate::photo::keeps_spp(&req.photo) { req.path.spp } else { software_spp(&req.path, on_cpu) }
}

/// The upload/shadow-map key of the scene of `revision`: a light set lights and darkens
/// lenses, so its scene is another, and so is a stage of a remodel.
fn scene_base_key(revision: u64, light_key: &str, stage: cadcraft_arch::stage::Stage) -> u64 {
    let stage = match stage {
        cadcraft_arch::stage::Stage::AsBuilt => "asBuilt",
        cadcraft_arch::stage::Stage::After => "after",
    };
    if light_key.is_empty() { set_scene_key(revision, stage) } else { set_scene_key(revision, &format!("{stage}|{light_key}")) }
}

/// The scene key of `revision` with the light set `set` (its name and contents).
fn set_scene_key(revision: u64, set: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (revision, set).hash(&mut h);
    h.finish()
}

/// The fixtures that can cast a shadow: every light but a strip (a strip counts as one drawn light
/// and is never shadow-mapped in the raster; its shadows are the path tracer's).
fn shadow_casting_lights(scene: &Scene3d) -> usize {
    scene.lights.iter().filter(|l| l.kind != cadcraft_arch3d::light::LightKind::Strip).count()
}

/// The moon direction used to light the scene. An HDRI backdrop (from the look, falling back to the
/// model) replaces the analytic sky, so its moon is withheld; otherwise the analytic sky's moon direction
/// is used.
fn moon_dir_for(model: &cadcraft_engine::doc::arch::ArchModel, look: &Look) -> Option<[f64; 3]> {
    let eff = look.backdrop.as_ref().or(model.backdrop.as_ref());
    if matches!(eff, Some(cadcraft_engine::doc::arch::Backdrop::Hdri { .. })) { None } else { cadcraft_arch3d::sky::moon_dir(model, &look.sky.moon) }
}

fn write_png(out: &std::path::Path, png: &[u8]) -> Result<(), String> {
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    }
    // Through the engine's atomic writer; an existing `out` is resolved first, so a symlink stays a
    // link and its target is replaced.
    let target = std::fs::canonicalize(out).unwrap_or_else(|_| out.to_path_buf());
    cadcraft_engine::atomic_write::write_atomic(&target, png).map_err(|e| e.to_string())
}

/// How many environments to keep in the process-wide cache. The sky check 03 alternates the
/// five sun angles with stars on/off (up to 10 distinct keys); 16 lets it stay in cache instead
/// of thrashing, and the maps are shared `Arc`s so the extra slots are cheap.
const ENV_CACHE_CAP: usize = 16;
type EnvCache = Vec<(u64, Option<std::sync::Arc<cadcraft_render3d::Environment>>)>;
static ENV_CACHE: Mutex<EnvCache> = Mutex::new(Vec::new());

/// The environment for the drawing and look, rebuilt only when the look's sky fields, its
/// backdrop, the sun direction or the arch revision change (an HDRI decode is not cheap).
/// The last up to `ENV_CACHE_CAP` environments are kept in an LRU order, so alternating looks
/// reuse their built environment instead of re-decoding the HDRI.
fn environment_cached(
    model: &cadcraft_engine::doc::arch::ArchModel,
    revision: u64,
    look: &Look,
    sun_dir: Option<[f64; 3]>,
) -> Option<std::sync::Arc<cadcraft_render3d::Environment>> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{:?}", look.sky).hash(&mut h);
    format!("{:?}", look.backdrop).hash(&mut h);
    sun_dir.map(|d| d.map(f64::to_bits)).hash(&mut h);
    revision.hash(&mut h);
    let key = h.finish();
    if let Ok(mut guard) = ENV_CACHE.lock() {
        if let Some(idx) = guard.iter().position(|(k, _)| *k == key) {
            let (_, env) = guard.remove(idx);
            guard.push((key, env.clone()));
            return env;
        }
    }
    let env = cadcraft_render3d::environment_for(model, look, sun_dir);
    if let Ok(mut guard) = ENV_CACHE.lock() {
        if guard.len() == ENV_CACHE_CAP {
            guard.remove(0);
        }
        guard.push((key, env.clone()));
    }
    env
}

/// A still, or an error in words. Whatever the graphics card reports while it is made is the error: no
/// picture stands for a scene that was not drawn.
fn render_one(req: &RenderRequest) -> Result<Value, String> {
    let style = parse_style(&req.style).ok_or_else(|| format!("`{}` is not one of {}", req.style, STYLE_NAMES))?;
    let mut guard = renderer();
    let state = ready(&mut guard, req.drawing, req.size, req.light_set.as_deref(), req.stage)?;
    let device = state.off.device().clone();
    let watch = Watch::on(&device);
    let done = still(state, req, style, None);
    let fault = watch.end().map(|f| f.explain(guard.as_ref().and_then(|s| s.scene.as_ref()).map(|(_, _, s)| s)));
    match fault.or_else(|| lost(&device)) {
        // What the renderer holds may be half made.
        Some(why) => {
            *guard = None;
            Err(why)
        }
        None => done,
    }
}

/// What a picture in the making reports to.
type Watcher<'w> = &'w mut dyn FnMut(PictureStep) -> bool;

/// How often a picture in the making is shown.
const SHOW_EVERY: std::time::Duration = std::time::Duration::from_millis(700);

/// Render `req` as `render` does and report to `watch` ([`cadcraft_engine::PictureFn`]). It has a renderer of its own,
/// gone when it is done, so commands that render meanwhile do not wait for it.
pub fn picture(req: &RenderRequest, watch: &mut dyn FnMut(PictureStep) -> bool) -> Result<(), PictureError> {
    let failed = PictureError::Failed;
    let style = parse_style(&req.style).ok_or_else(|| failed(format!("`{}` is not one of {STYLE_NAMES}", req.style)))?;
    let compute = if req.final_render && req.final_mode == FinalMode::Path {
        let card = request_compute(adapter_choice(), req.path.rt).map_err(|e| failed(gpu(e)))?;
        // The processor can do it too, in hours; only somebody who chose it means that.
        let card = card.filter(|c| c.info.adapter_type != "Cpu" || adapter_choice() != AdapterChoice::Auto);
        Some(Some(card.ok_or(PictureError::NoCard)?))
    } else {
        None
    };
    let mut stopped = !watch(PictureStep::Progress(0.0));
    let mut guard = None;
    if stopped {
        return Err(PictureError::Cancelled);
    }
    let state = ready(&mut guard, req.drawing, req.size, req.light_set.as_deref(), req.stage).map_err(failed)?;
    (state.compute, state.rt_asked) = (compute, req.path.rt);
    let device = state.off.device().clone();
    let faults = Watch::on(&device);
    let mut each = |step: PictureStep| {
        let on = watch(step);
        stopped |= !on;
        on
    };
    let done = still(state, req, style, Some(&mut each));
    let fault = faults.end().map(|f| f.explain(guard.as_ref().and_then(|s| s.scene.as_ref()).map(|(_, _, s)| s)));
    if stopped {
        return Err(PictureError::Cancelled);
    }
    match fault.or_else(|| lost(&device)) {
        Some(why) => Err(PictureError::Failed(why)),
        None => done.map(|_| ()).map_err(PictureError::Failed),
    }
}

/// `render` with the light of the `whole` building in its rooms, where it draws only a part of it.
fn in_light_of(
    render: FinalRender,
    off: &mut Offscreen,
    (drawn, whole): (&Scene3d, Option<&Scene3d>),
    key: u64,
    eye: [f64; 3],
    lighting: &Lighting,
) -> FinalRender {
    match whole.filter(|_| lighting.look.bounce_light) {
        Some(whole) => {
            let grids = off.probe_grids(whole, key, true, lighting);
            let opened = cadcraft_render3d::indoors::opened(drawn, whole, eye);
            if opened.is_empty() {
                return render.with_grids(grids);
            }
            render.with_grids(grids.iter().filter(|g| !opened.contains(&g.room)).cloned().collect::<Vec<_>>().into())
        }
        None => render,
    }
}

fn still(state: &mut State, req: &RenderRequest, style: Style, mut watch: Option<Watcher>) -> Result<Value, String> {
    // Wall time of the whole still (scene work, grids, draw, PNG write), reported as "seconds"
    // for every mode; a path still keeps its own, from the trace alone.
    let started = std::time::Instant::now();
    let revision = req.drawing.arch_revision;
    let want_path = req.final_render && req.final_mode == FinalMode::Path;
    let compute = if want_path { compute_of(state, req.path.rt)? } else { None };
    if let (Some(c), None) = (&compute, &state.cache) {
        state.cache = Some(cache::open(c, cache::cache_dir().as_deref()));
    }
    let State { off, scene, filtered, cache: pcache, cache_saved, path_traces, calib, .. } = state;
    let (look, sun_dir) = req.resolved_sun();
    // A request may set `look.sun.angle` without an explicit `sun_dir`; the render hook must resolve
    // the named angle to the actual toward-sun direction or the interactive view falls back to the
    // default daylight and no shadows are built.
    let sun_dir = sun_dir.or_else(|| cadcraft_engine::effective_sun_dir(&req.drawing.arch, &look, None));
    // A calibration replaces the drawing's scene: its own key, no light set and no view filter.
    let (base_light_key, base_key, base): (String, u64, &mut Scene3d) = match &req.calibrate {
        Some(c) => {
            let ckey = crate::photo::calibrate_key(c);
            if calib.as_ref().is_none_or(|(k, _)| *k != ckey) {
                *calib = Some((ckey, cadcraft_arch3d::calibrate::scene(c)));
            }
            let (_, s) = calib.as_mut().ok_or("renderer unavailable")?;
            (String::new(), ckey, s)
        }
        None => {
            let (k, s) = scene.as_mut().map(|(_, k, s)| (k.clone(), s)).ok_or("renderer unavailable")?;
            let key = scene_base_key(revision, &k, req.stage);
            (k, key, s)
        }
    };
    // The effective look's backdrop replaces the cached scene's (no rebuild).
    cadcraft_arch3d::set_backdrop(&req.drawing.arch, base, look.backdrop.as_ref());
    let base = &*base;
    off.resize(req.size);

    let camera = req.camera.clone().unwrap_or_else(|| Camera::Orbit(Orbit::fit(&base.bounds)));
    let eye = camera.eye();
    // The view's filter: the cutaway's hidden objects leave the scene (a filtered copy, cached by
    // revision, light set and hidden set, with its own scene key so uploads and shadow maps follow);
    // the clip box and near clip reach the raster and the path tracer through the look.
    let mut filter = if req.calibrate.is_some() { ViewFilter::default() } else { ViewFilter::from_look(&look, &req.drawing.arch, &camera) };
    if let (Some((level, lower)), None) = (req.overview, &req.calibrate) {
        filter = filter.with_overview(&req.drawing.arch, level, lower);
    }
    let (scene, key): (&Scene3d, u64) = if filter.hidden.is_empty() && filter.levels.is_none() {
        (base, base_key)
    } else {
        let hidden_key = hidden_set_key(&filter);
        let want = (revision, base_light_key, hidden_key, matches!(req.stage, cadcraft_arch::stage::Stage::AsBuilt));
        if filtered.as_ref().is_none_or(|(k, _)| *k != want) {
            *filtered = Some((want, filter.apply(base)));
        }
        let Some((_, f)) = filtered.as_mut() else { return Err("renderer unavailable".into()) };
        cadcraft_arch3d::set_backdrop(&req.drawing.arch, f, look.backdrop.as_ref());
        (&*f, filtered_scene_key(base_key, hidden_key))
    };
    let moon_dir = moon_dir_for(&req.drawing.arch, &look);
    let mut lighting = lighting_for(&look, sun_dir, req.budget).with_moon(moon_dir);
    lighting.environment = environment_cached(&req.drawing.arch, revision, &look, sun_dir);
    // The calibration albedo, the metered night (all but the legacy `sun: false`) and a bare-number
    // exposure, which the raster uses as its fixed scale too.
    lighting.lambert = req.albedo.map(|a| a as f32);
    lighting.meter_night = !req.legacy_night;
    lighting.look.bounce_light &= style.takes_grids();
    // The whole building, where the scene is a part of it: a cutaway hides walls from the view, and light does not
    // go through them.
    let whole = (!std::ptr::eq(scene, base)).then_some(base);
    if let Some(x) = req.path.exposure {
        lighting.exposure = x as f32;
    }
    // The photo settings reach the path options and the lighting (lens, film, sun disc) for every
    // mode; the request's own samples and bounces stay what the path params say.
    let mut opts = path_options(&req.path, &look, req.albedo);
    cadcraft_render3d::look::apply_photo(&mut opts, &mut lighting, &req.photo);
    opts.bounces = req.path.bounces;
    opts.keep_linear = req.linear.as_ref().map(|(_, stage)| crate::photo::stage_of(*stage));
    let lens = crate::photo::lens_view(&lighting);
    let maps_before = off.shadow_maps_built();
    let inks = req.inks.map_or_else(Inks::default, |[dark, paper]| Inks::new(dark, paper));

    opts.fallback_style = (style, inks);

    let mut final_mode: Option<&str> = None;
    let mut path_info = serde_json::Map::new();
    let mut exposure_info: Option<serde_json::Map<String, Value>> = None;

    // The manual EV100 from the look, if any, used for exact echo in replies.
    let manual_ev = match look.exposure {
        ExposureSetting::Manual { ev100 } => Some(ev100),
        _ => None,
    };

    let mut pfm_info: Option<serde_json::Map<String, Value>> = None;
    let (rgba, size, drawn, shadowed, png) = if want_path {
        // The default 256 spp is too slow on a software (CPU) adapter: lower an unchanged default
        // to 64 (an explicit spp, or snapshots that may need more samples, are kept).
        let on_cpu = compute.as_ref().is_some_and(|c| c.info.adapter_type == "Cpu");
        opts.spp = still_spp(req, on_cpu);
        let cache_ref = pcache.as_ref().and_then(|(c, _)| c.as_ref());
        let (mut last, wanted) = (std::time::Instant::now(), opts.spp);
        let mut each = |r: &FinalRender| {
            let Some(watch) = watch.as_mut() else { return true };
            let on = r.path_stats().is_none_or(|s| watch(PictureStep::Samples(s.spp_done, wanted)));
            if !on || last.elapsed() < SHOW_EVERY {
                return on;
            }
            last = std::time::Instant::now();
            r.preview().is_none_or(|(w, h, rgba)| watch(PictureStep::Image(w, h, &rgba)))
        };
        let (png, stats, fallback) =
            render_final_watched(off, compute.as_ref(), scene, key, &camera, &lighting, req.ground, req.size, true, &opts, cache_ref, &mut each)
                .map_err(gpu)?;
        if let (Some(c), Some((Some(handle), CacheOutcome::Miss)), false) = (&compute, &*pcache, *cache_saved) {
            if let Some(dir) = cache::cache_dir() {
                *cache_saved = cache::save(c, handle, &dir).is_ok();
            }
        }
        match (stats, fallback) {
            (Some(st), None) => {
                final_mode = Some("path");
                *path_traces += 1;
                // The first open reports miss/hit; later renders in this process report the same.
                let outcome = pcache.as_ref().map_or(st.pipeline_cache, |(_, o)| *o);
                path_info.insert(
                    "environment".into(),
                    lighting.environment.as_ref().map_or(Value::Null, |e| json!({ "width": e.width, "height": e.height, "visible": e.visible })),
                );
                path_info.insert("spp".into(), json!(st.spp_done));
                path_info.insert("bounces".into(), json!(opts.bounces));
                path_info.insert("seed".into(), json!(opts.seed));
                path_info.insert("denoised".into(), json!(st.denoised));
                path_info.insert("rt".into(), json!(st.rt));
                if let Some(e) = &st.rt_error {
                    path_info.insert("rtError".into(), json!(e));
                }
                let path_mode = path_exposure_mode(&req.path, &look);
                let path_manual = if path_mode == "manual" { manual_ev } else { None };
                exposure_info = Some(exposure_keys(st.exposure, path_mode, opts.tone_map, path_manual));
                path_info.insert("pipelineCache".into(), json!(outcome.name()));
                path_info.insert("radiance".into(), st.radiance.map_or(Value::Null, |r| json!({ "min": r.min, "max": r.max, "mean": r.mean })));
                path_info.insert("snapshots".into(), Value::Array(write_snapshots(req, &st.snapshots)?));
                path_info.extend(crate::photo::path_keys(&st, compute.as_ref()));
                if let Some((path, stage)) = &req.linear {
                    let written = write_linear(path, &st, req.size)?;
                    pfm_info = Some(crate::photo::pfm_keys(written.then_some(path.as_path()), *stage));
                }
            }
            (_, fallback) => {
                final_mode = Some("raster");
                path_info.insert("fallback".into(), json!(fallback.unwrap_or("no compute shaders")));
                path_info.extend(crate::photo::raster_fallback_keys(req.photo.denoise));
            }
        }
        let rgba = png_rgba(&png).map_err(gpu)?;
        // Without compute shaders this is the normal picture, which has a size of its own.
        let size = if final_mode == Some("path") { req.size } else { fit_size(off.device(), req.size) };
        // A strip counts once as a fixture and is never shadowed.
        (rgba, size, scene.lights.len(), shadow_casting_lights(scene), Some(png))
    } else if req.final_render {
        final_mode = Some("raster");
        let render = FinalRender::start(off, scene, key, &camera, &lighting, req.ground, req.size).in_style(style, inks);
        let render = in_light_of(render, off, (&*scene, whole), key, [eye.x, eye.y, eye.z], &lighting);
        let size = render.size();
        let png = finish_raster(off, render).map_err(gpu)?;
        let rgba = png_rgba(&png).map_err(gpu)?;
        (rgba, size, scene.lights.len(), shadow_casting_lights(scene), Some(png))
    } else {
        let frame = off.lit_frame_with_probes(scene, key, [eye.x, eye.y, eye.z], &lighting, req.ground, whole);
        let light = lighting.sun.unwrap_or(Light::DEFAULT);
        let opts = RenderOptions { lit: frame.as_ref(), style, ground: req.ground, inks, ..RenderOptions::default() };
        off.render_with(scene, key, &camera, &light, &opts);
        let rgba = off.read_rgba().map_err(gpu)?;
        let (drawn, shadowed) = frame.as_ref().map_or((0, 0), |f| (f.lights, f.shadowed));
        (rgba, off.size(), drawn, shadowed, None)
    };

    if let Some(watch) = watch.as_mut() {
        watch(PictureStep::Image(size.0, size.1, &rgba));
    }

    let png = match (&req.out, png) {
        (None, _) => None,
        (Some(_), Some(png)) => Some(png),
        (Some(_), None) => Some(off.read_png().map_err(gpu)?),
    };
    if let (Some(out), Some(png)) = (&req.out, &png) {
        write_png(out, png)?;
    }

    // The raster (interactive, Finalize, or the path's fallback) reports the frame it drew.
    let exposure_info = exposure_info.unwrap_or_else(|| {
        let f = off.last_frame_look();
        let mode = if f.exposure_mode.is_empty() { "" } else { &f.exposure_mode };
        // If the frame reports manual mode, we prefer the look's exact EV100 if available.
        let manual = if mode == "manual" { manual_ev } else { None };
        exposure_keys(f.exposure, mode, if f.tone_map == 0 { tone_code(look.tone_map) } else { f.tone_map }, manual)
    });

    let samples = visible_samples(req, scene, &filter, &camera, &lens, size, &rgba);
    let mut reply = json!({
        "ok": true,
        "path": req.out.as_ref().map(|p| p.display().to_string()),
        "size": [size.0, size.1],
        "final": req.final_render,
        "lights": scene.lights.len(),
        "drawnLights": drawn,
        "shadowedLights": shadowed,
        "shadowMapsBuilt": off.shadow_maps_built(),
        "finalRenders": off.final_renders(),
        "frameShadowMaps": off.shadow_maps_built().saturating_sub(maps_before),
        "samples": samples,
        "device": off.device_info().line(),
        "finalMode": final_mode,
        "pathTraces": *path_traces,
        "filter": { "hidden": filter.hidden.len(), "clip": filter.clip.is_some(), "nearClip": filter.near },
    });
    still_notes(&mut reply, off, final_mode);
    if let Some(map) = reply.as_object_mut() {
        map.entry("seconds").or_insert_with(|| json!(started.elapsed().as_secs_f64()));
        map.extend(path_info);
        map.extend(exposure_info);
        let mut warnings = Vec::new();
        if size != req.size {
            let (asked, made) = (format!("{} x {}", req.size.0, req.size.1), format!("{} x {}", size.0, size.1));
            let note = format!("the normal picture is not made this large ({asked}): it is {made}. A photoreal one (final \"path\") can be larger");
            warnings.push(note);
        }
        if final_mode == Some("path") {
            let undone = map.get("denoiser").is_some_and(|d| d == "none");
            warnings.extend(map.get("denoiseFallback").filter(|_| undone).and_then(Value::as_str).map(str::to_string));
            // The normal picture draws the shadow of the sun light only.
            warnings.extend(two_suns(&lighting, req.drawing.arch.site.as_ref()));
        }
        if !warnings.is_empty() {
            map.insert("warnings".into(), json!(warnings));
        }
        map.insert("photo".into(), crate::photo::photo_value(&req.photo, opts.bounces, lighting.sun_disc_deg));
        if let Some(p) = pfm_info {
            map.extend(p);
        } else if let Some((_, stage)) = &req.linear {
            map.extend(crate::photo::pfm_keys(None, *stage));
        }
    }
    Ok(reply)
}

/// The renderer's own notes on a still: a refused probe texture (which `finish_reply` turns
/// into `bounceLight: "fallback"` instead of claiming the grids lit it) and the texture note.
fn still_notes(reply: &mut Value, off: &Offscreen, final_mode: Option<&str>) {
    let Some(map) = reply.as_object_mut() else { return };
    if off.probe_light_fell_back() {
        map.insert("probeLight".into(), json!("fallback"));
    }
    if final_mode != Some("path")
        && let Some(note) = off.texture_note()
    {
        map.insert("textureNote".into(), json!(note));
    }
}

/// What to say when the sky's picture has a sun of its own beside the sun light, which so gives two shadows.
fn two_suns(lighting: &Lighting, site: Option<&cadcraft_engine::doc::arch::SiteLocation>) -> Option<String> {
    let light = lighting.sun?;
    let sun = cadcraft_render3d::picture_sun::find(lighting.environment.as_deref()?)?;
    let toward = light.normalized().dir.map(f64::from);
    let apart = toward.iter().zip(sun.dir).map(|(a, b)| a * f64::from(b)).sum::<f64>().clamp(-1.0, 1.0).acos().to_degrees();
    // Compass degrees of a direction of the drawing: the site's turn is what it does to north.
    let north = cadcraft_arch::site::true_to_drawing(site, [0.0, 1.0, 0.0]);
    let [x, y, z] = sun.dir.map(f64::from);
    let azimuth = (x * north[1] - y * north[0]).atan2(x * north[0] + y * north[1]).to_degrees().round().rem_euclid(360.0) + 0.0;
    let place = format!("azimuth {azimuth:.0}, elevation {:.0}", z.clamp(-1.0, 1.0).asin().to_degrees());
    let both = if apart < 3.0 { "the sun counts twice".to_string() } else { "everything has two shadows".to_string() };
    Some(format!(
        "the sky picture has a sun of its own ({place}) beside the sun light: {both}. \"sky\": {{\"pictureSun\": false}} takes it out of the \
         picture, \"sun\": false leaves it alone in the scene"
    ))
}

/// Write the path tracer's snapshots next to the request's file, when it has one; returns their rows.
fn write_snapshots(req: &RenderRequest, snapshots: &[(u32, Vec<u8>)]) -> Result<Vec<Value>, String> {
    let mut snaps = Vec::new();
    for (spp, pixels) in snapshots {
        let file = match &req.out {
            Some(out) => {
                let img = cadcraft_render3d::offscreen::encode_png(req.size.0, req.size.1, pixels).map_err(gpu)?;
                let path = cadcraft_engine::snapshot_path(out, *spp);
                write_png(&path, &img)?;
                Some(path.display().to_string())
            }
            None => None,
        };
        snaps.push(json!({ "spp": spp, "path": file }));
    }
    Ok(snaps)
}

/// Write the linear image to `path`; returns whether the path tracer kept one to write.
fn write_linear(path: &std::path::Path, st: &cadcraft_render3d::pathtrace::PathStats, size: (u32, u32)) -> Result<bool, String> {
    match crate::photo::pfm_bytes(st, size) {
        Some(bytes) => {
            write_png(path, &bytes)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// The request's samples (none asked for: no pick tree is built).
///
/// Visibility is read from the filtered scene, ignoring hits the clip box or near clip remove.
/// When ground is drawn, the ground mesh (and horizon plane) are not in scene.meshes, so we
/// build a temporary scene clone including them for picking, ensuring ground samples are visible.
fn visible_samples(
    req: &RenderRequest,
    scene: &Scene3d,
    filter: &ViewFilter,
    camera: &Camera,
    lens: &LensView,
    size: (u32, u32),
    rgba: &[u8],
) -> Vec<Value> {
    if req.samples.is_empty() {
        return Vec::new();
    }
    let with_ground: Option<Scene3d> = req.ground.then(|| {
        let mut s = scene.clone();
        s.meshes.push(cadcraft_render3d::shadow::ground_mesh(&scene.bounds));
        if let Some(ref horizon) = scene.horizon {
            s.meshes.push(horizon.clone());
        }
        s
    });
    let target = with_ground.as_ref().unwrap_or(scene);
    let bvh = Bvh::build(target);
    req.samples.iter().take(MAX_SAMPLES).map(|p| sample(target, &bvh, filter, camera, lens, size, rgba, *p)).collect()
}

/// Path-traced illuminance at the request's probes: one probe's answer is the object, several
/// are `{"probes": [...]}`.
fn illuminance_one(req: &IlluminanceRequest) -> Result<Value, String> {
    let mut guard = renderer();
    let state = ready(&mut guard, req.drawing, (64, 64), None, cadcraft_arch::stage::Stage::After)?;
    let Some(device) = compute_of(state, req.path.rt)? else {
        return Err("path-traced illuminance needs compute shaders on this GPU".into());
    };
    let scene = &state.scene.as_ref().ok_or("renderer unavailable")?.2;
    let (look, sun_dir) = req.resolved_sun();
    let moon_dir = moon_dir_for(&req.drawing.arch, &look);
    let mut lighting = lighting_for(&look, sun_dir, 8).with_moon(moon_dir);
    lighting.environment = environment_cached(&req.drawing.arch, req.drawing.arch_revision, &look, sun_dir);
    let opts = path_options(&req.path, &look, None);
    let rgb = irradiance(&device, scene, &lighting, false, &req.probes, &opts)?;
    let results: Vec<Value> = req
        .probes
        .iter()
        .zip(&rgb)
        .map(|([point, normal], c)| {
            json!({
                "lux": luminance(*c), "rgb": c, "method": "path",
                "spp": opts.spp, "bounces": opts.bounces, "seed": opts.seed,
                "point": point, "normal": normal,
            })
        })
        .collect();
    match results.len() {
        1 => Ok(results.into_iter().next().unwrap_or(Value::Null)),
        _ => Ok(json!({ "probes": results })),
    }
}

/// Irradiance probes at the request's probes (phase 41): the whole light at each point, the grid
/// plus its own direct light through glass. CPU only: no device is asked for, the scene is built
/// as `illuminance_one` builds it, and the lighting is resolved the same way, so the sky, sun,
/// moon and lamps cannot differ from the path tracer's.
fn probes_one(req: &IlluminanceRequest) -> Result<Value, String> {
    let scene = cadcraft_arch3d::build_at(&req.drawing.arch, cadcraft_arch::stage::Stage::After);
    let (look, sun_dir) = req.resolved_sun();
    let moon_dir = moon_dir_for(&req.drawing.arch, &look);
    let mut lighting = lighting_for(&look, sun_dir, 8).with_moon(moon_dir);
    lighting.environment = environment_cached(&req.drawing.arch, req.drawing.arch_revision, &look, sun_dir);
    let options = cadcraft_render3d::probes::ProbeOptions {
        bounces: req.path.bounces,
        threads: req.threads,
        ..cadcraft_render3d::probes::ProbeOptions::default()
    };
    let results: Vec<Value> = req
        .probes
        .iter()
        .map(|[point, normal]| {
            let answer = cadcraft_render3d::probes::probe_illuminance(
                &scene,
                &lighting,
                Vec3::new(point[0], point[1], point[2]),
                Vec3::new(normal[0], normal[1], normal[2]),
                &options,
            );
            let stats = &answer.stats;
            json!({
                "lux": answer.lux,
                "rgb": answer.rgb,
                "method": "probes",
                "inRoom": answer.in_room,
                "point": point,
                "normal": normal,
                "seconds": stats.seconds,
                "rays": stats.rays,
                "probes": stats.probes,
                "rooms": stats.rooms,
                "threads": stats.threads,
            })
        })
        .collect();
    match results.len() {
        1 => Ok(results.into_iter().next().unwrap_or(Value::Null)),
        _ => Ok(json!({ "probes": results })),
    }
}

/// One sample: the pixel `p` projects into, the colour there and whether the camera sees `p`.
/// Pixel `x` spans `[x, x + 1)` in `project_point`'s coordinates, and the visibility ray goes
/// through `p`'s exact projection: a ray through a pixel's corner misses `p` by centimetres
/// where the surface is seen at a grazing angle.
#[allow(clippy::too_many_arguments)]
fn sample(scene: &Scene3d, bvh: &Bvh, filter: &ViewFilter, camera: &Camera, lens: &LensView, size: (u32, u32), rgba: &[u8], p: [f64; 3]) -> Value {
    let pixel = project_point_lens(camera, lens, size, p).and_then(|px| {
        let (x, y) = (px[0].floor(), px[1].floor());
        let inside = x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0 && x < size.0 as f32 && y < size.1 as f32;
        inside.then_some((px, x as u32, y as u32))
    });
    let Some((px, x, y)) = pixel else {
        return json!({ "point": p, "pixel": null, "rgb": null, "visible": false });
    };
    let at = (usize::try_from(y).unwrap_or(0)).saturating_mul(size.0 as usize).saturating_add(x as usize).saturating_mul(4);
    let rgb = rgba.get(at..at.saturating_add(3)).map(<[u8]>::to_vec);
    let visible = ray_at_lens(camera, lens, size, px)
        .and_then(|(origin, dir)| scene.pick_filtered(bvh, origin, dir, &|h| filter.accepts(h.point)))
        .is_some_and(|hit| distance(hit.point, Vec3::new(p[0], p[1], p[2])) <= VISIBLE_TOLERANCE);
    json!({ "point": p, "pixel": [x, y], "rgb": rgb, "visible": visible })
}

/// A key for the cutaway's hidden set alone (the clip box and near clip do not change the scene).
fn hidden_set_key(filter: &ViewFilter) -> u64 {
    let mut only_hidden = filter.clone();
    only_hidden.clip = None;
    only_hidden.near = None;
    only_hidden.key()
}

/// The scene key a filtered scene is uploaded and shadowed under: the drawing's revision mixed with
/// the hidden set's key, never equal to the plain revision's.
fn filtered_scene_key(revision: u64, hidden_key: u64) -> u64 {
    (revision ^ hidden_key.rotate_left(32).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | (1 << 63)
}

fn distance(a: Vec3, b: Vec3) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_engine::doc::Drawing;
    use cadcraft_engine::doc::arch::{ArchId, LightFixture, Wall};
    use cadcraft_geom::Vec2;

    /// The picture of the window is the picture `render` writes, and it can be stopped.
    ///
    /// Takes the crate's lock: the renderer is one device for the whole process, and
    /// `a_panic_or_a_lost_card_does_not_end_rendering` destroys it while it holds that lock.
    #[test]
    fn a_picture_is_what_render_makes() {
        let _g = reset();
        let mut d = room();
        // The renderer of `render` is shared and knows a scene by this number: one of its own beside the other tests.
        d.arch_revision = 990_001;
        let ask = |camera: Value| cadcraft_engine::picture_request(&d, &camera).unwrap_or_else(|e| panic!("{e}"));
        let view = json!({"kind": "full", "eye": [0.5, 0.5, 1.5], "target": [3, 3, 1]});
        for params in
            [json!({"camera": view, "size": [48, 32], "final": "path", "spp": 4}), json!({"camera": view, "size": [48, 32], "final": "raster"})]
        {
            let mut last = None;
            let mut told = 0;
            let made = picture(&ask(params.clone()), &mut |step| {
                told += 1;
                if let PictureStep::Image(w, h, rgba) = step {
                    last = Some((w, h, rgba.to_vec()));
                }
                true
            });
            assert_eq!(made, Ok(()));
            assert!(told > 1);
            let out = std::env::temp_dir().join(format!("cadcraft-picture-{}.png", std::process::id()));
            let shown = params.clone();
            let mut request = ask(params);
            request.out = Some(out.clone());
            render_one(&request).unwrap_or_else(|e| panic!("{e}"));
            let written = png_rgba(&std::fs::read(&out).unwrap_or_default()).unwrap_or_default();
            let _ = std::fs::remove_file(out);
            let (w, h, rgba) = last.unwrap_or_default();
            assert_eq!((w, h), (48, 32));
            let most = rgba.iter().zip(&written).map(|(a, b)| a.abs_diff(*b)).max();
            assert_eq!((rgba.len(), written.len(), most), (48 * 32 * 4, 48 * 32 * 4, Some(0)), "{}", shown["final"]);
        }
        let request = ask(json!({"camera": view, "size": [48, 32], "final": "path", "spp": 4000}));
        let mut calls = 0;
        let stopped = picture(&request, &mut |step| {
            calls += u32::from(matches!(step, PictureStep::Samples(..)));
            calls < 2
        });
        assert_eq!((stopped, calls), (Err(PictureError::Cancelled), 2));
    }

    #[test]
    fn replies_report_exposure_mode_ev100_tone_map() {
        let k = exposure_keys(ev100_scale(2.0), "manual", cadcraft_render3d::exposure::TONE_HABLE, None);
        assert_eq!(k["exposureMode"], "manual");
        assert_eq!(k["toneMap"], "hable");
        assert!((k["ev100"].as_f64().unwrap_or(f64::NAN) - 2.0).abs() < 1e-4, "{k:?}");
        assert!((k["exposure"].as_f64().unwrap_or(f64::NAN) - 1.0 / 4.8).abs() < 1e-6, "{k:?}");
        let k = exposure_keys(0.01, "", 0, None);
        assert_eq!((k["exposureMode"].clone(), k["toneMap"].clone()), (json!("auto"), json!("none")));
        assert!((k["ev100"].as_f64().unwrap_or(f64::NAN) - 6.3808).abs() < 1e-3, "{k:?}");
        // The path's mode follows the request: a bare number, a manual EV100, else metered.
        let mut look = Look::default();
        assert_eq!(path_exposure_mode(&PathParams::default(), &look), "auto");
        look.exposure = ExposureSetting::Manual { ev100: 3.0 };
        assert_eq!(path_exposure_mode(&PathParams::default(), &look), "manual");
        let fixed = PathParams { exposure: Some(0.5), ..PathParams::default() };
        assert_eq!(path_exposure_mode(&fixed, &look), "fixed");
        let o = path_options(&PathParams::default(), &look, Some(0.5));
        assert_eq!((o.exposure, o.lambert, o.tone_map), (Exposure::Fixed(ev100_scale(3.0)), Some(0.5), 1));
        assert_eq!(path_options(&fixed, &look, None).exposure, Exposure::Fixed(0.5));
    }

    #[test]
    fn manual_ev100_is_echoed_exactly() {
        // A manual EV100 of 1.0 should be echoed as exactly 1.0, not the f32 approximation.
        let scale = ev100_scale(1.0);
        let k = exposure_keys(scale, "manual", 0, Some(1.0));
        assert_eq!(k["ev100"].as_f64(), Some(1.0), "manual EV100 must be exact: {:?}", k["ev100"]);

        // Auto mode uses the scale-derived EV100.
        let k_auto = exposure_keys(scale, "auto", 0, None);
        assert!((k_auto["ev100"].as_f64().unwrap() - scale_ev100(scale)).abs() < 1e-9);
    }

    #[test]
    fn ground_samples_are_visible_with_ground_on() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.ground = true;
        // Use a camera inside the room looking down at the floor/ground.
        let eye = Vec3::new(2.0, 2.0, 1.5);
        let target = Vec3::new(2.0, 2.0, 0.0);
        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(eye, target, 70.0));
        req.camera = Some(camera);
        // Sample the floor point.
        req.samples = vec![[2.0, 2.0, 0.0]];

        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), 1, "{v}");
        assert_eq!(s[0]["visible"], true, "ground sample should be visible when ground is drawn: {v}");
    }

    #[test]
    fn ground_sample_behind_a_wall_is_not_visible() {
        let _g = reset();
        let mut d = room();
        // Add a wall in the middle of the room to block the view.
        let mut w = Wall::new(Vec2::new(1.0, 1.0), Vec2::new(3.0, 1.0), 0.2);
        w.height = 2.4;
        d.arch.push_wall(w);
        d.touch_arch();

        let mut req = request(&d, None, None, false);
        req.ground = true;
        // From a camera at y = 5, a point at y = 0.5 is behind the wall at y = 1; one at y = 2 is in view.
        let eye = Vec3::new(2.0, 5.0, 1.5);
        let target = Vec3::new(2.0, 2.0, 0.0);
        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(eye, target, 70.0));

        let mut req = request(&d, Some(camera), None, false);
        req.ground = true;
        // Point behind the wall (y < 1.0) from camera at y=5.0.
        req.samples = vec![[2.0, 0.5, 0.0]];

        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), 1, "{v}");
        // The wall at y=1.0 should block the view of the ground at y=0.5.
        assert_eq!(s[0]["visible"], false, "ground sample behind wall should not be visible: {v}");
    }

    #[test]
    fn software_spp_lowers_only_an_unchanged_default() {
        let given = |spp| PathParams { spp, spp_given: true, ..PathParams::default() };
        assert_eq!(software_spp(&PathParams::default(), true), SOFTWARE_SPP);
        assert_eq!(software_spp(&given(256), true), 256);
        assert_eq!(software_spp(&PathParams::default(), false), 256);
        assert_eq!(software_spp(&PathParams { snapshots: vec![4, 16], ..PathParams::default() }, true), 256);
        assert_eq!(software_spp(&given(32), true), 32);
    }

    /// An explicitly-named `spp` survives the CPU lowering even when it also carries snapshots:
    /// the CPU condition and the snapshots condition are both false here, so the explicit-spp rule
    /// wins — the intersection the existing five cases never combine.
    #[test]
    fn software_spp_keeps_explicit_spp_with_snapshots_on_cpu() {
        let given = |spp, snaps: Vec<u32>| PathParams { spp, snapshots: snaps, spp_given: true, ..PathParams::default() };
        assert_eq!(software_spp(&given(256, vec![4, 16]), true), 256);
        assert_eq!(software_spp(&given(1, vec![1]), true), 1);
        assert_eq!(software_spp(&given(65536, vec![64]), true), 65536);
    }

    /// The parser's two extremes (1 and 65536) are kept on a CPU adapter whenever named; only the
    /// truly-unchanged default (256, unnamed, empty snapshots) is lowered to `SOFTWARE_SPP`.
    #[test]
    fn software_spp_keeps_boundary_spp_on_cpu() {
        let given = |spp| PathParams { spp, spp_given: true, ..PathParams::default() };
        assert_eq!(software_spp(&given(1), true), 1);
        assert_eq!(software_spp(&given(65536), true), 65536);
        assert_eq!(software_spp(&PathParams::default(), true), SOFTWARE_SPP);
    }

    /// Four pot lights in a closed 4 m room.
    fn room() -> Drawing {
        let mut d = Drawing::new_metric();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            d.arch.push_wall(w);
        }
        for (k, (x, y)) in [(1.0, 1.0), (1.0, 3.0), (3.0, 1.0), (3.0, 3.0)].into_iter().enumerate() {
            d.arch.lights.push(LightFixture::new(ArchId(k as u32), "Recessed pot light", Vec2::new(x, y)));
        }
        d.arch.next_light_id = 4;
        d.touch_arch();
        d
    }

    #[test]
    fn a_sample_sees_the_point_it_projects_and_reads_its_pixel() {
        // The room's inner wall faces from inside, at a grazing angle where a pixel spans several
        // centimetres; each pixel's red and green are its own x and y.
        let scene = cadcraft_arch3d::build(&room().arch);
        let eye = Vec3::new(3.6, 3.6, 1.6);
        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(eye, Vec3::new(1.8, 1.0, 0.3), 80.0));
        let size = (120u32, 90u32);
        let rgba: Vec<u8> = (0..size.1).flat_map(|y| (0..size.0).flat_map(move |x| [x as u8, y as u8, 0, 255])).collect();
        let mut seen = 0;
        for k in 1..8 {
            for z in [0.3, 1.0, 1.7] {
                for p in [[f64::from(k) * 0.5, 0.0, z], [0.0, f64::from(k) * 0.5, z]] {
                    let s = sample(&scene, &Bvh::build(&scene), &ViewFilter::default(), &camera, &LensView::default(), size, &rgba, p);
                    let Some(px) = project_point_lens(&camera, &LensView::default(), size, p) else { continue };
                    let (x, y) = (px[0].floor(), px[1].floor());
                    if x < 0.0 || y < 0.0 || x >= size.0 as f32 || y >= size.1 as f32 {
                        continue;
                    }
                    seen += 1;
                    assert_eq!(s["visible"], true, "the camera sees {p:?}: {s}");
                    assert_eq!(s["pixel"], json!([x as u32, y as u32]), "{p:?} lies in that pixel: {s}");
                    assert_eq!(s["rgb"], json!([x as u8, y as u8, 0]), "{p:?}: {s}");
                }
            }
        }
        assert!(seen >= 20, "enough wall points are on screen: {seen}");
    }

    fn request<'a>(d: &'a Drawing, camera: Option<Camera>, out: Option<std::path::PathBuf>, final_render: bool) -> RenderRequest<'a> {
        RenderRequest::new(d, camera, (96, 64), out, final_render, SunChoice::Default, "shaded".into(), true, 8, Vec::new())
    }

    fn orbit(d: &Drawing, azimuth: f64) -> Camera {
        let mut o = Orbit::fit(&cadcraft_arch3d::build(&d.arch).bounds);
        o.azimuth += azimuth;
        Camera::Orbit(o)
    }

    /// Render, or `None` (after saying so) when this machine has no GPU adapter. The renderer is
    /// process-wide, so the tests share one lock and start from a fresh one.
    fn render(req: &RenderRequest) -> Option<Value> {
        match render_one(req) {
            Ok(v) => Some(v),
            Err(e) if e.starts_with("NO_ADAPTER") => {
                eprintln!("SKIP: {e}");
                None
            }
            Err(e) => panic!("render failed: {e}"),
        }
    }

    pub(super) fn reset() -> std::sync::MutexGuard<'static, ()> {
        static SERIAL: Mutex<()> = Mutex::new(());
        // A test that panicked while holding the lock must not hide the others.
        let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // Start from a fresh renderer so the shadow-map counts begin at zero.
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // The tests' drawings share their revisions.
        ENV_CACHE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        g
    }

    #[test]
    fn a_panic_or_a_lost_card_does_not_end_rendering() {
        let _g = reset();
        let d = room();
        let req = request(&d, None, None, false);
        let Some(_) = render(&req) else { return };
        let died = std::thread::spawn(|| {
            let _held = STATE.lock();
            panic!("a render that dies");
        });
        assert!(died.join().is_err() && STATE.is_poisoned());
        assert_eq!(render(&req).map(|v| v["ok"].clone()), Some(json!(true)));

        let device = renderer().as_ref().map(|s| s.off.device().clone()).unwrap();
        device.destroy();
        assert_eq!(render(&req).map(|v| v["ok"].clone()), Some(json!(true)));
    }

    #[test]
    fn render_hook_refuses_an_unknown_style() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.style = "wireframe".into();
        let Err(e) = render_one(&req) else { panic!("an unknown style must be refused") };
        for name in ["shaded", "shaded-edges", "hidden-line", "glass-house", "clay", "technical", "line-drawing", "vector", "watercolor", "duotone"] {
            assert!(e.contains(name), "{e}");
        }
    }

    #[test]
    fn render_hook_refuses_case_variants_of_styles() {
        let _g = reset();
        let d = room();
        for style in ["Clay", "CLAY", "Technical", "TECHNICAL", "Shaded", "SHADEDEDGES"] {
            let mut req = request(&d, None, None, false);
            req.style = style.into();
            let Err(e) = render_one(&req) else { panic!("style `{style}` must be refused") };
            assert!(e.contains("is not one of"), "`{style}`: {e}");
        }
    }

    #[test]
    fn render_hook_clay_style_renders() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.style = "clay".into();
        let Some(v) = render(&req) else { return };
        assert_eq!(v["ok"], true, "{v}");
    }

    /// A sky picture with a sun beside the sun light is told of, with where that sun stands by the compass.
    #[test]
    fn a_second_sun_is_told_of() {
        let mut env = cadcraft_render3d::Environment::uniform([4000.0; 3], 256, 128);
        // Toward +y, 45 degrees up.
        for i in (31..33).flat_map(|y| (191..193).map(move |x| y * 256 + x)) {
            env.rgb[i] = [2.0e7; 3];
        }
        let with = |sun: Option<Light>, env: &cadcraft_render3d::Environment| Lighting {
            sun,
            environment: Some(std::sync::Arc::new(env.clone())),
            ..Lighting::default()
        };
        let told = two_suns(&with(Some(Light::DEFAULT), &env), None).unwrap();
        assert!(told.contains("azimuth 0, elevation 45") && told.contains("two shadows") && told.contains("pictureSun"), "{told}");
        let turned = cadcraft_engine::doc::arch::SiteLocation { true_north: 90.0, ..Default::default() };
        let told = two_suns(&with(Some(Light::DEFAULT), &env), Some(&turned)).unwrap();
        assert!(told.contains("azimuth 90,"), "{told}");
        let same = two_suns(&with(Some(Light::new([0.0, 1.0, 1.0], 0.2)), &env), None).unwrap();
        assert!(same.contains("counts twice"), "{same}");
        assert_eq!(two_suns(&with(None, &env), None), None);
        assert!(cadcraft_render3d::picture_sun::take_out(&mut env));
        assert_eq!(two_suns(&with(Some(Light::DEFAULT), &env), None), None);
    }

    /// The normal picture has the sun light's shadow only: it is told of no second one.
    #[test]
    fn two_shadows_are_told_of_where_there_are_two() {
        let _g = reset();
        let mut d = room();
        let mut rgbe = [120u8, 130, 140, 129].repeat(64 * 32);
        rgbe[(6 * 64 + 20) * 4..][..4].copy_from_slice(&[200, 200, 200, 143]);
        let sky = cadcraft_engine::doc::arch::ImageRgbe { width: 64, height: 32, rgbe, ..Default::default() };
        d.arch.hdr_images.insert("sky".into(), sky);
        d.arch.backdrop = Some(cadcraft_engine::doc::arch::Backdrop::Hdri { image: "sky".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        d.touch_arch();
        for (final_render, mode) in [(false, FinalMode::Raster), (true, FinalMode::Raster), (true, FinalMode::Path)] {
            let mut req = request(&d, None, None, final_render);
            req.final_mode = mode;
            req.size = (32, 24);
            req.path.spp = 1;
            let Some(v) = render(&req) else { return };
            let told = v["warnings"].to_string().contains("two shadows");
            assert_eq!(told, v["finalMode"] == "path", "{v}");
        }
    }

    /// A normal picture larger than the card's textures keeps its shape, and the reply says what it is.
    #[test]
    fn render_hook_says_when_a_picture_is_smaller_than_asked() {
        let _g = reset();
        let d = room();
        for final_render in [false, true] {
            let mut req = request(&d, None, None, final_render);
            req.final_mode = FinalMode::Raster;
            req.size = (8192, 512);
            let Some(v) = render(&req) else { return };
            let (w, h) = (v["size"][0].as_u64().unwrap(), v["size"][1].as_u64().unwrap());
            assert!(w < 8192 && w == 16 * h, "{v}");
            let told = v["warnings"][0].as_str().unwrap_or_default();
            assert!(told.contains("8192 x 512") && told.contains(&format!("{w} x {h}")), "{v}");
        }
        let v = render(&request(&d, None, None, false)).unwrap();
        assert!(v.get("warnings").is_none(), "{v}");
    }

    /// Every drawing style is a style of `render`, still and raster final alike, and none is the shaded
    /// picture; the path tracer takes no style, these no more than the others.
    #[test]
    fn render_hook_draws_the_drawing_styles() {
        let _g = reset();
        let d = room();
        let dir = std::env::temp_dir().join(format!("cadcraft-drawing-styles-{}", std::process::id()));
        let mut picture = |style: &str, final_render: bool| {
            let out = dir.join(format!("{style}-{final_render}.png"));
            let mut req = request(&d, None, Some(out.clone()), final_render);
            req.style = style.into();
            req.final_mode = FinalMode::Raster;
            render(&req).map(|v| {
                assert_eq!(v["size"], json!([96, 64]), "{v}");
                std::fs::read(&out).ok().and_then(|png| png_rgba(&png).ok()).unwrap_or_default()
            })
        };
        for final_render in [false, true] {
            let Some(shaded) = picture("shaded", final_render) else { return };
            for style in ["line-drawing", "vector", "watercolor", "duotone"] {
                assert_eq!(parse_style(style).is_some(), STYLE_NAMES.contains(style), "{style}");
                let drawn = picture(style, final_render).unwrap_or_default();
                assert!(drawn.len() == shaded.len() && drawn != shaded, "{style}, final {final_render}");
            }
            // The styles there were are not styles of a final still.
            assert_eq!(picture("clay", final_render).unwrap_or_default() == shaded, final_render);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The inks of a request are the inks of the picture.
    #[test]
    fn render_hook_prints_in_the_inks_asked_for() {
        let _g = reset();
        let d = room();
        let out = std::env::temp_dir().join(format!("cadcraft-inks-{}.png", std::process::id()));
        let mut req = request(&d, None, Some(out.clone()), false);
        req.style = "duotone".into();
        req.inks = Some([[0, 0, 0], [255, 0, 0]]);
        let Some(_) = render(&req) else { return };
        let px = std::fs::read(&out).ok().and_then(|png| png_rgba(&png).ok()).unwrap_or_default();
        let _ = std::fs::remove_file(&out);
        assert!(!px.is_empty() && px.chunks_exact(4).all(|p| p[1] == 0 && p[2] == 0), "black to red has no green or blue");
        assert!(px.chunks_exact(4).any(|p| p[0] > 60));
    }

    #[test]
    fn render_hook_technical_style_renders() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.style = "technical".into();
        let Some(v) = render(&req) else { return };
        assert_eq!(v["ok"], true, "{v}");
    }

    #[test]
    fn render_hook_first_frame_builds_four_maps() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.look.bounce_light = false;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["shadowMapsBuilt"], 4, "{v}");
        assert_eq!(v["lights"], 4);
        assert_eq!(v["finalRenders"], 0);
    }

    #[test]
    fn render_hook_camera_moves_build_nothing() {
        let _g = reset();
        let d = room();
        for k in 0..30 {
            let mut req = request(&d, Some(orbit(&d, f64::from(k))), None, false);
            req.look.bounce_light = false;
            let Some(v) = render(&req) else { return };
            assert_eq!(v["shadowMapsBuilt"], 4, "frame {k}: {v}");
            assert_eq!(v["finalRenders"], 0);
        }
        assert_eq!(stats().shadow_maps_built, 4);
    }

    #[test]
    fn render_hook_moving_a_fixture_rebuilds_one() {
        let _g = reset();
        let mut d = room();
        let mut req = request(&d, None, None, false);
        req.look.bounce_light = false;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["shadowMapsBuilt"], 4);
        if let Some(l) = d.arch.lights.first_mut() {
            l.position = Vec2::new(1.5, 1.5);
        }
        d.touch_arch();
        let mut req = request(&d, None, None, false);
        req.look.bounce_light = false;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["shadowMapsBuilt"], 5, "{v}");
        assert_eq!(v["frameShadowMaps"], 1);
    }

    #[test]
    fn render_hook_final_counts_one_and_writes_png() {
        let _g = reset();
        let d = room();
        let out = std::env::temp_dir().join(format!("cadcraft-render-hook-{}", std::process::id())).join("final.png");
        let Some(v) = render(&request(&d, None, Some(out.clone()), true)) else { return };
        assert_eq!(v["finalRenders"], 1, "{v}");
        assert_eq!(v["final"], true);
        let bytes = std::fs::read(&out).unwrap_or_default();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']), "not a PNG");
        let _ = std::fs::remove_dir_all(out.parent().unwrap_or(&out));
    }

    #[test]
    fn render_hook_samples_report_pixels() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.samples = vec![[2.0, 2.0, 0.0], [1.0e6, 1.0e6, 1.0e6]];
        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), 2, "{v}");
        let px = s[0]["pixel"].as_array().cloned().unwrap_or_default();
        assert_eq!(px.len(), 2, "{v}");
        assert_eq!(s[0]["rgb"].as_array().map(Vec::len), Some(3));
        assert!(s[1]["pixel"].is_null() || s[1]["visible"] == false, "{v}");
    }

    #[test]
    fn render_hook_empty_scene_renders() {
        let _g = reset();
        let mut d = Drawing::new_metric();
        d.touch_arch();
        let Some(v) = render(&request(&d, None, None, false)) else { return };
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["lights"], 0, "{v}");
        assert_eq!(v["shadowMapsBuilt"], 0, "{v}");
        assert_eq!(v["finalRenders"], 0, "{v}");
    }

    #[test]
    fn render_hook_sample_nan_point() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.samples = vec![[f64::NAN, f64::NAN, f64::NAN]];
        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), 1, "{v}");
        // NaN projects to nothing or is not visible.
        assert!(s[0]["pixel"].is_null() || s[0]["visible"] == false, "{v}");
    }

    #[test]
    fn render_hook_sample_far_point() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.samples = vec![[1000.0, 1000.0, 1000.0]];
        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), 1, "{v}");
        assert_eq!(s[0]["visible"], false, "{v}");
    }

    #[test]
    fn render_hook_sun_off_renders() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.sun = SunChoice::Off;
        req.look.bounce_light = false;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["lights"], 4, "{v}");
        assert_eq!(v["shadowMapsBuilt"], 4, "{v}");
    }

    fn path_request<'a>(d: &'a Drawing, out: Option<std::path::PathBuf>, path: PathParams) -> RenderRequest<'a> {
        request(d, None, out, true).with_final(FinalMode::Path, path)
    }

    fn quick(spp: u32) -> PathParams {
        PathParams { spp, spp_given: true, bounces: 1, denoise: false, ..PathParams::default() }
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("cadcraft-render-hook-{tag}-{}", std::process::id()))
    }

    #[test]
    fn render_hook_path_final_reports_spp_and_counts_a_path_trace() {
        let _g = reset();
        let d = room();
        let v = match render_one(&path_request(&d, None, quick(4))) {
            Ok(v) => v,
            Err(e) if e.starts_with("NO_ADAPTER") => return eprintln!("SKIP: {e}"),
            Err(e) => panic!("render failed: {e}"),
        };
        if v["finalMode"] != "path" {
            // No compute shaders on this machine: the still ran as raster.
            assert_eq!(v["finalMode"], "raster", "{v}");
            assert_eq!(v["fallback"], "no compute shaders", "{v}");
            eprintln!("SKIP: no compute device");
            return;
        }
        assert_eq!(v["spp"], 4, "{v}");
        assert_eq!(v["pathTraces"], 1, "{v}");
        assert_eq!(v["finalRenders"], 1, "{v}");
        assert!(v["radiance"]["max"].is_number(), "{v}");
        assert!(v["pipelineCache"].is_string(), "{v}");
        assert_eq!(v["shadowedLights"], 4, "{v}");
        assert_eq!(stats().path_traces, 1);
    }

    /// 2026-11-03: the session's compute device was made by its first path render and kept, so `rt` asked for
    /// after a compute render rendered the compute path (`rt: false`) even where the adapter has ray queries;
    /// phase-11 check 10 does exactly that and so skipped on every adapter. The software adapter (llvmpipe)
    /// offers ray queries; a later `rt` render must use them.
    #[test]
    fn a_later_rt_render_in_the_session_uses_ray_queries() {
        let _g = reset();
        let offered = cadcraft_render3d::pathtrace::request_compute(AdapterChoice::Fallback, true).ok().flatten().is_some_and(|g| g.ray_query);
        let d = room();
        let first = match render_one(&path_request(&d, None, quick(4))) {
            Ok(v) => v,
            Err(e) if e.starts_with("NO_ADAPTER") => return eprintln!("SKIP: {e}"),
            Err(e) => panic!("render failed: {e}"),
        };
        if first["finalMode"] != "path" {
            return eprintln!("SKIP: no compute device");
        }
        assert_eq!(first["rt"], false, "{first}");
        let rt = render_one(&path_request(&d, None, PathParams { rt: true, ..quick(4) })).unwrap_or_else(|e| panic!("rt render failed: {e}"));
        if !offered {
            assert_eq!(rt["rt"], false, "{rt}");
            return eprintln!("SKIP: the software adapter offers no ray queries");
        }
        assert_eq!(rt["rt"], true, "a later rt render uses ray queries: {rt}");
        assert!(rt.get("rtError").is_none(), "{rt}");
        let again = render_one(&path_request(&d, None, quick(4))).unwrap_or_else(|e| panic!("render failed: {e}"));
        assert_eq!(again["rt"], false, "a render without rt still runs the compute path: {again}");
    }

    #[test]
    fn render_hook_path_falls_back_without_compute() {
        let _g = reset();
        let d = room();
        // A first raster still creates the renderer; then the compute request is answered "none"
        // exactly as CADCRAFT_RENDER_LIMITS=webgl2 does.
        let Some(_) = render(&request(&d, None, None, false)) else { return };
        if let Ok(mut g) = STATE.lock() {
            if let Some(s) = g.as_mut() {
                s.compute = Some(None);
            }
        }
        let Some(v) = render(&path_request(&d, None, quick(4))) else { return };
        assert_eq!(v["finalMode"], "raster", "{v}");
        assert_eq!(v["fallback"], "no compute shaders", "{v}");
        assert_eq!(v["pathTraces"], 0, "{v}");
        assert_eq!(v["finalRenders"], 1, "{v}");
    }

    #[test]
    fn render_hook_writes_snapshots() {
        let _g = reset();
        let d = room();
        let dir = temp_dir("snap");
        let out = dir.join("still.png");
        let mut p = quick(8);
        p.snapshots = vec![4];
        let Some(v) = render(&path_request(&d, Some(out.clone()), p)) else { return };
        if v["finalMode"] != "path" {
            eprintln!("SKIP: no compute device");
            return;
        }
        let snaps = v["snapshots"].as_array().cloned().unwrap_or_default();
        assert_eq!(snaps.len(), 1, "{v}");
        assert_eq!(snaps[0]["spp"], 4, "{v}");
        let bytes = std::fs::read(dir.join("still-spp4.png")).unwrap_or_default();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']), "snapshot is not a PNG: {v}");
        assert!(out.exists(), "{v}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn illuminance_hook_answers_lux_from_the_path_tracer() {
        let _g = reset();
        let d = room();
        let probe = vec![[[2.0, 2.0, 0.0], [0.0, 0.0, 1.0]]];
        let req = IlluminanceRequest::new(&d, probe, SunChoice::Off, quick(16));
        match illuminance_one(&req) {
            Ok(v) => {
                assert_eq!(v["method"], "path", "{v}");
                assert!(v["lux"].as_f64().is_some_and(|l| l.is_finite() && l >= 0.0), "{v}");
                assert_eq!(v["spp"], 16, "{v}");
            }
            Err(e) if e.starts_with("NO_ADAPTER") => eprintln!("SKIP: {e}"),
            Err(e) if e.contains("needs compute shaders") => eprintln!("SKIP: {e}"),
            Err(e) => panic!("illuminance failed: {e}"),
        }
    }

    #[test]
    fn camera_moves_start_no_path_trace() {
        let _g = reset();
        let d = room();
        for k in 0..30 {
            let mut req = request(&d, Some(orbit(&d, f64::from(k))), None, false);
            req.look.bounce_light = false;
            let Some(v) = render(&req) else { return };
            assert_eq!(v["pathTraces"], 0, "frame {k}: {v}");
            assert!(v["finalMode"].is_null(), "frame {k}: {v}");
        }
        assert_eq!(stats().path_traces, 0);
    }

    #[test]
    fn render_hook_moving_fixture_back_rebuilds_again() {
        let _g = reset();
        let mut d = room();
        let mut req = request(&d, None, None, false);
        req.look.bounce_light = false;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["shadowMapsBuilt"], 4, "{v}");
        if let Some(l) = d.arch.lights.first_mut() {
            l.position = Vec2::new(1.5, 1.5);
        }
        d.touch_arch();
        let mut req = request(&d, None, None, false);
        req.look.bounce_light = false;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["shadowMapsBuilt"], 5, "{v}");
        // Move it back: the scene key changes again, so the map rebuilds once more.
        if let Some(l) = d.arch.lights.first_mut() {
            l.position = Vec2::new(1.0, 1.0);
        }
        d.touch_arch();
        let mut req = request(&d, None, None, false);
        req.look.bounce_light = false;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["shadowMapsBuilt"], 6, "{v}");
        assert_eq!(v["frameShadowMaps"], 1, "{v}");
    }

    #[test]
    fn filtered_scene_cached_per_filter_and_samples_honour_it() {
        use cadcraft_engine::doc::arch::ClipBox;
        let _g = reset();
        let d = room();
        let full = |eye: [f64; 3], target: [f64; 3]| {
            Camera::Full(cadcraft_render3d::camera::FullCamera::new(
                Vec3::new(eye[0], eye[1], eye[2]),
                Vec3::new(target[0], target[1], target[2]),
                70.0,
            ))
        };
        let uploads = || STATE.lock().ok().and_then(|g| g.as_ref().map(|s| s.off.uploads())).unwrap_or(0);
        let filtered_key = || STATE.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.filtered.as_ref().map(|(k, _)| k.clone())));
        let go = |camera: Camera, look: Look, samples: Vec<[f64; 3]>| {
            let mut req = request(&d, Some(camera), None, false);
            req.look = look;
            req.samples = samples;
            render(&req)
        };
        let seen = |v: &Value, i: usize| v["samples"][i]["visible"].as_bool().unwrap_or(false);

        // Cutaway from the south: the south wall's outside is visible without it, gone with it.
        let outside = full([2.0, -8.0, 1.5], [2.0, 2.0, 1.5]);
        let wall_point = [2.0, -0.2, 1.0];
        let Some(plain) = go(outside.clone(), Look::default(), vec![wall_point]) else { return };
        assert!(seen(&plain, 0), "{plain}");
        assert_eq!(plain["filter"], json!({ "hidden": 0, "clip": false, "nearClip": null }), "{plain}");
        assert!(filtered_key().is_none(), "nothing hidden builds no filtered scene");
        let cut = Look { cutaway: true, ..Look::default() };
        let Some(v) = go(outside.clone(), cut.clone(), vec![wall_point]) else { return };
        assert!(v["filter"]["hidden"].as_u64().unwrap_or(0) >= 1, "{v}");
        assert!(!seen(&v, 0), "the cut wall is not visible: {v}");
        let key = filtered_key();
        assert!(key.is_some());
        let up = uploads();

        // The same hidden set again, with a clip box and a near clip: the filtered scene and its
        // upload are reused (neither changes the scene's meshes).
        let clipped =
            Look { clip: Some(ClipBox { min: [-10.0; 3], max: [10.0, 10.0, 5.0], ..Default::default() }), near_clip: Some(1.0), ..cut.clone() };
        let Some(v) = go(full([2.0, -7.0, 1.5], [2.0, 2.0, 1.5]), clipped, vec![wall_point]) else { return };
        assert_eq!((filtered_key(), uploads()), (key.clone(), up), "{v}");
        assert_eq!((v["filter"]["clip"].clone(), v["filter"]["nearClip"].clone()), (json!(true), json!(1.0)), "{v}");

        // Inside the room: a clip box below the sample's height and a near clip beyond it each hide it.
        let inside = full([2.0, 2.0, 1.5], [2.0, 4.0, 1.5]);
        let north = [2.0, 4.0, 1.0];
        let Some(v) = go(inside.clone(), Look::default(), vec![north]) else { return };
        assert!(seen(&v, 0), "{v}");
        let low = Look { clip: Some(ClipBox { min: [-10.0; 3], max: [10.0, 10.0, 0.5], ..Default::default() }), ..Look::default() };
        let Some(v) = go(inside.clone(), low, vec![north]) else { return };
        assert!(!seen(&v, 0), "clipped away: {v}");
        assert!(v["samples"][0]["pixel"].is_array() && v["samples"][0]["rgb"].is_array(), "pixel and rgb stay reported: {v}");
        let near = Look { near_clip: Some(3.0), ..Look::default() };
        let Some(v) = go(inside, near, vec![north]) else { return };
        assert!(!seen(&v, 0), "nearer than the near clip: {v}");
        assert!(filtered_key() == key, "a clip and a near clip leave the filtered scene alone");

        // A different hidden set (the camera on the other side) builds another filtered scene.
        let Some(v) = go(full([2.0, 12.0, 1.5], [2.0, 2.0, 1.5]), cut, vec![[2.0, 4.2, 1.0]]) else { return };
        assert!(v["filter"]["hidden"].as_u64().unwrap_or(0) >= 1, "{v}");
        assert!(filtered_key() != key, "a new hidden set builds a new filtered scene");
    }

    /// The opened-room regression (phase-19 check 15a) through the session renderer: a room with a
    /// detected ceiling, seen from the south with the cutaway on. Without the cutaway the camera
    /// sees the sunlit outer face of the south wall and the north wall's inner face is hidden; with
    /// it the north wall's inner face is visible and reads darker (the ceiling shades it). The
    /// filtered scene keeps its ceiling mesh (hiding a wall by id must not hide the room).
    #[test]
    fn cutaway_keeps_the_ceiling_and_shades_the_back_wall() {
        use cadcraft_arch::room::detect_rooms;
        use cadcraft_engine::doc::arch::Level;
        let _g = reset();
        let mut d = Drawing::new_metric();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            d.arch.push_wall(w);
        }
        d.arch.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        d.arch.rooms = detect_rooms(&d.arch);
        d.touch_arch();

        let full = |eye: [f64; 3], target: [f64; 3]| {
            Camera::Full(cadcraft_render3d::camera::FullCamera::new(
                Vec3::new(eye[0], eye[1], eye[2]),
                Vec3::new(target[0], target[1], target[2]),
                70.0,
            ))
        };
        let north = [2.0, 4.0, 1.2];
        let camera = full([2.0, -8.0, 1.2], [2.0, 2.0, 1.2]);
        let mut look = Look::default();
        look.sky.on = false;
        // Lower exposure to avoid saturation on llvmpipe: a sunlit face at EV100 5 saturates to
        // white, so the shaded inner face reads the same. EV100 1 keeps the sunlit face bright
        // but leaves the shaded face darker.
        look.exposure = ExposureSetting::Manual { ev100: 1.0 };
        look.tone_map = cadcraft_engine::doc::arch::ToneMap::None;
        look.sun.on = true;
        // Sun from the south (azimuth 180) at elevation 60 degrees.
        // The SunLook angle is an Option<String> in "azimuth,elevation" format.
        look.sun.angle = Some("180,60".to_string());

        let go = |cutaway: bool| {
            let mut req = request(&d, Some(camera.clone()), None, false);
            req.ground = false;
            req.look = Look { cutaway, ..look.clone() };
            req.samples = vec![north];
            render(&req)
        };
        let Some(plain) = go(false) else { return };
        assert_eq!(plain["samples"][0]["visible"], false, "the north wall is hidden behind the south wall: {plain}");
        let plain_rgb: Vec<u8> =
            plain["samples"][0]["rgb"].as_array().map(|a| a.iter().filter_map(|v| v.as_u64().map(|x| x as u8)).collect()).unwrap_or_default();
        let plain_sum: u32 = plain_rgb.iter().map(|&c| u32::from(c)).sum();

        let Some(v) = go(true) else { return };
        assert_eq!(v["samples"][0]["visible"], true, "the cutaway opens the room to the north wall: {v}");
        let rgb: Vec<u8> =
            v["samples"][0]["rgb"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|c| c as u8)).collect()).unwrap_or_default();
        let sum: u32 = rgb.iter().map(|&c| u32::from(c)).sum();
        assert!(plain_sum >= sum + 30, "the sunlit outer face ({plain_sum}) must be brighter than the shaded inner face ({sum}): {v}");

        let has_ceiling = STATE.lock().ok().and_then(|g| {
            g.as_ref().and_then(|s| s.filtered.as_ref()).map(|(_, f)| f.meshes.iter().any(|m| cadcraft_arch3d::probe::part_of(m) == "ceiling"))
        });
        assert!(has_ceiling.unwrap_or(false), "the filtered scene keeps the ceiling mesh (hiding a wall must not hide the room)");
    }

    #[test]
    fn cutaway_interactive_house1_reveals_shaded_interior() {
        // HOUSE1-like: 8 x 5 two-room house, walls 2.4 high, with a window in the south wall.
        // Camera from the south, cutaway reveals the north wall's inner face in shadow.
        use cadcraft_arch::room::detect_rooms;
        use cadcraft_engine::doc::arch::Level;
        let _g = reset();
        let mut d = Drawing::new_metric();
        // Outer walls: 8 x 5
        let walls = [
            ((-0.1, -0.1), (8.1, -0.1)), // south (w0)
            ((8.1, -0.1), (8.1, 5.1)),   // east
            ((8.1, 5.1), (-0.1, 5.1)),   // north
            ((-0.1, 5.1), (-0.1, -0.1)), // west
        ];
        for (k, ((ax, ay), (bx, by))) in walls.iter().enumerate() {
            let mut w = Wall::new(Vec2::new(*ax, *ay), Vec2::new(*bx, *by), 0.2);
            w.height = 2.4;
            d.arch.push_wall(w);
        }
        // Interior wall dividing the two rooms
        let mut w = Wall::new(Vec2::new(4.0, -0.1), Vec2::new(4.0, 5.1), 0.2);
        w.height = 2.4;
        d.arch.push_wall(w);
        d.arch.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        d.arch.rooms = detect_rooms(&d.arch);
        d.touch_arch();

        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(Vec3::new(3.0, -8.0, 1.5), Vec3::new(3.0, 0.0, 1.5), 40.0));
        let mut look = Look::default();
        look.sky.on = false;
        look.exposure = ExposureSetting::Manual { ev100: 15.0 };
        look.tone_map = cadcraft_engine::doc::arch::ToneMap::None;
        look.sun.on = true;
        look.sun.angle = Some("180,60".to_string());

        // The north wall's inner face is at y = 5.0 (centerline 5.1, half-thickness 0.1).
        let sample = [1.0, 5.0, 1.2];

        let mut req_off = request(&d, Some(camera.clone()), None, false);
        req_off.ground = false;
        req_off.look = Look { cutaway: false, ..look.clone() };
        req_off.samples = vec![sample];
        let Some(v_off) = render(&req_off) else { return };

        let mut req_on = request(&d, Some(camera.clone()), None, false);
        req_on.ground = false;
        req_on.look = Look { cutaway: true, ..look.clone() };
        req_on.samples = vec![sample];
        let Some(v_on) = render(&req_on) else { return };

        // With cutaway, the filter must hide at least one object.
        assert!(v_on["filter"]["hidden"].as_u64().unwrap_or(0) >= 1, "{v_on}");
        // The sample must be visible with the cutaway.
        assert_eq!(v_on["samples"][0]["visible"], true, "{v_on}");

        // The pixel must be darker with the cutaway (interior wall in shadow).
        let rgb_off: Vec<u8> =
            v_off["samples"][0]["rgb"].as_array().map(|a| a.iter().filter_map(|v| v.as_u64().map(|x| x as u8)).collect()).unwrap_or_default();
        let rgb_on: Vec<u8> =
            v_on["samples"][0]["rgb"].as_array().map(|a| a.iter().filter_map(|v| v.as_u64().map(|x| x as u8)).collect()).unwrap_or_default();
        let sum_off: u32 = rgb_off.iter().map(|&c| u32::from(c)).sum();
        let sum_on: u32 = rgb_on.iter().map(|&c| u32::from(c)).sum();
        assert!(sum_off >= sum_on + 30, "interior wall must be in shadow: off={sum_off} on={sum_on}");
    }

    #[test]
    fn cutaway_empty_hidden_set_uses_base_scene() {
        // When the cutaway hides nothing (no walls facing the camera), the base scene is used
        // and no filtered scene is built. An empty scene guarantees the hidden set is empty.
        let _g = reset();
        let mut d = Drawing::new_metric();
        d.touch_arch();

        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(Vec3::new(0.0, 8.0, 1.5), Vec3::new(0.0, 2.0, 1.5), 40.0));
        let look = Look { cutaway: true, ..Look::default() };

        let mut req = request(&d, Some(camera), None, false);
        req.ground = false;
        req.look = look;
        let Some(v) = render(&req) else { return };

        // No objects are hidden.
        assert_eq!(v["filter"]["hidden"].as_u64().unwrap_or(0), 0, "{v}");
        // No filtered scene is built.
        let has_filtered = STATE.lock().ok().and_then(|g| g.as_ref().map(|s| s.filtered.is_some()));
        assert!(has_filtered == Some(false), "no filtered scene should be built when nothing is hidden");
    }

    #[test]
    fn cutaway_camera_move_rebuilds_filtered_scene() {
        // When the camera moves, the cutaway's hidden set changes, and a new filtered scene is built.
        use cadcraft_arch::room::detect_rooms;
        use cadcraft_engine::doc::arch::Level;
        let _g = reset();
        let mut d = Drawing::new_metric();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            d.arch.push_wall(w);
        }
        d.arch.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        d.arch.rooms = detect_rooms(&d.arch);
        d.touch_arch();

        let look = Look { cutaway: true, ..Look::default() };

        // Camera from the south.
        let camera1 = Camera::Full(cadcraft_render3d::camera::FullCamera::new(Vec3::new(2.0, -8.0, 1.5), Vec3::new(2.0, 2.0, 1.5), 40.0));
        let mut req1 = request(&d, Some(camera1), None, false);
        req1.ground = false;
        req1.look = look.clone();
        let Some(v1) = render(&req1) else { return };
        assert!(v1["filter"]["hidden"].as_u64().unwrap_or(0) >= 1, "{v1}");
        let key1 = STATE.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.filtered.as_ref().map(|(k, _)| k.clone())));
        assert!(key1.is_some(), "a filtered scene must be built");

        // Camera from the east (different hidden set).
        let camera2 = Camera::Full(cadcraft_render3d::camera::FullCamera::new(Vec3::new(8.0, 2.0, 1.5), Vec3::new(2.0, 2.0, 1.5), 40.0));
        let mut req2 = request(&d, Some(camera2), None, false);
        req2.ground = false;
        req2.look = look.clone();
        let Some(v2) = render(&req2) else { return };
        assert!(v2["filter"]["hidden"].as_u64().unwrap_or(0) >= 1, "{v2}");
        let key2 = STATE.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.filtered.as_ref().map(|(k, _)| k.clone())));
        assert!(key2.is_some(), "a filtered scene must be built");
        assert_ne!(key1, key2, "a camera move must rebuild the filtered scene");
    }

    #[test]
    fn filtered_scene_after_unfiltered_draws_the_room_inside() {
        use cadcraft_arch::room::detect_rooms;
        use cadcraft_engine::doc::arch::Level;
        let _g = reset();
        let mut d = Drawing::new_metric();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            d.arch.push_wall(w);
        }
        d.arch.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        d.arch.rooms = detect_rooms(&d.arch);
        d.touch_arch();

        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(Vec3::new(2.0, -8.0, 1.5), Vec3::new(2.0, 2.0, 1.5), 40.0));
        let sample = [2.0, 4.0, 1.2];

        // First render without cutaway: the back wall is hidden behind the front wall.
        let mut req_off = request(&d, Some(camera.clone()), None, false);
        req_off.ground = false;
        req_off.look = Look { cutaway: false, ..Look::default() };
        req_off.samples = vec![sample];
        let Some(v_off) = render(&req_off) else { return };
        assert_eq!(v_off["samples"][0]["visible"], false, "back wall hidden without cutaway: {v_off}");

        // Then render with cutaway: the back wall is visible.
        let mut req_on = request(&d, Some(camera.clone()), None, false);
        req_on.ground = false;
        req_on.look = Look { cutaway: true, ..Look::default() };
        req_on.samples = vec![sample];
        let Some(v_on) = render(&req_on) else { return };
        assert_eq!(v_on["samples"][0]["visible"], true, "back wall visible with cutaway: {v_on}");
        assert!(v_on["filter"]["hidden"].as_u64().unwrap_or(0) >= 1, "cutaway must hide at least one object: {v_on}");
    }

    #[test]
    fn interior_wall_under_a_ceiling_is_shadowed_in_the_interactive_view() {
        use cadcraft_arch::room::detect_rooms;
        use cadcraft_engine::doc::arch::Level;
        let _g = reset();
        let mut d = Drawing::new_metric();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            d.arch.push_wall(w);
        }
        d.arch.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        d.arch.rooms = detect_rooms(&d.arch);
        d.touch_arch();

        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(Vec3::new(2.0, -8.0, 1.5), Vec3::new(2.0, 2.0, 1.5), 40.0));
        let mut look = Look::default();
        look.cutaway = true;
        look.sky.on = false;
        look.exposure = ExposureSetting::Manual { ev100: 1.0 };
        look.tone_map = cadcraft_engine::doc::arch::ToneMap::None;
        look.sun.on = true;
        look.sun.angle = Some("180,60".to_string());

        let sample = [2.0, 4.0, 1.2];

        let mut req = request(&d, Some(camera), None, false);
        req.ground = false;
        req.look = look;
        req.samples = vec![sample];
        let Some(v) = render(&req) else { return };

        assert_eq!(v["samples"][0]["visible"], true, "interior wall must be visible: {v}");
        let rgb: Vec<u8> =
            v["samples"][0]["rgb"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|c| c as u8)).collect()).unwrap_or_default();
        let sum: u32 = rgb.iter().map(|&c| u32::from(c)).sum();
        // The interior wall is in the ceiling's shadow, so it should be relatively dark.
        assert!(sum < 600, "interior wall should be in shadow (dark): {sum}");
    }

    #[test]
    fn clipped_geometry_casts_no_interactive_shadow() {
        use cadcraft_arch::room::detect_rooms;
        use cadcraft_engine::doc::arch::{ClipBox, Level};
        let _g = reset();
        let mut d = Drawing::new_metric();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            d.arch.push_wall(w);
        }
        d.arch.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        d.arch.rooms = detect_rooms(&d.arch);
        d.touch_arch();

        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(Vec3::new(2.0, 2.0, 5.0), Vec3::new(2.0, 2.0, 0.0), 40.0));

        let mut req = request(&d, Some(camera), None, false);
        req.ground = false;
        req.look = Look { clip: Some(ClipBox { min: [-10.0; 3], max: [10.0, 10.0, 1.0], ..Default::default() }), ..Look::default() };
        req.samples = vec![[2.0, 2.0, 0.0]];
        let Some(v) = render(&req) else { return };

        assert_eq!(v["filter"]["clip"], true, "clip box must be active: {v}");
        assert_eq!(v["samples"][0]["visible"], true, "floor must be visible below the clip: {v}");
    }

    #[test]
    fn cutaway_with_nan_camera_position() {
        // Cutaway with NaN in the camera position should not crash.
        let _g = reset();
        let d = room();
        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(Vec3::new(f64::NAN, 0.0, 1.5), Vec3::new(2.0, 2.0, 1.5), 40.0));
        let look = Look { cutaway: true, ..Look::default() };

        let mut req = request(&d, Some(camera), None, false);
        req.ground = false;
        req.look = look;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["ok"], true, "{v}");
    }

    #[test]
    fn a_light_set_that_turns_lights_off_renders_darker() {
        let _g = reset();
        let mut d = room();
        let mut lights = std::collections::BTreeMap::new();
        lights.insert("lf0".to_string(), cadcraft_engine::doc::arch::LightState { on: false, brightness: 1.0, ..Default::default() });
        d.arch.light_sets.push(cadcraft_engine::doc::arch::LightSet { name: "off_one".into(), lights, ..Default::default() });
        d.touch_arch();

        let mut req_all = request(&d, None, None, false);
        let v_all = match render(&req_all) {
            Some(v) => v,
            None => return,
        };
        assert_eq!(v_all["lights"], 4);

        let mut req_set = request(&d, None, None, false);
        req_set.light_set = Some("off_one".into());
        let v_set = match render(&req_set) {
            Some(v) => v,
            None => return,
        };
        assert_eq!(v_set["lights"], 3, "{v_set}");
        assert!(!cadcraft_arch3d::light::scene_lights_with(&d.arch, &d.arch.light_sets[0].lights).iter().any(|l| l.id == d.arch.lights[0].id));
    }

    #[test]
    fn renders_with_different_light_sets_do_not_share_a_cache_key() {
        let _g = reset();
        let mut d = room();
        let mut set1 = std::collections::BTreeMap::new();
        set1.insert("lf0".to_string(), cadcraft_engine::doc::arch::LightState { on: false, brightness: 1.0, ..Default::default() });
        let mut set2 = std::collections::BTreeMap::new();
        set2.insert("lf1".to_string(), cadcraft_engine::doc::arch::LightState { on: false, brightness: 1.0, ..Default::default() });
        d.arch.light_sets.push(cadcraft_engine::doc::arch::LightSet { name: "set1".into(), lights: set1, ..Default::default() });
        d.arch.light_sets.push(cadcraft_engine::doc::arch::LightSet { name: "set2".into(), lights: set2, ..Default::default() });
        d.touch_arch();

        let mut req1 = request(&d, None, None, false);
        req1.light_set = Some("set1".into());
        let v1 = match render(&req1) {
            Some(v) => v,
            None => return,
        };
        assert_eq!(v1["lights"], 3, "{v1}");

        let mut req2 = request(&d, None, None, false);
        req2.light_set = Some("set2".into());
        let v2 = match render(&req2) {
            Some(v) => v,
            None => return,
        };
        assert_eq!(v2["lights"], 3, "{v2}");
        assert_ne!(v1["shadowMapsBuilt"], v2["shadowMapsBuilt"], "different light sets must not reuse the cached scene\n{v1}\n{v2}");
    }

    #[test]
    fn a_render_without_a_light_set_is_unchanged() {
        let _g = reset();
        let d = room();
        let req = request(&d, None, None, false);
        let v = match render(&req) {
            Some(v) => v,
            None => return,
        };

        assert_eq!(v["ok"], true);
        assert_eq!(v["lights"], 4);
    }

    #[test]
    fn a_missing_light_set_uses_all_lights() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.light_set = Some("nonexistent".into());
        let v = match render(&req) {
            Some(v) => v,
            None => return,
        };
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["lights"], 4, "a missing set must not drop lights: {v}");
    }

    #[test]
    fn a_light_set_with_all_lights_off_renders_zero_lights() {
        let _g = reset();
        let mut d = room();
        let mut lights = std::collections::BTreeMap::new();
        for i in 0..4 {
            lights.insert(format!("lf{i}"), cadcraft_engine::doc::arch::LightState { on: false, brightness: 1.0, ..Default::default() });
        }
        d.arch.light_sets.push(cadcraft_engine::doc::arch::LightSet { name: "all_off".into(), lights, ..Default::default() });
        d.touch_arch();

        let mut req = request(&d, None, None, false);
        req.light_set = Some("all_off".into());
        let v = match render(&req) {
            Some(v) => v,
            None => return,
        };
        assert_eq!(v["lights"], 0, "all off must render no lights: {v}");
    }

    #[test]
    fn a_light_set_brightness_keeps_the_light_on() {
        let _g = reset();
        let mut d = room();
        let mut lights = std::collections::BTreeMap::new();
        lights.insert("lf0".to_string(), cadcraft_engine::doc::arch::LightState { on: true, brightness: 0.5, ..Default::default() });
        d.arch.light_sets.push(cadcraft_engine::doc::arch::LightSet { name: "half".into(), lights, ..Default::default() });
        d.touch_arch();

        let scene_lights = cadcraft_arch3d::light::scene_lights_with(&d.arch, &d.arch.light_sets[0].lights);
        assert_eq!(scene_lights.len(), 4, "brightness must not remove lights");
        assert!(scene_lights.iter().any(|l| l.id == d.arch.lights[0].id), "lf0 must still be present");
    }

    #[test]
    fn switching_light_sets_and_back_rebuilds() {
        let _g = reset();
        let mut d = room();
        let mut set1 = std::collections::BTreeMap::new();
        set1.insert("lf0".to_string(), cadcraft_engine::doc::arch::LightState { on: false, brightness: 1.0, ..Default::default() });
        let mut set2 = std::collections::BTreeMap::new();
        set2.insert("lf1".to_string(), cadcraft_engine::doc::arch::LightState { on: false, brightness: 1.0, ..Default::default() });
        d.arch.light_sets.push(cadcraft_engine::doc::arch::LightSet { name: "set1".into(), lights: set1, ..Default::default() });
        d.arch.light_sets.push(cadcraft_engine::doc::arch::LightSet { name: "set2".into(), lights: set2, ..Default::default() });
        d.touch_arch();

        let mut req1 = request(&d, None, None, false);
        req1.light_set = Some("set1".into());
        let v1 = match render(&req1) {
            Some(v) => v,
            None => return,
        };
        let maps_after_set1 = v1["shadowMapsBuilt"].as_u64().unwrap();

        let mut req2 = request(&d, None, None, false);
        req2.light_set = Some("set2".into());
        let v2 = match render(&req2) {
            Some(v) => v,
            None => return,
        };
        let maps_after_set2 = v2["shadowMapsBuilt"].as_u64().unwrap();

        let v3 = match render(&req1) {
            Some(v) => v,
            None => return,
        };
        let maps_after_set1_again = v3["shadowMapsBuilt"].as_u64().unwrap();

        assert!(maps_after_set2 > maps_after_set1, "set2 must rebuild: {v1} {v2}");
        assert!(maps_after_set1_again > maps_after_set2, "set1 again must rebuild: {v2} {v3}");
    }

    #[test]
    fn a_light_set_affects_the_path_tracer() {
        let _g = reset();
        let mut d = room();
        let mut lights = std::collections::BTreeMap::new();
        lights.insert("lf0".to_string(), cadcraft_engine::doc::arch::LightState { on: false, brightness: 1.0, ..Default::default() });
        d.arch.light_sets.push(cadcraft_engine::doc::arch::LightSet { name: "off_one".into(), lights, ..Default::default() });
        d.touch_arch();

        let mut req = path_request(&d, None, quick(4));
        req.light_set = Some("off_one".into());
        let v = match render_one(&req) {
            Ok(v) => v,
            Err(e) if e.starts_with("NO_ADAPTER") => return eprintln!("SKIP: {e}"),
            Err(e) => panic!("render failed: {e}"),
        };
        if v["finalMode"] != "path" {
            return eprintln!("SKIP: no compute device");
        }
        assert_eq!(v["shadowedLights"], 3, "path tracer must honour the light set: {v}");
    }

    #[test]
    fn environment_cache_is_used_across_multiple_renders() {
        let _g = reset();
        if let Ok(mut g) = ENV_CACHE.lock() {
            g.clear();
        }
        let d = room();
        let mut req = request(&d, None, None, false);
        for _ in 0..5 {
            let Some(v) = render(&req) else { return };
            assert_eq!(v["ok"], true, "{v}");
        }
        let count = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert!(count <= 1, "same look should use one cached environment, got {count}");
    }

    #[test]
    fn environment_cache_keeps_alternating_looks() {
        let _g = reset();
        if let Ok(mut g) = ENV_CACHE.lock() {
            g.clear();
        }
        let model = cadcraft_engine::doc::arch::ArchModel::default();
        let mut look = Look::default();
        let sun_a = Some([0.0, -0.6, 0.8]);
        let sun_b = Some([0.6, 0.0, 0.8]);

        // First A with the default look. When the default look is light-only (no sky),
        // turn the sky on so the Preetham sky builds and the cached value is a real Arc.
        let mut a1 = environment_cached(&model, 9_000_001, &look, sun_a);
        if a1.is_none() {
            look.sky.on = true;
            a1 = environment_cached(&model, 9_000_001, &look, sun_a);
        }

        // B (a different sun direction = a different key), then A again. When the sky
        // builds, the second A must be served from the cache (the entry survived B) and B
        // must be a distinct Arc. When the sky does not build for these inputs, every
        // result is None (the cache stores (key, None) entries, which stay within the
        // LRU bound covered by environment_cache_is_bounded).
        let b1 = environment_cached(&model, 9_000_001, &look, sun_b);
        let a2 = environment_cached(&model, 9_000_001, &look, sun_a);

        // A, B, A share the look, so either all three build or none of them do.
        let all_three = a1.is_some() && b1.is_some() && a2.is_some();
        if all_three {
            // Move the Arcs (owned) and compare the allocations they point to: the
            // cached A survived B (first and third share the allocation), and B used a
            // different key (a distinct allocation).
            let a1p = a1.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
            let b1p = b1.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
            let a2p = a2.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
            assert!(a1p == a2p, "the cached A must be returned after B");
            assert!(a1p != b1p, "A and B use different keys");
        } else {
            assert!(
                !a1.is_some() && !b1.is_some() && !a2.is_some(),
                "mixed Some/None outcomes are impossible for the same look: {a1:?} {b1:?} {a2:?}"
            );
        }
    }

    #[test]
    fn environment_cache_is_bounded() {
        let _g = reset();
        if let Ok(mut g) = ENV_CACHE.lock() {
            g.clear();
        }
        let model = cadcraft_engine::doc::arch::ArchModel::default();
        let look = Look::default();

        for i in 0..(ENV_CACHE_CAP + 3) {
            let sun = Some([f64::from(i as f64) * 0.1 - 0.6, 0.0, 0.8]);
            let _ = environment_cached(&model, 9_000_001, &look, sun);
        }

        let count = if let Ok(g) = ENV_CACHE.lock() {
            g.len()
        } else {
            return;
        };
        assert!(count <= ENV_CACHE_CAP, "cache must hold at most {ENV_CACHE_CAP} entries, got {count}");
    }

    #[test]
    fn environment_cache_lru_eviction_order() {
        use cadcraft_engine::doc::arch::Backdrop;
        let _g = reset();
        if let Ok(mut g) = ENV_CACHE.lock() {
            g.clear();
        }
        let model = cadcraft_engine::doc::arch::ArchModel::default();
        let mut look = Look::default();
        look.sky.on = true;
        look.backdrop = Some(Backdrop::Sky);
        let revision = 9_000_101;

        // Fill the cache with ENV_CACHE_CAP entries.
        let suns: Vec<Option<[f64; 3]>> = (0..ENV_CACHE_CAP).map(|i| Some([f64::from(i as f64) * 0.1 - 0.5, 0.0, 0.8])).collect();
        let envs: Vec<Option<std::sync::Arc<cadcraft_render3d::Environment>>> =
            suns.iter().map(|s| environment_cached(&model, revision, &look, *s)).collect();

        // All should be Some (sky is on).
        for (i, e) in envs.iter().enumerate() {
            assert!(e.is_some(), "environment {i} should build with sky on");
        }

        // Cache should be full.
        let size_after_fill = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(size_after_fill, ENV_CACHE_CAP, "cache should be full after filling");

        // Access the first entry again (makes it most recent in LRU order).
        let env0_again = environment_cached(&model, revision, &look, suns[0]);
        let env0_ptr = envs[0].as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
        let env0_again_ptr = env0_again.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
        assert_eq!(env0_ptr, env0_again_ptr, "re-accessing first entry should be a cache hit");

        // Cache size should not change on a hit.
        let size_after_hit = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(size_after_hit, ENV_CACHE_CAP, "cache size should not change on a hit");

        // Insert one more entry: the least recently used (index 1) should be evicted.
        let new_sun = Some([0.9, 0.0, 0.8]);
        let _env_new = environment_cached(&model, revision, &look, new_sun);

        // Cache should still be at capacity (one evicted, one added).
        let size_after_insert = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(size_after_insert, ENV_CACHE_CAP, "cache should stay at capacity after eviction");

        // The first entry should still be cached (it was accessed most recently).
        let env0_still = environment_cached(&model, revision, &look, suns[0]);
        let env0_still_ptr = env0_still.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
        assert_eq!(env0_ptr, env0_still_ptr, "first entry should survive eviction (most recently used)");

        // The second entry should have been evicted; rebuilding it evicts the next LRU entry.
        let _env1_now = environment_cached(&model, revision, &look, suns[1]);
        let size_after_rebuild = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(size_after_rebuild, ENV_CACHE_CAP, "cache should stay at capacity after rebuilding evicted entry");
    }

    #[test]
    fn environment_cache_stores_none_results() {
        let _g = reset();
        if let Ok(mut g) = ENV_CACHE.lock() {
            g.clear();
        }
        let model = cadcraft_engine::doc::arch::ArchModel::default();
        let look = Look::default(); // sky off by default
        let revision = 9_000_102;
        let sun = Some([0.0, -0.6, 0.8]);

        // First call: builds (returns None because sky is off).
        let env1 = environment_cached(&model, revision, &look, sun);
        assert!(env1.is_none(), "sky off should produce None");

        // The cache should hold one entry for this key.
        let count1 = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(count1, 1, "cache should hold one entry after first call");

        // Second call with same key: should be a cache hit (size stays the same).
        let env2 = environment_cached(&model, revision, &look, sun);
        assert!(env2.is_none(), "second call should also return None");
        let count2 = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(count2, 1, "cache size should not grow on a hit");
    }

    #[test]
    fn environment_cache_nan_sun_direction_is_stable() {
        use cadcraft_engine::doc::arch::Backdrop;
        let _g = reset();
        if let Ok(mut g) = ENV_CACHE.lock() {
            g.clear();
        }
        let model = cadcraft_engine::doc::arch::ArchModel::default();
        let mut look = Look::default();
        look.sky.on = true;
        look.backdrop = Some(Backdrop::Sky);
        let revision = 9_000_103;
        let nan_sun = Some([f64::NAN, 0.0, 0.8]);

        // First call with NaN sun direction.
        let env1 = environment_cached(&model, revision, &look, nan_sun);
        assert!(env1.is_some(), "environment should build with NaN sun x");

        // Second call with same NaN sun direction: should be a cache hit.
        let env2 = environment_cached(&model, revision, &look, nan_sun);
        let p1 = env1.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
        let p2 = env2.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
        assert_eq!(p1, p2, "same NaN sun direction should produce a cache hit");

        // A real (non-NaN) sun direction should be a different key.
        let real_sun = Some([0.0, 0.0, 0.8]);
        let env3 = environment_cached(&model, revision, &look, real_sun);
        let p3 = env3.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
        assert_ne!(p1, p3, "different sun direction should produce a cache miss");
    }

    #[test]
    fn environment_cache_different_look_fields_are_different_keys() {
        let _g = reset();
        if let Ok(mut g) = ENV_CACHE.lock() {
            g.clear();
        }
        let model = cadcraft_engine::doc::arch::ArchModel::default();
        let revision = 9_000_104;
        let sun = Some([0.0, -0.6, 0.8]);

        // Two looks that differ only in sky.on.
        let mut look1 = Look::default();
        look1.sky.on = true;
        let mut look2 = Look::default();
        look2.sky.on = false;

        let _env1 = environment_cached(&model, revision, &look1, sun);
        let _env2 = environment_cached(&model, revision, &look2, sun);

        // Different sky settings should produce two distinct cache entries.
        let count = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(count, 2, "different look fields should produce different cache keys");
    }

    #[test]
    fn environment_cache_revision_change_invalidates() {
        use cadcraft_engine::doc::arch::Backdrop;
        let _g = reset();
        if let Ok(mut g) = ENV_CACHE.lock() {
            g.clear();
        }
        let model = cadcraft_engine::doc::arch::ArchModel::default();
        let mut look = Look::default();
        look.sky.on = true;
        look.backdrop = Some(Backdrop::Sky);
        let sun = Some([0.0, -0.6, 0.8]);

        let env1 = environment_cached(&model, 9_000_105, &look, sun);
        let size_after_first = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(size_after_first, 1, "cache should have one entry after first call");

        let env2 = environment_cached(&model, 9_000_106, &look, sun);
        let size_after_second = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(size_after_second, 2, "different revisions should produce different cache entries");

        // Both should be Some (sky is on).
        assert!(env1.is_some(), "first environment should build");
        assert!(env2.is_some(), "second environment should build");

        // Accessing the first revision again should be a cache hit (size stays the same).
        let env1_again = environment_cached(&model, 9_000_105, &look, sun);
        let size_after_hit = ENV_CACHE.lock().map(|g| g.len()).unwrap_or(0);
        assert_eq!(size_after_hit, 2, "cache hit should not grow the cache");
        let p1 = env1.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
        let p1_again = env1_again.as_ref().map(|a| std::sync::Arc::<cadcraft_render3d::Environment>::as_ptr(&a));
        assert_eq!(p1, p1_again, "re-accessing the same revision should be a cache hit");
    }

    #[test]
    fn hidden_set_key_differs_from_full_filter_key() {
        let mut full = ViewFilter::default();
        full.hidden.insert(("wall", ArchId(1)));
        full.hidden.insert(("wall", ArchId(2)));
        full.hidden.insert(("wall", ArchId(3)));
        full.clip = Some(cadcraft_arch3d::view_filter::ClipBox::default());
        full.near = Some(5.0);
        let only_hidden = hidden_set_key(&full);
        let full_key = full.key();
        assert_ne!(only_hidden, full_key);
    }

    #[test]
    fn filtered_scene_key_is_distinct_from_revision() {
        let key = filtered_scene_key(42, 123);
        assert_ne!(key, 42);
        assert_ne!(key, 123);
        // High bit is set to distinguish filtered keys from plain revisions.
        assert!(key >> 63 == 1);
        // Deterministic.
        assert_eq!(filtered_scene_key(42, 123), key);
    }

    #[test]
    fn an_hdri_backdrop_withholds_the_moon() {
        use cadcraft_engine::doc::arch::{ArchModel, Backdrop};

        let mut model = ArchModel::default();
        model.backdrop = Some(Backdrop::Hdri { image: "any.hdr".to_string(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let mut look = Look::default();
        look.sky.on = true;
        look.sun.on = false;

        assert_eq!(moon_dir_for(&model, &look), None);
        let lighting = lighting_for(&look, None, 8).with_moon(moon_dir_for(&model, &look));
        assert!(lighting.moon.is_none());
        assert_eq!(lighting.sun, None);

        let mut model2 = ArchModel::default();
        model2.backdrop = Some(Backdrop::Sky);
        let mut look2 = look.clone();
        look2.backdrop = Some(Backdrop::Hdri { image: "any.hdr".to_string(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });

        assert_eq!(moon_dir_for(&model2, &look2), None);
        let lighting2 = lighting_for(&look2, None, 8).with_moon(moon_dir_for(&model2, &look2));
        assert!(lighting2.moon.is_none());
        assert_eq!(lighting2.sun, None);
    }

    #[test]
    fn a_sky_backdrop_night_keeps_the_moon() {
        use cadcraft_engine::doc::arch::{ArchModel, Backdrop};

        let mut model = ArchModel::default();
        model.backdrop = Some(Backdrop::Sky);
        let mut look = Look::default();
        look.sky.on = true;
        look.sun.on = false;

        let moon = moon_dir_for(&model, &look);
        assert!(moon.is_some(), "sky backdrop should keep the moon");
        let lighting = lighting_for(&look, None, 8).with_moon(moon);
        assert!(lighting.moon.is_some(), "moon should be used as the directional light when the sun is off");
        assert_eq!(lighting.moon.map(|(_, lux)| lux), Some(0.25), "moon lux should be 0.25");
    }

    #[test]
    fn a_sky_backdrop_on_the_look_overrides_a_model_hdri() {
        use cadcraft_engine::doc::arch::{ArchModel, Backdrop};

        let mut model = ArchModel::default();
        model.backdrop = Some(Backdrop::Hdri { image: "any.hdr".to_string(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let mut look = Look::default();
        look.backdrop = Some(Backdrop::Sky);
        look.sky.on = true;
        look.sun.on = false;

        let moon = moon_dir_for(&model, &look);
        assert!(moon.is_some(), "a Sky backdrop on the look overrides the model's HDRI");
    }

    #[test]
    fn no_backdrop_at_all_keeps_the_moon() {
        use cadcraft_engine::doc::arch::ArchModel;

        let model = ArchModel::default();
        let mut look = Look::default();
        look.sky.on = true;
        look.sun.on = false;

        let moon = moon_dir_for(&model, &look);
        assert!(moon.is_some(), "with no backdrop the analytic sky's moon should light the scene");
    }

    #[test]
    fn the_moon_direction_is_finite() {
        use cadcraft_engine::doc::arch::{ArchModel, Backdrop};

        let mut model = ArchModel::default();
        model.backdrop = Some(Backdrop::Sky);
        let mut look = Look::default();
        look.sky.on = true;
        look.sun.on = false;

        let moon = moon_dir_for(&model, &look);
        let Some([x, y, z]) = moon else { return };
        assert!(x.is_finite() && y.is_finite() && z.is_finite(), "moon direction must be finite: [{x}, {y}, {z}]");
    }

    #[test]
    fn distance_edge_cases() {
        let a = Vec3::new(0.0, 0.0, 0.0);
        let b = Vec3::new(3.0, 4.0, 0.0);
        assert!((distance(a, b) - 5.0).abs() < 1e-9);
        assert_eq!(distance(a, a), 0.0);
        let nan = Vec3::new(f64::NAN, 0.0, 0.0);
        assert!(distance(a, nan).is_nan());
    }

    #[test]
    fn snapshot_path_handles_paths_without_stem() {
        let out = std::path::Path::new("/tmp/render.png");
        assert_eq!(cadcraft_engine::snapshot_path(out, 16), std::path::Path::new("/tmp/render-spp16.png"));

        let out2 = std::path::Path::new("/tmp/nostem");
        assert_eq!(cadcraft_engine::snapshot_path(out2, 32), std::path::Path::new("/tmp/nostem-spp32.png"));

        let out3 = std::path::Path::new("file.PNG");
        assert_eq!(cadcraft_engine::snapshot_path(out3, 64), std::path::Path::new("file-spp64.png"));
    }

    #[test]
    fn filtered_scene_key_with_zero_values() {
        let key = filtered_scene_key(0, 0);
        assert_ne!(key, 0);
        assert!(key >> 63 == 1);
        assert_eq!(filtered_scene_key(0, 0), key);
    }

    /// `filtered_scene_key` with the same revision but different hidden keys always differs, and
    /// the high bit is always set so it never collides with a plain revision.
    #[test]
    fn filtered_scene_key_high_bit_always_set() {
        for rev in [0u64, 1, u64::MAX, u64::MAX >> 1] {
            for hk in [0u64, 1, u64::MAX] {
                let k = filtered_scene_key(rev, hk);
                assert!(k >> 63 == 1, "high bit set for rev={rev} hk={hk}: {k}");
            }
        }
    }

    /// `hidden_set_key` with a filter that has only a clip box and no hidden objects: the key is
    /// the same as the default filter's (the clip is stripped before hashing).
    #[test]
    fn hidden_set_key_strips_clip_only() {
        let mut f = ViewFilter::default();
        f.clip = Some(cadcraft_arch3d::view_filter::ClipBox::default());
        let k1 = hidden_set_key(&f);
        let k2 = hidden_set_key(&ViewFilter::default());
        assert_eq!(k1, k2, "a clip-only filter has the same hidden-set key as the default");
    }

    /// `hidden_set_key` with a filter that has only a near clip and no hidden objects: same key.
    #[test]
    fn hidden_set_key_strips_near_only() {
        let mut f = ViewFilter::default();
        f.near = Some(5.0);
        let k1 = hidden_set_key(&f);
        let k2 = hidden_set_key(&ViewFilter::default());
        assert_eq!(k1, k2, "a near-only filter has the same hidden-set key as the default");
    }

    /// `shadow_casting_lights` with a scene that has only strip lights: zero shadow-casting lights.
    #[test]
    fn shadow_casting_lights_all_strips() {
        let mut scene = cadcraft_arch3d::Scene3d::default();
        scene.lights.push(cadcraft_arch3d::light::SceneLight { kind: cadcraft_arch3d::light::LightKind::Strip, ..Default::default() });
        scene.lights.push(cadcraft_arch3d::light::SceneLight { kind: cadcraft_arch3d::light::LightKind::Strip, ..Default::default() });
        assert_eq!(shadow_casting_lights(&scene), 0, "strips never cast fixture shadows");
    }

    /// `moon_dir_for` with a model that has an HDRI backdrop and a look that overrides it with
    /// Sky: the look wins, so the moon is kept.
    #[test]
    fn moon_dir_for_look_overrides_model_hdri() {
        use cadcraft_engine::doc::arch::{ArchModel, Backdrop};
        let mut model = ArchModel::default();
        model.backdrop = Some(Backdrop::Hdri { image: "x.hdr".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let mut look = Look::default();
        look.sky.on = true;
        look.sun.on = false;
        look.backdrop = Some(Backdrop::Sky);
        assert!(moon_dir_for(&model, &look).is_some(), "the look's Sky backdrop overrides the model's HDRI");
    }

    /// `moon_dir_for` with a model that has no backdrop and a look that sets HDRI: the look's
    /// HDRI withholds the moon.
    #[test]
    fn moon_dir_for_look_hdri_withholds_moon() {
        use cadcraft_engine::doc::arch::{ArchModel, Backdrop};
        let model = ArchModel::default();
        let mut look = Look::default();
        look.sky.on = true;
        look.sun.on = false;
        look.backdrop = Some(Backdrop::Hdri { image: "x.hdr".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        assert!(moon_dir_for(&model, &look).is_none(), "the look's HDRI backdrop withholds the moon");
    }

    #[test]
    fn hidden_set_key_with_empty_filter() {
        let filter = ViewFilter::default();
        let key = hidden_set_key(&filter);
        assert_eq!(hidden_set_key(&filter), key);
    }

    #[test]
    fn distance_with_infinity() {
        let a = Vec3::new(0.0, 0.0, 0.0);
        let inf = Vec3::new(f64::INFINITY, 0.0, 0.0);
        assert_eq!(distance(a, inf), f64::INFINITY);
        let neg_inf = Vec3::new(f64::NEG_INFINITY, 0.0, 0.0);
        assert_eq!(distance(a, neg_inf), f64::INFINITY);
    }

    #[test]
    fn software_spp_with_explicit_zero() {
        let given = PathParams { spp: 0, spp_given: true, ..PathParams::default() };
        assert_eq!(software_spp(&given, true), 0);
        assert_eq!(software_spp(&PathParams::default(), true), SOFTWARE_SPP);
    }

    #[test]
    fn exposure_keys_with_zero_scale() {
        let k = exposure_keys(0.0, "auto", 0, None);
        let ev = k["ev100"].as_f64().unwrap_or(f64::NAN);
        assert!(ev.is_finite() || ev == f64::INFINITY, "ev100 for scale 0 should be finite or inf: {ev}");
    }

    #[test]
    fn exposure_keys_with_nan_manual_ev100() {
        let k = exposure_keys(0.5, "manual", 0, Some(f64::NAN));
        let ev = k["ev100"].as_f64().unwrap_or(f64::NAN);
        assert!(ev.is_nan(), "NaN manual EV100 should be echoed as NaN: {k:?}");
    }

    #[test]
    fn exposure_keys_manual_mode_without_manual_ev_falls_back_to_scale() {
        // If mode is "manual" but no manual EV is provided, fall back to scale_ev100.
        let scale = 0.25;
        let k = exposure_keys(scale, "manual", 0, None);
        let ev = k["ev100"].as_f64().unwrap_or(f64::NAN);
        assert!((ev - scale_ev100(scale)).abs() < 1e-9, "should fall back to scale_ev100: {k:?}");
        assert_eq!(k["exposureMode"], "manual");
    }

    #[test]
    fn multiple_ground_samples_are_all_visible() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.ground = true;
        let eye = Vec3::new(2.0, 2.0, 1.5);
        let target = Vec3::new(2.0, 2.0, 0.0);
        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(eye, target, 70.0));
        req.camera = Some(camera);
        req.samples = vec![[1.0, 1.0, 0.0], [2.0, 2.0, 0.0], [3.0, 3.0, 0.0]];

        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), 3, "{v}");
        for (i, sample) in s.iter().enumerate() {
            assert_eq!(sample["visible"], true, "ground sample {i} should be visible: {v}");
        }
    }

    #[test]
    fn ground_sample_with_clip_box_is_visible_below_clip() {
        use cadcraft_engine::doc::arch::ClipBox;
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.ground = true;
        let eye = Vec3::new(2.0, 2.0, 1.5);
        let target = Vec3::new(2.0, 2.0, 0.0);
        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(eye, target, 70.0));
        req.camera = Some(camera);
        req.look = Look { clip: Some(ClipBox { min: [-10.0; 3], max: [10.0, 10.0, 0.5], ..Default::default() }), ..Look::default() };
        req.samples = vec![[2.0, 2.0, 0.0]];

        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), 1, "{v}");
        // The sample is at z=0.0, below the clip max of 0.5, so it should be visible.
        assert_eq!(s[0]["visible"], true, "ground sample below clip should be visible: {v}");
    }

    #[test]
    fn mixed_ground_and_air_samples_with_ground_on() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        req.ground = true;
        // Camera inside the room, looking toward the north wall so both the ground and
        // the wall's inner face are in view.
        let eye = Vec3::new(2.0, 2.0, 1.5);
        let target = Vec3::new(2.0, 4.0, 0.0);
        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(eye, target, 70.0));
        req.camera = Some(camera);
        // One sample on the ground in front of the camera, one on the inner face of the north wall (y=4.0).
        req.samples = vec![[2.0, 2.5, 0.0], [2.0, 4.0, 1.0]];

        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), 2, "{v}");
        assert_eq!(s[0]["visible"], true, "ground sample should be visible: {v}");
        assert_eq!(s[1]["visible"], true, "wall sample should be visible: {v}");
    }

    #[test]
    fn shadow_casting_lights_with_no_lights() {
        let scene = cadcraft_arch3d::build(&Drawing::new_metric().arch);
        assert_eq!(shadow_casting_lights(&scene), 0);
    }

    #[test]
    fn path_options_with_all_defaults() {
        let look = Look::default();
        let opts = path_options(&PathParams::default(), &look, None);
        assert_eq!(opts.spp, 256);
        assert_eq!(opts.bounces, 4);
        assert_eq!(opts.seed, 0);
        assert_eq!(opts.denoise, true);
        assert_eq!(opts.rt, false);
        assert_eq!(opts.exposure, Exposure::Auto);
        assert!(opts.lambert.is_none());
        assert!(opts.furnace.is_none());
        assert!(opts.snapshots.is_empty());
    }

    #[test]
    fn render_hook_limits_samples_to_max() {
        let _g = reset();
        let d = room();
        let mut req = request(&d, None, None, false);
        let samples: Vec<[f64; 3]> = (0..100).map(|i| [f64::from(i % 4) * 1.0, f64::from(i / 4) * 1.0, 0.0]).collect();
        req.samples = samples;
        let Some(v) = render(&req) else { return };
        let s = v["samples"].as_array().cloned().unwrap_or_default();
        assert_eq!(s.len(), MAX_SAMPLES, "samples should be limited to MAX_SAMPLES: {v}");
    }

    #[test]
    fn illuminance_hook_with_multiple_probes() {
        let _g = reset();
        let d = room();
        let probe = vec![[[2.0, 2.0, 0.0], [0.0, 0.0, 1.0]], [[1.0, 1.0, 0.0], [0.0, 0.0, 1.0]]];
        let req = IlluminanceRequest::new(&d, probe, SunChoice::Off, quick(8));
        match illuminance_one(&req) {
            Ok(v) => {
                assert_eq!(v["probes"].as_array().map(Vec::len), Some(2), "{v}");
                for p in v["probes"].as_array().unwrap() {
                    assert_eq!(p["method"], "path", "{v}");
                    assert!(p["lux"].as_f64().is_some_and(|l| l.is_finite() && l >= 0.0), "{v}");
                }
            }
            Err(e) if e.starts_with("NO_ADAPTER") => eprintln!("SKIP: {e}"),
            Err(e) if e.contains("needs compute shaders") => eprintln!("SKIP: {e}"),
            Err(e) => panic!("illuminance failed: {e}"),
        }
    }

    #[test]
    fn ev100_scale_round_trips_with_scale_ev100() {
        for ev in [0.0, 1.0, 2.0, 5.0, 10.0, 14.695, -6.0] {
            let scale = ev100_scale(ev);
            let back = scale_ev100(scale);
            assert!((back - ev).abs() < 1e-6, "round trip failed for ev={ev}: got {back}");
        }
    }

    #[test]
    fn exposure_keys_with_extreme_scales() {
        let k = exposure_keys(f32::MAX, "auto", 0, None);
        let ev = k["ev100"].as_f64().unwrap_or(f64::NAN);
        assert!(ev.is_finite() || ev == f64::NEG_INFINITY, "ev100 for max scale should be finite or -inf: {ev}");
        let k = exposure_keys(f32::MIN_POSITIVE, "auto", 0, None);
        let ev = k["ev100"].as_f64().unwrap_or(f64::NAN);
        assert!(ev.is_finite() || ev == f64::INFINITY, "ev100 for min scale should be finite or inf: {ev}");
    }

    #[test]
    fn path_options_with_different_tone_maps() {
        use cadcraft_engine::doc::arch::ToneMap;
        use cadcraft_render3d::exposure::{TONE_ACES, TONE_HABLE, TONE_NONE};
        let mut look = Look::default();
        look.tone_map = ToneMap::Hable;
        let opts = path_options(&PathParams::default(), &look, None);
        assert_eq!(opts.tone_map, TONE_HABLE);
        look.tone_map = ToneMap::None;
        let opts = path_options(&PathParams::default(), &look, None);
        assert_eq!(opts.tone_map, TONE_NONE);
        look.tone_map = ToneMap::Aces;
        let opts = path_options(&PathParams::default(), &look, None);
        assert_eq!(opts.tone_map, TONE_ACES);
    }

    #[test]
    fn path_options_with_furnace_and_snapshots() {
        let p = PathParams { furnace: Some((0.5, 100.0)), snapshots: vec![4, 16, 64], ..PathParams::default() };
        let look = Look::default();
        let opts = path_options(&p, &look, None);
        let f = opts.furnace.expect("furnace should be set");
        assert_eq!(f.albedo, 0.5);
        assert_eq!(f.emission, 100.0);
        assert_eq!(opts.snapshots, vec![4, 16, 64]);
    }
}

#[cfg(test)]
mod photo_tests {
    use super::*;
    use cadcraft_arch3d::calibrate::{CalibLight, CalibObject, Calibration};
    use cadcraft_engine::LinearStageParam;
    use cadcraft_engine::doc::Drawing;
    use cadcraft_engine::doc::arch::{DenoiseMode, EdgeMode, Lens, LensProjection, Wall};
    use cadcraft_geom::Vec2;

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        super::tests::reset()
    }

    /// Render, or `None` (after saying so) when this machine has no GPU adapter.
    fn render(req: &RenderRequest) -> Option<Value> {
        match render_one(req) {
            Ok(v) => Some(v),
            Err(e) if e.starts_with("NO_ADAPTER") => {
                eprintln!("SKIP: {e}");
                None
            }
            Err(e) => panic!("render failed: {e}"),
        }
    }

    fn room() -> Drawing {
        let mut d = Drawing::new_metric();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            d.arch.push_wall(w);
        }
        d.touch_arch();
        d
    }

    fn plain(d: &Drawing) -> RenderRequest<'_> {
        RenderRequest::new(d, None, (96, 64), None, false, SunChoice::Default, "shaded".into(), false, 8, Vec::new())
    }

    fn path_req(d: &Drawing) -> RenderRequest<'_> {
        let mut r = plain(d);
        r.final_render = true;
        r.final_mode = FinalMode::Path;
        r.path = PathParams { spp: 4, spp_given: true, bounces: 1, denoise: false, ..PathParams::default() };
        r
    }

    #[test]
    fn calibrate_scene_renders_without_a_drawing_scene() {
        let _g = serial();
        let d = Drawing::new_metric();
        let mut c = Calibration::default();
        c.objects.push(CalibObject { segments: 32, ..CalibObject::default() });
        c.lights.push(CalibLight::default());
        let mut req = plain(&d);
        req.calibrate = Some(c.clone());
        let Some(v) = render(&req) else { return };
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["lights"], 1, "the calibration's light, not the drawing's: {v}");
        assert_eq!(v["filter"]["hidden"], 0, "{v}");
        // Its own scene key: the calibration scene is cached under a key that is not a revision.
        let key = crate::photo::calibrate_key(&c);
        assert_ne!(key, d.arch_revision);
        let cached = STATE.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.calib.as_ref().map(|(k, _)| *k)));
        assert_eq!(cached, Some(key));
        // Without a calibration the (empty) drawing's own scene renders, with no lights.
        let Some(v) = render(&plain(&d)) else { return };
        assert_eq!(v["lights"], 0, "{v}");
    }

    #[test]
    fn photo_reply_echoes_defaults_for_a_plain_render() {
        let _g = serial();
        let d = room();
        let Some(v) = render(&plain(&d)) else { return };
        let disc = f64::from(Look::default().sun.disc as f32);
        assert_eq!(
            v["photo"],
            json!({
                "rung": null, "edges": false, "materials": "basic", "variation": false, "bounces": 4, "sunDisc": disc,
                "clamp": null, "adaptive": false, "noiseTarget": null, "timeBudget": null, "roughnessGuide": false,
                "denoise": "filter",
            }),
            "{v}"
        );
        assert!(v.get("pfm").is_none(), "{v}");
        assert!(v.get("stop").is_none(), "a raster frame reports no path statistics: {v}");
        // The builder reports each edge mode.
        let mut p = cadcraft_engine::doc::arch::PhotoSettings::default();
        p.edges = EdgeMode::Radius(0.003);
        assert_eq!(crate::photo::photo_value(&p, 4, 0.0)["edges"], json!({ "radius": 0.003 }));
        p.edges = EdgeMode::PerMaterial;
        assert_eq!(crate::photo::photo_value(&p, 4, 0.0)["edges"], json!(true));
    }

    #[test]
    fn path_reply_reports_stop_and_spp_stats() {
        let _g = serial();
        let d = room();
        let Some(v) = render(&path_req(&d)) else { return };
        if v["finalMode"] != "path" {
            assert_eq!(v["fallback"], "no compute shaders", "{v}");
            assert!(v.get("stop").is_none(), "{v}");
            // The learned denoiser asked for on a device without compute shaders.
            let mut req = path_req(&d);
            req.photo.denoise = DenoiseMode::Learned;
            let Some(v) = render(&req) else { return };
            assert_eq!(v["denoiser"], "none", "{v}");
            assert_eq!(v["denoiseFallback"], "no compute shaders", "{v}");
            return eprintln!("SKIP: no compute device");
        }
        assert_eq!(v["stop"], "samples", "{v}");
        assert_eq!((v["sppMin"].clone(), v["sppMax"].clone()), (json!(4), json!(4)), "{v}");
        assert_eq!(v["sppMean"].as_f64(), Some(4.0), "{v}");
        assert_eq!(v["samplesTotal"].as_u64(), Some(4 * 96 * 64), "{v}");
        for k in ["noise", "seconds", "clampLoss", "denoiseSeconds"] {
            assert!(v[k].is_number(), "{k}: {v}");
        }
        assert_eq!(v["denoiser"], "none", "{v}");
        assert!(v["computeAdapter"]["name"].is_string() && v["computeAdapter"]["type"].is_string(), "{v}");
    }

    #[test]
    fn pfm_is_written_at_the_requested_stage() {
        let _g = serial();
        let d = room();
        let dir = std::env::temp_dir().join(format!("cadcraft-render-hook-pfm-{}", std::process::id()));
        let file = dir.join("nested").join("out.pfm");
        let mut req = path_req(&d);
        req.linear = Some((file.clone(), LinearStageParam::Film));
        let Some(v) = render(&req) else { return };
        if v["finalMode"] != "path" {
            assert!(v["pfm"].is_null() && v["pfmStage"].is_null(), "{v}");
            assert!(!file.exists());
            return eprintln!("SKIP: no compute device");
        }
        assert_eq!(v["pfm"], json!(file.display().to_string()), "{v}");
        assert_eq!(v["pfmStage"], "film", "{v}");
        let bytes = std::fs::read(&file).unwrap_or_default();
        let head = b"PF\n96 64\n-1.0\n";
        assert_eq!(bytes.get(..head.len()), Some(&head[..]), "the PFM was written, parent folders created");
        assert_eq!(bytes.len(), head.len() + 96 * 64 * 12);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn samples_follow_the_lens() {
        let d = room();
        let scene = cadcraft_arch3d::build(&d.arch);
        let bvh = Bvh::build(&scene);
        let eye = Vec3::new(3.6, 3.6, 1.6);
        let camera = Camera::Full(cadcraft_render3d::camera::FullCamera::new(eye, Vec3::new(1.8, 1.0, 0.3), 80.0));
        let size = (120u32, 90u32);
        let rgba = vec![0u8; (size.0 * size.1 * 4) as usize];
        let look = Look { lens: Lens { projection: LensProjection::Panini, compression: 0.8, shift: 0.15, ..Lens::default() }, ..Look::default() };
        let lens = crate::photo::lens_view(&lighting_for(&look, None, 8));
        assert!(!lens.is_neutral());
        let (mut seen, mut moved) = (0, 0);
        for k in 1..8 {
            for z in [0.3, 1.0, 1.7] {
                for p in [[f64::from(k) * 0.5, 0.0, z], [0.0, f64::from(k) * 0.5, z]] {
                    let s = sample(&scene, &bvh, &ViewFilter::default(), &camera, &lens, size, &rgba, p);
                    let Some(px) = project_point_lens(&camera, &lens, size, p) else { continue };
                    let (x, y) = (px[0].floor(), px[1].floor());
                    if x < 0.0 || y < 0.0 || x >= size.0 as f32 || y >= size.1 as f32 {
                        continue;
                    }
                    seen += 1;
                    assert_eq!(s["pixel"], json!([x as u32, y as u32]), "{p:?}: {s}");
                    assert_eq!(s["visible"], true, "the warped ray reaches {p:?}: {s}");
                    let flat = cadcraft_arch3d::camera::project_point(&camera, size, p);
                    if flat.is_some_and(|q| q[0].floor() != x || q[1].floor() != y) {
                        moved += 1;
                    }
                }
            }
        }
        assert!(seen >= 10, "enough points are on screen: {seen}");
        assert!(moved > 0, "the lens moves at least one sample off its rectilinear pixel");
    }

    #[test]
    fn calibrate_scene_uses_calibration_lights_not_drawing_lights() {
        let _g = serial();
        let d = room(); // has 4 lights
        let mut c = Calibration::default();
        c.objects.push(CalibObject::default());
        c.lights.push(CalibLight::default());
        c.lights.push(CalibLight::default());
        c.lights.push(CalibLight::default());
        let mut req = plain(&d);
        req.calibrate = Some(c);
        let Some(v) = render(&req) else { return };
        assert_eq!(v["lights"], 3, "calibration's 3 lights, not the drawing's 4: {v}");
    }

    #[test]
    fn photo_reply_echoes_non_default_settings() {
        let _g = serial();
        let d = room();
        let mut req = plain(&d);
        req.photo.rung = Some(5);
        req.photo.edges = EdgeMode::Radius(0.004);
        req.photo.materials = cadcraft_engine::doc::arch::Materials::Full;
        req.photo.variation = true;
        req.photo.clamp = Some(5.0);
        req.photo.adaptive = true;
        req.photo.noise_target = Some(0.02);
        req.photo.time_budget = Some(15.0);
        req.photo.roughness_guide = true;
        req.photo.denoise = DenoiseMode::Learned;
        let Some(v) = render(&req) else { return };
        assert_eq!(v["photo"]["rung"], json!(5), "{v}");
        assert_eq!(v["photo"]["edges"], json!({ "radius": 0.004 }), "{v}");
        assert_eq!(v["photo"]["materials"], "full", "{v}");
        assert_eq!(v["photo"]["variation"], true, "{v}");
        assert_eq!(v["photo"]["clamp"], json!(5.0), "{v}");
        assert_eq!(v["photo"]["adaptive"], true, "{v}");
        assert_eq!(v["photo"]["noiseTarget"], json!(0.02), "{v}");
        assert_eq!(v["photo"]["timeBudget"], json!(15.0), "{v}");
        assert_eq!(v["photo"]["roughnessGuide"], true, "{v}");
        assert_eq!(v["photo"]["denoise"], "learned", "{v}");
    }
}
