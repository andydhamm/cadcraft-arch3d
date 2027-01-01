//! `render`: a 3D still of the drawing (phase 10) through the renderer the app installs with
//! [`set_render_hooks`] (the CLI and the desktop app; the engine has no GPU). One renderer lives
//! for the whole session, so its mesh upload and shadow maps are reused from one `render` to the
//! next: a call that only moves the camera builds no shadow map. `sunstudy` uses the same hook.
//!
//! Filled here: the hook types, [`set_render_hooks`], [`render_hooks`], [`stats`]. The command
//! itself is filled by `p10-cmd-render` (spec stub below).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use cadcraft_arch::site::true_to_drawing;
use cadcraft_arch::sun::{sun_dir, sun_position};
use cadcraft_arch3d::camera::{Camera, FullCamera, Orbit};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{Camera3d, CameraKind, DenoiseMode, Look, PictureSettings, Technique};
use cadcraft_geom::Vec3;
use serde_json::{Value, json};

use crate::cmd::arch::look::{apply_look_params, describe_look, effective_look, effective_sun_dir};
use crate::cmd::arch::pick::parse_camera;
use crate::cmd::arch::render_photo;
use crate::cmd::{CommandSpec, bad};
use crate::{EngineError, Session};

/// The most samples per pixel and light bounces a picture can have.
const MAX_SPP: u64 = 65536;
/// Most samples a render takes from the camera, which may come with a plan of somebody else. A caller can name more.
pub const MAX_CAMERA_SPP: u32 = 4096;
const MAX_BOUNCES: u64 = 32;

/// What lights the still besides the fixtures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SunChoice {
    /// The default light (`render3d::Light::DEFAULT`), no sun shadow.
    Default,
    /// Night: the sun is off.
    Off,
    /// The sun from this direction (toward the sun, drawing coordinates, +Z up), with its shadow.
    Dir([f64; 3]),
}

/// One `render` (or one `sunstudy` still).
#[derive(Clone, Debug)]
pub struct RenderRequest<'a> {
    pub drawing: &'a Drawing,
    /// `None`: the active saved camera, else the orbit fitted to the scene.
    pub camera: Option<Camera>,
    /// Lights to apply only for this render; `None` = no override.
    pub light_set: Option<String>,
    /// Pixels, each side 1..=8192.
    pub size: (u32, u32),
    /// Where to write the PNG; `None` renders without writing (the reply still reports).
    pub out: Option<PathBuf>,
    /// Finalize Render instead of the interactive view.
    pub final_render: bool,
    pub sun: SunChoice,
    /// One of [`STYLE_NAMES`].
    pub style: String,
    /// The dark ink and the paper of the `duotone` style, sRGB; `None` = the renderer's own two.
    pub inks: Option<[[u8; 3]; 2]>,
    /// Draw the ground plane.
    pub ground: bool,
    /// Lights shadowed at most in the interactive view (Finalize shadows every light).
    pub budget: usize,
    /// World points whose pixel and colour the reply reports (at most 64).
    pub samples: Vec<[f64; 3]>,
    /// Which Finalize Render `final_render` runs (phase 11).
    pub final_mode: FinalMode,
    /// The path tracer's settings (phase 11; used when `final_mode` is `Path`).
    pub path: PathParams,
    /// The effective render look (phase 19); the default look for callers that do not set one.
    pub look: Look,
    /// An explicit toward-sun direction (drawing space) from the look; `None` = see `sun`.
    pub sun_dir: Option<[f64; 3]>,
    /// The render's own `sun: false`: sun and sky both off, whatever the look says.
    pub legacy_night: bool,
    /// The calibration albedo (`render {albedo}`): every surface reads as plain Lambert with it.
    pub albedo: Option<f64>,
    /// A floor overview (phase 19): `(level index, lower levels shown)`; `None` = every level.
    pub overview: Option<(u32, bool)>,
    /// The photoreal settings (phase 22); the defaults for callers that do not set them.
    pub photo: cadcraft_doc::arch::photo::PhotoSettings,
    /// A linear image to write (`pfm` path and which stage).
    pub linear: Option<(PathBuf, LinearStageParam)>,
    /// A calibration scene that replaces the drawing's.
    pub calibrate: Option<cadcraft_arch3d::calibrate::Calibration>,
    /// Which remodel stage to draw: the house as built, or as it will be (the default).
    pub stage: cadcraft_arch::stage::Stage,
}

/// Which stage of the pipeline a `pfm` file holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinearStageParam {
    /// Radiance in nits, after the denoiser.
    #[default]
    Radiance,
    /// Display linear: after exposure and film, before the tone curve.
    Film,
}

/// Which Finalize Render a request runs (phase 11): the phase-10 shadow-mapped still, or the path
/// tracer. `Path` is the default (`final: true`); `Raster` stays available as `final: "raster"`,
/// and a device without compute shaders always gets `Raster`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinalMode {
    Raster,
    #[default]
    Path,
}

/// The path tracer's settings in a request (phase 11): samples per pixel (1..=65536, default
/// 256), full bounces before Russian roulette (0..=32, default 4; 0 = direct light only), the
/// seed (default 0), the denoiser (default on), hardware ray queries (default off), the furnace
/// test `(albedo, emission)` and the sample counts to keep images at (`snapshots`, at most 8,
/// ascending, each <= spp).
#[derive(Clone, Debug, PartialEq)]
pub struct PathParams {
    pub spp: u32,
    pub bounces: u32,
    pub seed: u32,
    pub denoise: bool,
    pub rt: bool,
    pub exposure: Option<f64>,
    pub furnace: Option<(f64, f64)>,
    pub snapshots: Vec<u32>,
    /// Whether the request named spp; false in `Default`.
    pub spp_given: bool,
}

impl Default for PathParams {
    fn default() -> Self {
        PathParams { spp: 256, bounces: 4, seed: 0, denoise: true, rt: false, exposure: None, furnace: None, snapshots: Vec::new(), spp_given: false }
    }
}

/// One path-traced `illuminance` (phase 11): irradiance at each `(point, unit normal)` of the
/// drawing's 3D scene, with `path`'s spp, bounces and seed.
#[derive(Clone, Debug)]
pub struct IlluminanceRequest<'a> {
    pub drawing: &'a Drawing,
    pub probes: Vec<[[f64; 3]; 2]>,
    /// Night (`SunChoice::Off`), the default light, or a sun direction.
    pub sun: SunChoice,
    pub path: PathParams,
    /// The look the light is measured under (phase 19): sun intensity and cast shadows, sky on or off.
    pub look: Look,
    /// An explicit toward-sun direction (drawing space) from the look; `None` = see `sun`.
    pub sun_dir: Option<[f64; 3]>,
    /// Threads for the probes method (phase 41); 0 asks for as many as the machine has, up to 8.
    pub threads: usize,
}

impl<'a> IlluminanceRequest<'a> {
    /// Build a request. Each probe is a `(point, normal)` pair.
    pub fn new(drawing: &'a Drawing, probes: Vec<[[f64; 3]; 2]>, sun: SunChoice, path: PathParams) -> Self {
        Self { drawing, probes, sun, path, look: Look::default(), sun_dir: None, threads: 0 }
    }

    /// The same request with a look and its explicit sun direction (phase 19).
    pub fn with_look(mut self, look: Look, sun_dir: Option<[f64; 3]>) -> Self {
        self.look = look;
        self.sun_dir = sun_dir;
        self
    }

    /// The same request with threads for the probes method.
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }

    /// The look and sun direction the renderer lights with: `Dir(d)` is the direction when none is
    /// explicit, `Off` is night (sun and sky off), `Default` leaves the look as it is.
    pub fn resolved_sun(&self) -> (Look, Option<[f64; 3]>) {
        let mut look = self.look.clone();
        let mut dir = self.sun_dir;
        match self.sun {
            SunChoice::Dir(d) if dir.is_none() => dir = Some(d),
            SunChoice::Off => {
                look.sun.on = false;
                look.sky.on = false;
            }
            _ => {}
        }
        (look, dir)
    }
}

impl<'a> RenderRequest<'a> {
    /// Build a request. All fields are supplied so every caller (`render`,
    /// `sunstudy`) can set each aspect. The literal below is in the struct's
    /// own declaring file, so it is exempt from the shared-struct literal rule.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        drawing: &'a Drawing,
        camera: Option<Camera>,
        size: (u32, u32),
        out: Option<PathBuf>,
        final_render: bool,
        sun: SunChoice,
        style: String,
        ground: bool,
        budget: usize,
        samples: Vec<[f64; 3]>,
    ) -> Self {
        Self {
            drawing,
            camera,
            light_set: None,
            size,
            out,
            final_render,
            sun,
            style,
            inks: None,
            ground,
            budget,
            samples,
            final_mode: FinalMode::default(),
            path: PathParams::default(),
            look: Look::default(),
            sun_dir: None,
            legacy_night: matches!(sun, SunChoice::Off),
            albedo: None,
            overview: None,
            photo: cadcraft_doc::arch::photo::PhotoSettings::default(),
            linear: None,
            calibrate: None,
            stage: cadcraft_arch::stage::Stage::After,
        }
    }

    /// The same request drawing `stage` of a remodel.
    pub fn with_stage(mut self, stage: cadcraft_arch::stage::Stage) -> Self {
        self.stage = stage;
        self
    }

    /// The same request as a floor overview of `level` (with the levels below when
    /// `lower_levels`), or the whole house for `None` (phase 19).
    pub fn with_overview(mut self, overview: Option<(u32, bool)>) -> Self {
        self.overview = overview;
        self
    }

    /// The same request with the Lambert calibration albedo (0 < a < 1).
    pub fn with_albedo(mut self, albedo: Option<f64>) -> Self {
        self.albedo = albedo;
        self
    }

    /// The same request with a render look and its explicit sun direction (phase 19).
    pub fn with_look(mut self, look: Look, sun_dir: Option<[f64; 3]>) -> Self {
        self.look = look;
        self.sun_dir = sun_dir;
        self
    }

    /// The look and sun direction the renderer lights with: `sun` and `sun_dir` keep their older
    /// meaning (`Dir(d)` is the direction, `Off` is night: sun off, and the sky too when
    /// `legacy_night`), so `sunstudy` and other older callers behave as before.
    pub fn resolved_sun(&self) -> (Look, Option<[f64; 3]>) {
        let mut look = self.look.clone();
        self.drawing.arch.suit_missing_sky(&mut look);
        let mut dir = self.sun_dir;
        match self.sun {
            SunChoice::Dir(d) if dir.is_none() => dir = Some(d),
            SunChoice::Off => {
                look.sun.on = false;
                if self.legacy_night {
                    look.sky.on = false;
                }
            }
            _ => {}
        }
        (look, dir)
    }

    /// The same request with an override light set for this render only.
    pub fn with_light_set(mut self, name: Option<String>) -> Self {
        self.light_set = name;
        self
    }

    /// The same request with a Finalize mode and path-tracer settings (phase 11).
    pub fn with_final(mut self, final_mode: FinalMode, path: PathParams) -> Self {
        self.final_mode = final_mode;
        self.path = path;
        self
    }
}

/// What a session's renderer has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub shadow_maps_built: u64,
    pub final_renders: u64,
    /// Path-traced stills started (phase 11): a camera move never starts one.
    pub path_traces: u64,
}

/// The app's renderer: `render` returns the reply JSON of one still (see `p10-cli-render-hook`
/// for its keys) or an error message; `stats` reports the counters.
pub struct RenderHooks {
    pub render: fn(&RenderRequest) -> Result<Value, String>,
    pub stats: fn() -> RenderStats,
    /// Path-traced illuminance (phase 11): the reply JSON (`p11-cli-render-path`) or an error;
    /// `None` = `illuminance {"method":"path"}` is refused.
    pub illuminance: Option<fn(&IlluminanceRequest) -> Result<Value, String>>,
    /// Irradiance probes (phase 41): the reply JSON (the whole light at the point, plus the
    /// seconds and the ray/probe/room counts); `None` = `illuminance {"method":"probes"}` is refused.
    pub probes: Option<fn(&IlluminanceRequest) -> Result<Value, String>>,
    /// The learned denoiser's weights and whether it can run (phase 22): `{models, available,
    /// reason}`; `None` = `denoiser.info` says no renderer is installed.
    pub denoiser_info: Option<fn() -> Result<Value, String>>,
}

impl RenderHooks {
    /// The renderer's two entry points.
    pub fn new(render: fn(&RenderRequest) -> Result<Value, String>, stats: fn() -> RenderStats) -> Self {
        Self { render, stats, illuminance: None, probes: None, denoiser_info: None }
    }

    /// The same hooks with the report behind `denoiser.info` (phase 22).
    pub fn with_denoiser_info(mut self, f: fn() -> Result<Value, String>) -> Self {
        self.denoiser_info = Some(f);
        self
    }

    /// The same hooks with a path-traced illuminance (phase 11).
    pub fn with_illuminance(mut self, f: fn(&IlluminanceRequest) -> Result<Value, String>) -> Self {
        self.illuminance = Some(f);
        self
    }

    /// The same hooks with an irradiance-probes illuminance (phase 41).
    pub fn with_probes(mut self, f: fn(&IlluminanceRequest) -> Result<Value, String>) -> Self {
        self.probes = Some(f);
        self
    }
}

/// What a picture in the making reports ([`PictureFn`]).
#[derive(Clone, Copy, Debug)]
pub enum PictureStep<'p> {
    /// How much is done, 0..1.
    Progress(f32),
    /// Samples per pixel that are done, and how many there will be.
    Samples(u32, u32),
    /// The picture so far, and at the end the finished one: width, height, sRGB pixels (RGBA).
    Image(u32, u32, &'p [u8]),
}

/// Why there is no picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PictureError {
    /// No graphics card here can trace light in a useful time.
    NoCard,
    /// The watcher said stop.
    Cancelled,
    Failed(String),
}

/// Renders a request as `render` does, on the caller's thread, and reports to the watcher, which returns whether to
/// go on. The app gives it to the window.
pub type PictureFn = fn(&RenderRequest, &mut dyn FnMut(PictureStep) -> bool) -> Result<(), PictureError>;

/// The request of `render` with `params`, for a [`PictureFn`].
pub fn picture_request<'a>(doc: &'a Drawing, params: &Value) -> Result<RenderRequest<'a>, EngineError> {
    build_request(doc, params)
}

static HOOKS: OnceLock<RenderHooks> = OnceLock::new();

/// Install the app's renderer (the first call wins).
pub fn set_render_hooks(h: RenderHooks) {
    let _ = HOOKS.set(h);
}

/// The installed renderer, if any.
pub fn render_hooks() -> Option<&'static RenderHooks> {
    HOOKS.get()
}

/// The installed renderer's counters (zeros without one): `build3d` reports them.
pub fn stats() -> RenderStats {
    HOOKS.get().map(|h| (h.stats)()).unwrap_or_default()
}

fn parse_size(v: Option<&Value>) -> Result<(u32, u32), EngineError> {
    size_param("render", v)
}

/// `size` of the command `cmd`: [w,h], each side 1..=8192.
fn size_param(cmd: &str, v: Option<&Value>) -> Result<(u32, u32), EngineError> {
    const MAX: u64 = 8192;
    match v {
        None => Ok((1200, 800)),
        Some(Value::Array(arr)) => {
            if arr.len() != 2 {
                return Err(bad(cmd, "`size` must be [w,h]"));
            }
            let dim = |idx: usize| -> Result<u32, EngineError> {
                arr.get(idx)
                    .and_then(Value::as_u64)
                    .and_then(|n| (1..=MAX).contains(&n).then_some(n as u32))
                    .ok_or_else(|| bad(cmd, format!("`size[{}]` must be a whole number in 1..={MAX}", idx)))
            };
            Ok((dim(0)?, dim(1)?))
        }
        _ => Err(bad(cmd, "`size` must be [w,h]")),
    }
}

/// A whole number in `lo..=hi`; `def` when absent.
fn whole(cmd: &str, v: &Value, key: &str, lo: u64, hi: u64, def: u64) -> Result<u64, EngineError> {
    match v.get(key) {
        None => Ok(def),
        Some(val) => val.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| bad(cmd, format!("`{key}` must be a whole number in {lo}..={hi}"))),
    }
}

/// The keys of a camera's [`PictureSettings`], named as `render` names them.
pub(super) const PICTURE_KEYS: [&str; 4] = ["size", "spp", "bounces", "denoise"];

/// Put the picture settings `params` gives into `picture`; null takes one away. Whether there were any.
pub(super) fn apply_picture_params(cmd: &str, params: &Value, picture: &mut PictureSettings) -> Result<bool, EngineError> {
    for key in PICTURE_KEYS {
        let given = params.get(key).map(|v| (!v.is_null()).then_some(v));
        match (key, given) {
            (_, None) => {}
            ("size", Some(v)) => picture.size = v.map(|v| size_param(cmd, Some(v))).transpose()?.map(|(w, h)| [w, h]),
            ("spp", Some(v)) => picture.spp = v.map(|_| whole(cmd, params, key, 1, MAX_SPP, 0)).transpose()?.map(|n| n as u32),
            ("bounces", Some(v)) => picture.bounces = v.map(|_| whole(cmd, params, key, 0, MAX_BOUNCES, 0)).transpose()?.map(|n| n as u32),
            (_, Some(v)) => picture.denoise = v.map(|v| render_photo::parse_denoise(cmd, v)).transpose()?,
        }
    }
    Ok(PICTURE_KEYS.iter().any(|k| params.get(*k).is_some()))
}

/// Put a camera's picture settings into `out`, under the names `render` has for them.
pub(super) fn picture_json(picture: &PictureSettings, out: &mut serde_json::Map<String, Value>) {
    let denoise = picture.denoise.map(|d| match d {
        DenoiseMode::None => json!(false),
        DenoiseMode::Filter => json!("filter"),
        DenoiseMode::Learned => json!("learned"),
    });
    for (key, v) in [("size", json!(picture.size)), ("spp", json!(picture.spp)), ("bounces", json!(picture.bounces)), ("denoise", json!(denoise))] {
        if !v.is_null() {
            out.insert(key.into(), v);
        }
    }
}

/// `params` with the camera's picture settings where the request names none itself, and whether they ask for the path
/// tracer. A step of the realism ladder has samples of its own, so only the size counts beside it.
fn with_camera_picture(params: &Value, saved: Option<&Camera3d>) -> (Value, bool) {
    let (mut out, mut set) = (params.as_object().cloned().unwrap_or_default(), serde_json::Map::new());
    let Some(camera) = saved else { return (Value::Object(out), false) };
    let picture = PictureSettings { spp: camera.picture.spp.map(|n| n.min(MAX_CAMERA_SPP)), ..camera.picture.clone() };
    picture_json(&picture, &mut set);
    let rung = out.contains_key("rung");
    let named = ["final", "style", "technique", "rung"].iter().any(|k| out.contains_key(*k));
    for (key, v) in set {
        if !(rung && key != "size") {
            out.entry(key).or_insert(v);
        }
    }
    (Value::Object(out), camera.picture.is_traced() && !named)
}

fn parse_samples(v: Option<&Value>) -> Result<Vec<[f64; 3]>, EngineError> {
    match v {
        None => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            if arr.len() > 64 {
                return Err(bad("render", "`samplePoints` must have at most 64 points"));
            }
            let mut out = Vec::with_capacity(arr.len());
            for (i, p) in arr.iter().enumerate() {
                let inner = p.as_array().ok_or_else(|| bad("render", format!("`samplePoints[{}]` must be [x,y,z]", i)))?;
                if inner.len() != 3 {
                    return Err(bad("render", format!("`samplePoints[{}]` must be [x,y,z]", i)));
                }
                let f = |idx: usize| -> Result<f64, EngineError> {
                    inner
                        .get(idx)
                        .and_then(Value::as_f64)
                        .filter(|x| x.is_finite())
                        .ok_or_else(|| bad("render", format!("`samplePoints[{}][{}]` must be a finite number", i, idx)))
                };
                out.push([f(0)?, f(1)?, f(2)?]);
            }
            Ok(out)
        }
        _ => Err(bad("render", "`samplePoints` must be an array of [x,y,z] points")),
    }
}

/// `final`: absent or false = the interactive view; true = the default Finalize
/// ([`FinalMode::default`]); "raster" or "path" = that Finalize.
fn parse_final(v: Option<&Value>) -> Result<(bool, FinalMode), EngineError> {
    match v {
        None | Some(Value::Bool(false)) => Ok((false, FinalMode::default())),
        Some(Value::Bool(true)) => Ok((true, FinalMode::default())),
        Some(Value::String(s)) if s == "raster" => Ok((true, FinalMode::Raster)),
        Some(Value::String(s)) if s == "path" => Ok((true, FinalMode::Path)),
        _ => Err(bad("render", "`final` must be true, false, \"raster\" or \"path\"")),
    }
}

/// The styles a `render` can ask for, for its error message.
const STYLE_NAMES: &str = "shaded, shaded-edges, hidden-line, glass-house, clay, technical, line-drawing, vector, watercolor, duotone";

/// The styles that are drawn as if by hand. The path tracer shows materials and light and draws none.
const DRAWING_STYLES: [&str; 4] = ["line-drawing", "vector", "watercolor", "duotone"];

/// `style`: one of [`STYLE_NAMES`]; absent is shaded.
fn parse_style(v: Option<&Value>) -> Result<String, EngineError> {
    match v {
        None => Ok("shaded".to_string()),
        Some(v) => v
            .as_str()
            .filter(|s| STYLE_NAMES.split(", ").any(|name| name == *s))
            .map(str::to_string)
            .ok_or_else(|| bad("render", format!("`style` must be one of: {STYLE_NAMES}"))),
    }
}

/// `inks`: the dark ink and the paper of the duotone style, each "#rrggbb"; absent = the renderer's two.
fn parse_inks(v: Option<&Value>, style: &str) -> Result<Option<[[u8; 3]; 2]>, EngineError> {
    let Some(v) = v else { return Ok(None) };
    if style != "duotone" {
        return Err(bad("render", format!("`inks` are for the style duotone, and this render's is {style}")));
    }
    let colours = v.as_array().map(|a| a.iter().map(|c| c.as_str().and_then(super::backdrop::parse_hex)).collect::<Vec<_>>());
    match colours.as_deref() {
        Some([Some(dark), Some(paper)]) if dark == paper => Err(bad("render", "`inks` must be two different colours")),
        Some([Some(dark), Some(paper)]) => Ok(Some([*dark, *paper])),
        _ => Err(bad("render", "`inks` must be two colours, the dark ink and the paper, like [\"#182a4a\",\"#f7efdf\"]")),
    }
}

/// `budget`: lights shadowed in the interactive view, a whole number in 0..=64; absent is 8.
fn parse_budget(v: Option<&Value>) -> Result<usize, EngineError> {
    match v {
        None => Ok(8),
        Some(v) => {
            v.as_u64().filter(|n| (0..=64).contains(n)).map(|n| n as usize).ok_or_else(|| bad("render", "`budget` must be a whole number in 0..=64"))
        }
    }
}

/// The path tracer's settings, read flat from the command params into `PathParams` (phase 11).
/// Absent fields take defaults: `spp` 256, `bounces` 4, `seed` 0, `denoise` true, `rt` false,
/// `snapshots` [], `furnace` absent. `snapshots` is an array of at most 8 whole numbers, each
/// in 1..=`spp` and strictly ascending; `furnace` is `{albedo, emission}` with both required,
/// `0 < albedo < 1` and `0 < emission <= 1000`.
fn parse_path_params(v: &Value) -> Result<PathParams, EngineError> {
    let spp = whole("render", v, "spp", 1, MAX_SPP, 256)?;
    let bounces = whole("render", v, "bounces", 0, MAX_BOUNCES, 4)?;
    let seed = whole("render", v, "seed", 0, 4294967295, 0)?;

    // "filter" and "learned" also run a denoiser; render_photo checks which.
    let denoise = match v.get("denoise") {
        None => true,
        Some(Value::String(s)) if s == "filter" || s == "learned" => true,
        Some(val) => val.as_bool().ok_or_else(|| bad("render", "`denoise` must be a boolean, \"filter\" or \"learned\""))?,
    };
    let rt = match v.get("rt") {
        None => false,
        Some(val) => val.as_bool().ok_or_else(|| bad("render", "`rt` must be true or false"))?,
    };

    let snapshots = match v.get("snapshots") {
        None => Vec::new(),
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| bad("render", "`snapshots` must be an array"))?;
            if arr.len() > 8 {
                return Err(bad("render", "`snapshots` must have at most 8 entries"));
            }
            let mut out = Vec::with_capacity(arr.len());
            let mut prev: u64 = 0;
            for (i, item) in arr.iter().enumerate() {
                let n = item.as_u64().ok_or_else(|| bad("render", format!("`snapshots[{}]` must be a whole number", i)))?;
                if n < 1 || n > spp || n <= prev {
                    return Err(bad("render", format!("`snapshots` must be whole numbers in 1..={spp} and strictly ascending")));
                }
                prev = n;
                out.push(n as u32);
            }
            out
        }
    };

    if v.get("exposure").is_some_and(Value::is_number) {
        return Err(bad("render", "`exposure` is \"auto\" or {ev100}: the factor is `exposureFactor` now"));
    }
    let exposure = v
        .get("exposureFactor")
        .filter(|f| !f.is_null())
        .map(|f| {
            let x = f.as_f64().filter(|v| v.is_finite() && *v > 0.0 && *v <= 1000.0);
            x.ok_or_else(|| bad("render", format!("`exposureFactor` must be above 0 and at most 1000, not {f}")))
        })
        .transpose()?;

    let furnace = match v.get("furnace") {
        None => None,
        Some(val) => {
            let obj = val.as_object().ok_or_else(|| bad("render", "`furnace` must be an object with `albedo` and `emission`"))?;
            let albedo = obj
                .get("albedo")
                .and_then(Value::as_f64)
                .filter(|a| a.is_finite() && *a > 0.0 && *a < 1.0)
                .ok_or_else(|| bad("render", "`albedo` must be a finite number with 0 < albedo < 1"))?;
            let emission = obj
                .get("emission")
                .and_then(Value::as_f64)
                .filter(|e| e.is_finite() && *e > 0.0 && *e <= 1000.0)
                .ok_or_else(|| bad("render", "`emission` must be a finite number with 0 < emission <= 1000"))?;
            Some((albedo, emission))
        }
    };

    Ok(PathParams {
        spp: spp as u32,
        bounces: bounces as u32,
        seed: seed as u32,
        denoise,
        rt,
        exposure,
        furnace,
        snapshots,
        spp_given: v.get("spp").is_some(),
    })
}

pub fn parse_sun(v: Option<&Value>, doc: &Drawing) -> Result<SunChoice, EngineError> {
    match v {
        None => Ok(SunChoice::Default),
        Some(Value::Bool(false)) => Ok(SunChoice::Off),
        Some(Value::String(s)) => {
            if s == "default" {
                Ok(SunChoice::Default)
            } else {
                Err(bad("render", format!("unknown sun value `{s}`")))
            }
        }
        Some(Value::Object(obj)) => {
            let date = obj.get("date").and_then(Value::as_str).ok_or_else(|| bad("render", "sun needs a `date` field"))?;
            let time = obj.get("time").and_then(Value::as_str).ok_or_else(|| bad("render", "sun needs a `time` field"))?;
            let site = doc.arch.site.as_ref().ok_or_else(|| bad("render", "sun needs a site location: run site first"))?;
            let sun = sun_position(site.latitude, date, time).ok_or_else(|| bad("render", "invalid sun date or time"))?;
            let dir = sun_dir(&sun);
            let drawing_dir = true_to_drawing(Some(site), dir);
            Ok(SunChoice::Dir(drawing_dir))
        }
        _ => Err(bad("render", "sun must be false, \"default\" or {date, time}")),
    }
}

/// The level an overview camera shows and whether the levels below are kept; `None` for the
/// other camera kinds.
pub(crate) fn overview_of(c: &Camera3d, arch: &cadcraft_doc::ArchModel) -> Option<(u32, bool)> {
    (c.kind == CameraKind::Overview).then(|| (c.level.unwrap_or_else(|| arch.plan_level.unwrap_or(0)), c.lower_levels.unwrap_or(true)))
}

/// The orbit of a saved orbit or overview camera. An overview camera without a `target` or
/// `distance` is fitted to the plan of its level and the ones below.
pub(crate) fn saved_orbit(c: &Camera3d, arch: &cadcraft_doc::ArchModel) -> Orbit {
    let overview = c.kind == CameraKind::Overview;
    let fov = c.fov_deg.unwrap_or(45.0);
    let azimuth = c.azimuth_deg.unwrap_or(if overview { 30.0 } else { 0.0 });
    let elevation = c.elevation_deg.unwrap_or(if overview { 50.0 } else { 30.0 });
    let mut target = c.target;
    let mut distance = c.distance;
    if overview && (target.is_none() || distance.is_none()) {
        let level = overview_of(c, arch).map_or(0, |(l, _)| l);
        let z = arch.levels.iter().rev().find(|l| l.index == level).map_or(0.0, |l| l.elevation);
        let walls = arch.walls.iter().filter(|w| w.base_level <= level).flat_map(|w| [w.start, w.end]);
        let rooms = arch.rooms.iter().filter(|r| r.level <= level).flat_map(|r| r.polygon.iter().copied());
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in walls.chain(rooms).filter(|p| p.x.is_finite() && p.y.is_finite()) {
            lo = [lo[0].min(p.x), lo[1].min(p.y)];
            hi = [hi[0].max(p.x), hi[1].max(p.y)];
        }
        if lo[0] <= hi[0] && lo[1] <= hi[1] {
            let (dx, dy) = (hi[0] - lo[0], hi[1] - lo[1]);
            let r = 0.5 * (dx * dx + dy * dy).sqrt();
            let s = (fov.clamp(1.0, 179.0).to_radians() / 2.0).sin();
            target.get_or_insert([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, z]);
            distance.get_or_insert((1.1 * r.max(0.5) / s).clamp(1.0, 1_000_000.0));
        }
    }
    let t = target.unwrap_or([0.0; 3]);
    Orbit::new(Vec3::new(t[0], t[1], t[2]), azimuth, elevation, distance.unwrap_or(10.0), fov)
}

pub(crate) fn camera_from_saved(c: &Camera3d, arch: &cadcraft_doc::ArchModel) -> Result<Camera, EngineError> {
    match c.kind {
        CameraKind::Orbit | CameraKind::Overview => Ok(Camera::Orbit(saved_orbit(c, arch))),
        CameraKind::Full => {
            let eye_x = c.eye.as_ref().map_or(0.0, |e| e[0]);
            let eye_y = c.eye.as_ref().map_or(0.0, |e| e[1]);
            let eye = Vec3::new(eye_x, eye_y, c.eye_height.unwrap_or(1.6));
            let target = c.target.unwrap_or([0.0; 3]);
            let fov = c.fov_deg.unwrap_or(45.0);
            let target_vec = Vec3::new(target[0], target[1], target[2]);
            Ok(Camera::Full(FullCamera::new(eye, target_vec, fov)))
        }
    }
}

/// The camera to render from and the saved camera whose look applies (the named or active one;
/// an inline camera object follows the global look).
pub(super) fn camera_from_params<'a>(v: Option<&Value>, doc: &'a Drawing) -> Result<(Option<Camera>, Option<&'a Camera3d>), EngineError> {
    match v {
        None | Some(Value::Null) => match &doc.arch.active_camera {
            Some(name) => match doc.arch.camera_by_name(name) {
                Some(c) => Ok((Some(camera_from_saved(c, &doc.arch)?), Some(c))),
                None => Ok((None, None)),
            },
            None => Ok((None, None)),
        },
        Some(Value::String(name)) => {
            let name = name.trim();
            match doc.arch.camera_by_name(name) {
                Some(c) => Ok((Some(camera_from_saved(c, &doc.arch)?), Some(c))),
                None => Err(bad("render", format!("no camera named `{name}`"))),
            }
        }
        Some(cv) => Ok((Some(parse_camera(cv)?), None)),
    }
}

/// The image kept at `spp` samples beside `out`: `<out without extension>-spp<n>.png`.
pub fn snapshot_path(out: &Path, spp: u32) -> PathBuf {
    let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    out.with_file_name(format!("{stem}-spp{spp}.png"))
}

/// Hold every file a render writes to the automation roots, before anything renders.
fn check_outputs(out: Option<&Path>, snapshots: &[u32], linear: Option<&Path>) -> Result<(), EngineError> {
    let stills = out.into_iter().flat_map(|out| snapshots.iter().map(move |spp| snapshot_path(out, *spp)));
    for file in out.into_iter().chain(linear).map(Path::to_path_buf).chain(stills) {
        crate::file_access::check_write(&file).map_err(|e| bad("render", e))?;
    }
    Ok(())
}

/// Read a `render`'s params into a request: the camera, the effective look (the saved camera's or
/// the drawing's, then this render's own look keys), its sun direction and the legacy sun choice.
pub(crate) fn build_request<'a>(doc: &'a Drawing, params: &Value) -> Result<RenderRequest<'a>, EngineError> {
    let (camera, saved) = camera_from_params(params.get("camera"), doc)?;
    let (params, traced) = with_camera_picture(params, saved);
    let params = &params;
    let size = parse_size(params.get("size"))?;
    let (mut final_render, mut final_mode) = parse_final(params.get("final"))?;
    let mut style = parse_style(params.get("style"))?;
    let ground = params.get("ground").and_then(Value::as_bool).unwrap_or(false);
    let budget = parse_budget(params.get("budget"))?;
    let samples = parse_samples(params.get("samplePoints"))?;
    let out = params.get("path").and_then(Value::as_str).map(PathBuf::from);
    let mut path = parse_path_params(params)?;

    let mut look = effective_look(&doc.arch, saved);
    let explicit = apply_look_params("render", params, &doc.arch, &mut look, true)?;
    // The technique picks the style and the Finalize mode the request leaves unnamed.
    if params.get("style").is_none() {
        style = technique_style(look.technique).to_string();
    }
    // A drawing style named here is worth more than the technique the camera was saved with.
    let named = |key: &str| params.get(key).is_some();
    let drawn = named("style") && DRAWING_STYLES.contains(&style.as_str()) && !named("technique") && !named("rung");
    let settled = named("final") || drawn;
    let by_camera = traced && look.technique == Technique::Standard;
    if by_camera || (!settled && matches!(look.technique, Technique::Path | Technique::Photoreal)) {
        (final_render, final_mode) = (true, FinalMode::Path);
    }
    let inks = parse_inks(params.get("inks"), &style)?;
    let (photo, force_path) = render_photo::parse_photo(params, &mut look, doc, camera.as_ref(), size, &mut path, settled)?;
    if force_path {
        (final_render, final_mode) = (true, FinalMode::Path);
    }
    let linear = render_photo::parse_pfm(params)?;
    check_outputs(out.as_deref(), &path.snapshots, linear.as_ref().map(|(file, _)| file.as_path()))?;
    let calibrate = render_photo::parse_calibrate(params)?;
    let sun_dir = effective_sun_dir(&doc.arch, &look, explicit);
    let sun = if !look.sun.on {
        SunChoice::Off
    } else {
        match sun_dir {
            Some(d) if d[2] > 0.0 => SunChoice::Dir(d),
            _ => SunChoice::Default,
        }
    };
    let legacy_night = matches!(params.get("sun"), Some(Value::Bool(false)));
    let light_set = look.light_set.clone();
    let mut request = RenderRequest::new(doc, camera, size, out, final_render, sun, style, ground, budget, samples)
        .with_light_set(light_set)
        .with_final(final_mode, path)
        .with_look(look, sun_dir)
        .with_stage(super::stage_param::parse_stage("render", params)?);
    request.inks = inks;
    request.legacy_night = legacy_night;
    request.albedo = parse_albedo(params.get("albedo"))?;
    request.overview = saved.and_then(|c| overview_of(c, &doc.arch));
    request.photo = photo;
    request.linear = linear;
    request.calibrate = calibrate;
    Ok(request)
}

/// The render `style` a technique asks for when the render names none (path renders `shaded`
/// when it is not finalized).
fn technique_style(t: Technique) -> &'static str {
    match t {
        Technique::Clay => "clay",
        Technique::Technical => "technical",
        Technique::Standard | Technique::Path | Technique::Photoreal => "shaded",
    }
}

/// The `albedo` param: a number with 0 < albedo < 1, else a refusal naming the key and value.
fn parse_albedo(v: Option<&Value>) -> Result<Option<f64>, EngineError> {
    match v {
        None => Ok(None),
        Some(val) => val
            .as_f64()
            .filter(|a| a.is_finite() && *a > 0.0 && *a < 1.0)
            .map(Some)
            .ok_or_else(|| bad("render", format!("`albedo` must be a number with 0 < albedo < 1 (got {val})"))),
    }
}

/// Add the effective look, sun direction and albedo to a render reply.
///
/// This is shared by `render` and `render.ladder` so every rung's reply carries the same
/// diagnostic keys. It does nothing if `reply` is not a JSON object.
pub(crate) fn finish_reply(reply: &mut serde_json::Value, request: &RenderRequest) {
    if let Value::Object(m) = reply {
        m.insert("look".to_string(), describe_look(&request.look));
        // A still solves its probe grids at once: "done" when the style shows them and
        // the look asks for them, "off" otherwise. Read what was drawn from the reply,
        // not the request: a path-traced picture that fell back to the raster
        // (finalMode "raster", "fallback" given) has the grids, and the path tracer
        // (finalMode "path") does not.
        let takes_grids = matches!(request.style.as_str(), "shaded" | "shaded-edges");
        let drawn_as_path = m.get("finalMode").is_some_and(|mode| mode == "path");
        let drawn_as_path = if m.contains_key("finalMode") { drawn_as_path } else { request.final_mode == FinalMode::Path };
        // The renderer says "fallback" when the card could not hold the probe texture, so the
        // picture has no reflected light: that outranks the request, and is the only word for it.
        let fell_back = m.remove("probeLight").is_some_and(|v| v == "fallback");
        m.insert(
            "bounceLight".to_string(),
            json!(if fell_back && request.look.bounce_light && takes_grids && !drawn_as_path {
                "fallback"
            } else if request.look.bounce_light && takes_grids && !drawn_as_path {
                "done"
            } else {
                "off"
            }),
        );
        m.insert("sunDir".to_string(), request.sun_dir.map_or(Value::Null, |d| json!(d)));
        m.insert("albedo".to_string(), request.albedo.map_or(Value::Null, |a| json!(a)));
        let arch = &request.drawing.arch;
        let hdri = super::backdrop::hdri_warning(arch, request.look.backdrop.as_ref());
        let style = request.style.as_str();
        let undrawn = m.get("finalMode").is_some_and(|mode| mode == "path") && DRAWING_STYLES.contains(&style);
        let undrawn = undrawn.then(|| format!("the path tracer draws no style, so this is not {style}: that takes `final` false or \"raster\""));
        // After what the renderer has to say.
        let warnings = m.get("warnings").and_then(Value::as_array).cloned().unwrap_or_default();
        let told = warnings.iter().filter_map(Value::as_str).map(str::to_string);
        let warnings: Vec<String> = told.chain(hdri).chain(cadcraft_arch3d::site::terrain_fault(arch)).chain(undrawn).collect();
        if !warnings.is_empty() {
            m.insert("warnings".to_string(), json!(warnings));
        }
    }
}

/// `render`: render a 3D still through the installed render hook.
fn run_render(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    run_render_with(render_hooks(), s, params)
}

fn run_render_with(hooks: Option<&RenderHooks>, s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let hooks = hooks.ok_or_else(|| {
        bad("render", "render needs the 3D renderer, which this program does not have (cadcraft-cli run, cadcraft-cli mcp and the desktop app do)")
    })?;

    let doc = s.doc()?;
    let request = build_request(doc, params)?;
    let mut reply = (hooks.render)(&request).map_err(|e| bad("render", e))?;
    finish_reply(&mut reply, &request);
    for w in reply.get("warnings").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        s.echo(format!("Warning: {w}"));
    }
    Ok(reply)
}

/// Command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("render", "Render 3D", run_render).menu(&["Architecture", "Render", "Render 3D"]).noundo()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_path_params_records_whether_spp_was_given() {
        let p = |v: Value| parse_path_params(&v).map(|p| (p.spp, p.spp_given)).ok();
        assert_eq!(p(json!({})), Some((256, false)));
        assert_eq!(p(json!({"spp": 256})), Some((256, true)));
        assert_eq!(p(json!({"spp": 64})), Some((64, true)));
    }

    /// `spp_given` is true exactly at the parser's two extremes (1 and 65536), not just the
    /// mid-range values already pinned. An explicit extreme is a real "the user asked for this"
    /// signal that must survive any software-adapter lowering.
    #[test]
    fn parse_path_params_spp_given_at_boundaries() {
        for v in [json!({"spp": 1}), json!({"spp": 65536})] {
            let p = match parse_path_params(&v) {
                Ok(p) => p,
                Err(e) => panic!("boundary spp {v} must parse: {e}"),
            };
            assert!(p.spp_given, "explicit spp {v} must set spp_given");
        }
        assert!(!parse_path_params(&json!({})).unwrap().spp_given);
    }

    /// A malformed `spp` (null, bool, string, array) is a hard error, never a silent fall-back to
    /// the default 256 with `spp_given` left set. Only a valid named `spp` sets the flag, and an
    /// absent one leaves it unset — the invariant the software lowering depends on.
    #[test]
    fn parse_path_params_malformed_spp_is_refused_not_silenced() {
        for bad in [json!({"spp": null}), json!({"spp": true}), json!({"spp": "256"}), json!({"spp": [256]}), json!({"spp": "auto"})] {
            let err = parse_path_params(&bad).map_err(|e| e.to_string()).unwrap_err();
            assert!(err.contains("spp"), "malformed spp {bad} must be named in the error");
        }
    }

    #[test]
    fn parse_path_params_reads_exposure() {
        let empty = parse_path_params(&json!({})).unwrap();
        assert_eq!(empty.exposure, None);
        let auto = parse_path_params(&json!({"exposure": "auto"})).unwrap();
        assert_eq!(auto.exposure, None);
        let fixed = parse_path_params(&json!({"exposureFactor": 0.5})).unwrap();
        assert_eq!(fixed.exposure, Some(0.5));
        // 2 is 2.0: most callers write it without the point.
        assert_eq!(parse_path_params(&json!({"exposureFactor": 2})).unwrap().exposure, Some(2.0));
        let err = parse_path_params(&json!({"exposureFactor": 0.0})).unwrap_err().to_string();
        assert!(err.contains("`exposureFactor` must be above 0"), "{err}");
    }

    #[test]
    fn a_terrain_that_cannot_be_drawn_is_reported_by_render_and_build3d() {
        let ring = |points: &[[f64; 2]]| points.iter().map(|p| cadcraft_geom::Vec2::new(p[0], p[1])).collect::<Vec<_>>();
        let mut s = Session::new();
        for (boundary, fault) in [(ring(&[[0.0, 0.0], [9.0, 0.0], [9.0, 9.0], [0.0, 9.0]]), false), (ring(&[[0.0, 0.0], [9.0, 0.0]]), true)] {
            let d = s.doc_mut().unwrap();
            d.arch.terrain = Some(cadcraft_doc::arch::Terrain { boundary, ..Default::default() });
            d.touch_arch();
            let d = s.doc().unwrap();
            let r = RenderRequest::new(d, None, (8, 8), None, false, SunChoice::Default, "shaded".into(), false, 8, Vec::new());
            let mut reply = json!({});
            finish_reply(&mut reply, &r);
            for reply in [reply, s.execute("build3d", &json!({})).unwrap()] {
                let w = reply.pointer("/warnings/0").and_then(Value::as_str).unwrap_or_default();
                assert_eq!(w.starts_with("The terrain is not drawn: "), fault, "{reply}");
            }
        }
    }

    #[test]
    fn a_missing_hdr_backdrop_is_reported_in_the_reply() {
        let mut d = Drawing::default();
        d.arch.backdrop = Some(cadcraft_doc::arch::Backdrop::Hdri { image: "gone".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let r = RenderRequest::new(&d, None, (8, 8), None, false, SunChoice::Default, "shaded".into(), false, 8, Vec::new());
        let mut reply = json!({});
        finish_reply(&mut reply, &r);
        let w = reply.pointer("/warnings/0").and_then(Value::as_str).unwrap_or_default();
        assert!(w.contains("gone") && w.contains("missing"), "{reply}");

        d.arch.backdrop = None;
        let r = RenderRequest::new(&d, None, (8, 8), None, false, SunChoice::Default, "shaded".into(), false, 8, Vec::new());
        let mut reply = json!({});
        finish_reply(&mut reply, &r);
        assert!(reply.get("warnings").is_none(), "{reply}");
    }

    #[test]
    fn render_without_a_renderer_is_refused() {
        // Another test of this program may have installed one.
        let e = run_render_with(None, &mut Session::new(), &json!({})).unwrap_err().to_string();
        assert!(e.contains("render needs the 3D renderer"), "{e}");
    }

    #[test]
    fn final_takes_a_bool_or_a_mode() {
        assert_eq!(parse_final(None).ok(), Some((false, FinalMode::default())));
        assert_eq!(parse_final(Some(&json!(true))).ok(), Some((true, FinalMode::default())));
        assert_eq!(parse_final(Some(&json!("raster"))).ok(), Some((true, FinalMode::Raster)));
        assert_eq!(parse_final(Some(&json!("path"))).ok(), Some((true, FinalMode::Path)));
        let e = parse_final(Some(&json!("foo"))).map_err(|e| e.to_string()).err().unwrap_or_default();
        assert!(e.contains("`final` must be"), "{e}");
    }

    #[test]
    fn final_true_is_path_traced_by_default() {
        assert_eq!(FinalMode::default(), FinalMode::Path);
        assert_eq!(parse_final(Some(&json!(true))).ok(), Some((true, FinalMode::Path)));
        assert_eq!(parse_final(Some(&json!("raster"))).ok(), Some((true, FinalMode::Raster)));
    }

    #[test]
    fn style_and_budget_default_when_absent_and_are_checked_when_given() {
        assert_eq!(parse_style(None).ok().as_deref(), Some("shaded"));
        assert_eq!(parse_style(Some(&json!("glass-house"))).ok().as_deref(), Some("glass-house"));
        let e = parse_style(Some(&json!("lit"))).map_err(|e| e.to_string()).err().unwrap_or_default();
        assert!(e.contains("`style` must be one of"), "{e}");
        assert_eq!(parse_budget(None).ok(), Some(8));
        assert_eq!(parse_budget(Some(&json!(0))).ok(), Some(0));
        assert!(parse_budget(Some(&json!(65))).is_err());
        assert!(parse_budget(Some(&json!("8"))).is_err());
    }

    #[test]
    fn render_parses_sun_off_and_site_sun() {
        // No hook is installed, so parse the helpers directly.
        let doc = cadcraft_doc::Drawing::new_metric();
        // sun false -> Off
        let off: serde_json::Value = json!(false);
        assert!(matches!(parse_sun(Some(&off), &doc), Ok(SunChoice::Off)), "sun false should parse to Off");
        // sun {date, time} without a site is refused
        let sun: serde_json::Value = json!({"date": "2026-06-21", "time": "12:00"});
        let r = parse_sun(Some(&sun), &doc);
        let e = r.unwrap_err().to_string();
        assert!(e.contains("sun needs a site location"), "{e}");
        // with a site the site sun is accepted
        let mut doc_with_site = doc.clone();
        doc_with_site.arch.site =
            Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.5, ..cadcraft_doc::arch::site::SiteLocation::default() });
        let r = parse_sun(Some(&sun), &doc_with_site);
        assert!(matches!(r, Ok(SunChoice::Dir(_))), "site sun should parse to a direction");
    }

    #[test]
    fn render_refuses_bad_size_and_too_many_samples() {
        // bad size: 0
        let s0: serde_json::Value = json!([0, 800]);
        assert!(matches!(parse_size(Some(&s0)), Err(_)), "size 0 should be refused");
        // bad size: > 8192
        let s1: serde_json::Value = json!([9000, 800]);
        assert!(matches!(parse_size(Some(&s1)), Err(_)), "size > 8192 should be refused");
        // default size
        assert!(matches!(parse_size(None), Ok((1200, 800))), "default size should be [1200, 800]");
        // too many samples
        let samples: Vec<serde_json::Value> = (0..65).map(|_| json!([0.0, 0.0, 0.0])).collect();
        let samples_json: serde_json::Value = json!(samples);
        assert!(matches!(parse_samples(Some(&samples_json)), Err(_)), "too many samples should be refused");
        // ok samples
        let ok: serde_json::Value = json!([[0.0, 0.0, 0.0], [1.0, 2.0, 3.0]]);
        assert!(matches!(parse_samples(Some(&ok)), Ok(_)), "valid samples should be accepted");
    }

    #[test]
    fn render_parses_path_params_with_defaults() {
        let p = parse_path_params(&json!({})).unwrap();
        assert_eq!(p.spp, 256);
        assert_eq!(p.bounces, 4);
        assert_eq!(p.seed, 0);
        assert_eq!(p.denoise, true);
        assert_eq!(p.rt, false);
        assert_eq!(p.furnace, None);
        assert_eq!(p.snapshots, Vec::<u32>::new());
    }

    #[test]
    fn render_refuses_bad_path_params_naming_the_field() {
        let check = |params: serde_json::Value, field: &str| {
            let err = parse_path_params(&params).unwrap_err().to_string();
            assert!(err.contains(field), "{field}: {err}");
        };
        check(json!({"spp": 0}), "spp");
        check(json!({"spp": 65537}), "spp");
        check(json!({"spp": "a"}), "spp");
        check(json!({"bounces": 33}), "bounces");
        check(json!({"seed": 4294967296u64}), "seed");
        check(json!({"denoise": "yes"}), "denoise");
        check(json!({"rt": "yes"}), "rt");
        check(json!({"snapshots": (0..9).map(|_| 1).collect::<Vec<_>>()}), "snapshots");
        check(json!({"snapshots": [5, 3]}), "snapshots");
        check(json!({"spp": 10, "snapshots": [20]}), "snapshots");
        check(json!({"furnace": {"albedo": -0.1, "emission": 1.0}}), "albedo");
        check(json!({"furnace": {"albedo": 0.5, "emission": 0.0}}), "emission");
    }

    #[test]
    fn parse_path_params_empty_snapshots_accepted() {
        let p = parse_path_params(&json!({"snapshots": []})).unwrap();
        assert_eq!(p.snapshots, Vec::<u32>::new());
    }

    #[test]
    fn parse_path_params_furnace_missing_albedo_refused() {
        let err = parse_path_params(&json!({"furnace": {"emission": 1.0}})).unwrap_err().to_string();
        assert!(err.contains("albedo"), "{err}");
    }

    #[test]
    fn parse_path_params_furnace_missing_emission_refused() {
        let err = parse_path_params(&json!({"furnace": {"albedo": 0.5}})).unwrap_err().to_string();
        assert!(err.contains("emission"), "{err}");
    }

    #[test]
    fn parse_sun_default_string_accepted() {
        let doc = cadcraft_doc::Drawing::new_metric();
        let sun: serde_json::Value = json!("default");
        assert!(matches!(parse_sun(Some(&sun), &doc), Ok(SunChoice::Default)));
    }

    #[test]
    fn parse_sun_refuses_invalid_values() {
        let doc = cadcraft_doc::Drawing::new_metric();
        let true_val: serde_json::Value = json!(true);
        assert!(parse_sun(Some(&true_val), &doc).is_err());
        let num: serde_json::Value = json!(42);
        assert!(parse_sun(Some(&num), &doc).is_err());
        let arr: serde_json::Value = json!([]);
        assert!(parse_sun(Some(&arr), &doc).is_err());
        let unknown: serde_json::Value = json!("off");
        let err = parse_sun(Some(&unknown), &doc).unwrap_err().to_string();
        assert!(err.contains("unknown sun value"), "{err}");
    }

    #[test]
    fn parse_samples_refuses_non_number() {
        let not_a_number: serde_json::Value = json!([["nan", 0.0, 0.0]]);
        let err = parse_samples(Some(&not_a_number)).unwrap_err().to_string();
        assert!(err.contains("finite"), "{err}");
    }

    #[test]
    fn clay_is_a_render_style() {
        assert_eq!(parse_style(Some(&json!("clay"))).ok().as_deref(), Some("clay"));
        assert_eq!(parse_style(None).ok().as_deref(), Some("shaded"));
        let e = parse_style(Some(&json!("clay-ish"))).map_err(|e| e.to_string()).err().unwrap_or_default();
        assert!(e.contains("`style` must be one of"), "{e}");
    }

    #[test]
    fn parse_samples_refuses_wrong_element_count() {
        let two: serde_json::Value = json!([[0.0, 0.0]]);
        let err = parse_samples(Some(&two)).unwrap_err().to_string();
        assert!(err.contains("must be [x,y,z]"), "{err}");
        let four: serde_json::Value = json!([[0.0, 0.0, 0.0, 0.0]]);
        let err = parse_samples(Some(&four)).unwrap_err().to_string();
        assert!(err.contains("must be [x,y,z]"), "{err}");
    }

    #[test]
    fn technical_is_a_render_style() {
        assert_eq!(parse_style(Some(&json!("technical"))).ok().as_deref(), Some("technical"));
        let e = parse_style(Some(&json!("tech"))).map_err(|e| e.to_string()).err().unwrap_or_default();
        assert!(e.contains("`style` must be one of"), "{e}");
    }

    #[test]
    fn technical_draws_lines_over_flat_colours() {
        // This test verifies the style is accepted by the command parser.
        // The actual rendering logic is tested in render3d.
        let style = parse_style(Some(&json!("technical"))).unwrap();
        assert_eq!(style, "technical");
    }

    #[test]
    fn technical_style_is_not_default() {
        assert_eq!(parse_style(None).ok().as_deref(), Some("shaded"));
        assert_ne!(parse_style(None).ok().as_deref(), Some("technical"));
    }

    #[test]
    fn technique_style_covers_all_techniques() {
        assert_eq!(technique_style(Technique::Standard), "shaded");
        assert_eq!(technique_style(Technique::Path), "shaded");
        assert_eq!(technique_style(Technique::Photoreal), "shaded");
        assert_eq!(technique_style(Technique::Clay), "clay");
        assert_eq!(technique_style(Technique::Technical), "technical");
    }

    #[test]
    fn parse_style_rejects_technical_variants() {
        for bad in ["tech", "technical-", "-technical", "TECHNICAL", " Technical", "Technical "] {
            let err = parse_style(Some(&json!(bad))).map_err(|e| e.to_string()).err().unwrap_or_default();
            assert!(err.contains("`style` must be one of"), "{bad}: {err}");
        }
    }

    fn sited() -> Drawing {
        let mut d = Drawing::new_metric();
        d.arch.site = Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.05, ..Default::default() });
        d
    }

    #[test]
    fn legacy_sun_false_is_night_and_below_horizon_is_accepted() {
        let d = sited();
        let r = build_request(&d, &json!({"sun": false})).unwrap();
        assert!(!r.look.sun.on && !r.look.sky.on && r.legacy_night);
        assert_eq!(r.sun, SunChoice::Off);
        assert_eq!(r.sun_dir, None);
        // The look's own sun off is not the legacy night: the sky stays.
        let r = build_request(&d, &json!({"sun": {"on": false}})).unwrap();
        assert!(!r.look.sun.on && r.look.sky.on && !r.legacy_night);
        let (l, _) = r.resolved_sun();
        assert!(l.sky.on);
        // A sun below the horizon is accepted and reported.
        let r = build_request(&d, &json!({"sun": {"date": "2026-06-21", "time": "02:00"}})).unwrap();
        assert!(r.sun_dir.is_some_and(|v| v[2] < 0.0));
        assert_eq!(r.sun, SunChoice::Default);
        let r = build_request(&d, &json!({"sun": {"date": "2026-06-21", "time": "12:00"}})).unwrap();
        assert!(matches!(r.sun, SunChoice::Dir(v) if v[2] > 0.0));
        assert!(build_request(&d, &json!({"sun": "off"})).is_err());
    }

    #[test]
    fn look_overrides_one_render_only() {
        let mut d = sited();
        d.arch.look.tone_map = cadcraft_doc::arch::ToneMap::Hable;
        let r = build_request(&d, &json!({"toneMap": "none", "cutaway": true})).unwrap();
        assert_eq!(r.look.tone_map, cadcraft_doc::arch::ToneMap::None);
        assert!(r.look.cutaway);
        assert_eq!(d.arch.look.tone_map, cadcraft_doc::arch::ToneMap::Hable);
        let r = build_request(&d, &json!({})).unwrap();
        assert_eq!(r.look.tone_map, cadcraft_doc::arch::ToneMap::Hable);
        assert!(!r.look.cutaway);
        // A saved camera's own look wins over the global one.
        let own = Look { tone_map: cadcraft_doc::arch::ToneMap::Aces, ..Look::default() };
        d.arch.cameras.push(Camera3d { name: "own".into(), look: Some(own), ..Default::default() });
        let r = build_request(&d, &json!({"camera": "own"})).unwrap();
        assert_eq!(r.look.tone_map, cadcraft_doc::arch::ToneMap::Aces);
        // The echo carries the effective look.
        assert_eq!(describe_look(&r.look)["toneMap"], "aces");
        assert!(build_request(&d, &json!({"toneMap": "filmic"})).is_err());
    }

    #[test]
    fn resolved_sun_keeps_legacy_choices() {
        let d = Drawing::new_metric();
        let mk = |sun| RenderRequest::new(&d, None, (8, 8), None, false, sun, "shaded".into(), false, 8, Vec::new());
        let (l, dir) = mk(SunChoice::Default).resolved_sun();
        assert!(l == Look::default() && dir.is_none());
        let (l, dir) = mk(SunChoice::Off).resolved_sun();
        assert!(!l.sun.on && !l.sky.on && dir.is_none());
        let (l, dir) = mk(SunChoice::Dir([0.0, 0.0, 1.0])).resolved_sun();
        assert!(l.sun.on && dir == Some([0.0, 0.0, 1.0]));
        let explicit = mk(SunChoice::Dir([0.0, 0.0, 1.0])).with_look(Look::default(), Some([1.0, 0.0, 0.0]));
        assert_eq!(explicit.resolved_sun().1, Some([1.0, 0.0, 0.0]));
    }

    #[test]
    fn exposure_object_passes_path_params_and_echoes_manual() {
        assert_eq!(parse_path_params(&json!({"exposure": {"ev100": 3}})).unwrap().exposure, None);
        let d = Drawing::new_metric();
        let r = build_request(&d, &json!({"exposure": {"ev100": 3}})).unwrap();
        assert_eq!(describe_look(&r.look)["exposure"], json!({"ev100": 3.0}));
        assert!(build_request(&d, &json!({"exposure": {"ev100": 99}})).is_err());
        // A bare number keeps its phase-12 meaning: the look stays automatic.
        let r = build_request(&d, &json!({"exposureFactor": 0.5})).unwrap();
        assert_eq!(r.path.exposure, Some(0.5));
        assert_eq!(describe_look(&r.look)["exposure"], json!("auto"));
        let err = build_request(&d, &json!({"exposureFactor": 0.0})).unwrap_err().to_string();
        assert!(err.contains("`exposureFactor` must be above 0"), "{err}");
    }

    #[test]
    fn albedo_param_parsed_and_refused() {
        let d = Drawing::new_metric();
        assert_eq!(build_request(&d, &json!({})).unwrap().albedo, None);
        assert_eq!(build_request(&d, &json!({"albedo": 0.5})).unwrap().albedo, Some(0.5));
        let r = RenderRequest::new(&d, None, (8, 8), None, false, SunChoice::Default, "shaded".into(), true, 8, Vec::new()).with_albedo(Some(0.1));
        assert_eq!(r.albedo, Some(0.1));
        for bad_value in [json!(0), json!(0.0), json!(1.0), json!(1.5), json!(-0.2), json!("0.5"), json!(null), json!(true), json!([0.5])] {
            let err = build_request(&d, &json!({"albedo": bad_value.clone()})).unwrap_err().to_string();
            assert!(err.contains("`albedo` must be a number with 0 < albedo < 1"), "{bad_value}: {err}");
        }
    }

    #[test]
    fn technique_picks_style_and_final() {
        let d = Drawing::new_metric();
        // Path technique -> final path, style shaded
        let r = build_request(&d, &json!({"technique": "path"})).unwrap();
        assert!(r.final_render);
        assert_eq!(r.final_mode, FinalMode::Path);
        assert_eq!(r.style, "shaded");
        // Clay technique -> style clay, no final
        let r = build_request(&d, &json!({"technique": "clay"})).unwrap();
        assert_eq!(r.style, "clay");
        assert!(!r.final_render);
        // Technical technique -> style technical, no final
        let r = build_request(&d, &json!({"technique": "technical"})).unwrap();
        assert_eq!(r.style, "technical");
        assert!(!r.final_render);
        // Standard technique -> style shaded, no final
        let r = build_request(&d, &json!({"technique": "standard"})).unwrap();
        assert_eq!(r.style, "shaded");
        assert!(!r.final_render);
        // Explicit params win over technique
        let r = build_request(&d, &json!({"technique": "path", "final": false})).unwrap();
        assert!(!r.final_render);
        let r = build_request(&d, &json!({"technique": "clay", "style": "shaded"})).unwrap();
        assert_eq!(r.style, "shaded");
    }

    #[test]
    fn parse_path_params_boundary_values() {
        let p = parse_path_params(&json!({"spp": 1})).unwrap();
        assert_eq!(p.spp, 1);
        let p = parse_path_params(&json!({"spp": 65536})).unwrap();
        assert_eq!(p.spp, 65536);
        let p = parse_path_params(&json!({"bounces": 0})).unwrap();
        assert_eq!(p.bounces, 0);
        let p = parse_path_params(&json!({"bounces": 32})).unwrap();
        assert_eq!(p.bounces, 32);
        let p = parse_path_params(&json!({"seed": 0})).unwrap();
        assert_eq!(p.seed, 0);
        let p = parse_path_params(&json!({"seed": 4294967295u32})).unwrap();
        assert_eq!(p.seed, 4294967295);
    }

    #[test]
    fn parse_path_params_snapshots_edge_cases() {
        let err = parse_path_params(&json!({"snapshots": [1, 1]})).unwrap_err().to_string();
        assert!(err.contains("strictly ascending"), "{err}");
        let err = parse_path_params(&json!({"snapshots": [0]})).unwrap_err().to_string();
        assert!(err.contains("1..="), "{err}");
        let p = parse_path_params(&json!({"spp": 100, "snapshots": [100]})).unwrap();
        assert_eq!(p.snapshots, vec![100]);
        let p = parse_path_params(&json!({"spp": 100, "snapshots": [1, 2, 3, 4, 5, 6, 7, 8]})).unwrap();
        assert_eq!(p.snapshots.len(), 8);
        let err = parse_path_params(&json!({"snapshots": [1.5]})).unwrap_err().to_string();
        assert!(err.contains("whole number"), "{err}");
    }

    #[test]
    fn parse_path_params_furnace_boundaries() {
        let err = parse_path_params(&json!({"furnace": {"albedo": 0.0, "emission": 1.0}})).unwrap_err().to_string();
        assert!(err.contains("albedo"), "{err}");
        let err = parse_path_params(&json!({"furnace": {"albedo": 1.0, "emission": 1.0}})).unwrap_err().to_string();
        assert!(err.contains("albedo"), "{err}");
        let err = parse_path_params(&json!({"furnace": {"albedo": 0.5, "emission": 0.0}})).unwrap_err().to_string();
        assert!(err.contains("emission"), "{err}");
        let p = parse_path_params(&json!({"furnace": {"albedo": 0.5, "emission": 1000.0}})).unwrap();
        assert_eq!(p.furnace, Some((0.5, 1000.0)));
        let err = parse_path_params(&json!({"furnace": {"albedo": null, "emission": 1.0}})).unwrap_err().to_string();
        assert!(err.contains("albedo"), "{err}");
    }

    #[test]
    fn parse_path_params_float_whole_numbers() {
        let err = parse_path_params(&json!({"spp": 256.5})).unwrap_err().to_string();
        assert!(err.contains("spp"), "{err}");
        let err = parse_path_params(&json!({"bounces": 4.5})).unwrap_err().to_string();
        assert!(err.contains("bounces"), "{err}");
        let err = parse_path_params(&json!({"seed": 0.5})).unwrap_err().to_string();
        assert!(err.contains("seed"), "{err}");
    }

    #[test]
    fn parse_size_refuses_non_whole_numbers() {
        // Floats are refused (as_u64 returns None for f64 numbers)
        let s: serde_json::Value = json!([1200.0, 800]);
        assert!(parse_size(Some(&s)).is_err(), "float width should be refused");
        let s: serde_json::Value = json!([1200, 800.0]);
        assert!(parse_size(Some(&s)).is_err(), "float height should be refused");
        // Strings are refused
        let s: serde_json::Value = json!(["1200", 800]);
        assert!(parse_size(Some(&s)).is_err(), "string width should be refused");
        // null is refused
        let s: serde_json::Value = json!([null, 800]);
        assert!(parse_size(Some(&s)).is_err(), "null width should be refused");
        // Negative numbers are refused
        let s: serde_json::Value = json!([-1, 800]);
        assert!(parse_size(Some(&s)).is_err(), "negative width should be refused");
    }

    #[test]
    fn parse_samples_empty_array_accepted() {
        let empty: serde_json::Value = json!([]);
        let result = parse_samples(Some(&empty)).unwrap();
        assert_eq!(result.len(), 0, "empty samples array should be accepted");
    }

    #[test]
    fn parse_sun_refuses_missing_date_or_time() {
        let doc = cadcraft_doc::Drawing::new_metric();
        // Missing time
        let sun: serde_json::Value = json!({"date": "2026-06-21"});
        let err = parse_sun(Some(&sun), &doc).unwrap_err().to_string();
        assert!(err.contains("time"), "{err}");
        // Missing date
        let sun: serde_json::Value = json!({"time": "12:00"});
        let err = parse_sun(Some(&sun), &doc).unwrap_err().to_string();
        assert!(err.contains("date"), "{err}");
        // Empty object
        let sun: serde_json::Value = json!({});
        let err = parse_sun(Some(&sun), &doc).unwrap_err().to_string();
        assert!(err.contains("date"), "{err}");
    }

    #[test]
    fn parse_sun_refuses_non_string_date_or_time() {
        let doc = cadcraft_doc::Drawing::new_metric();
        // date as number
        let sun: serde_json::Value = json!({"date": 2026, "time": "12:00"});
        let err = parse_sun(Some(&sun), &doc).unwrap_err().to_string();
        assert!(err.contains("date"), "{err}");
        // time as number
        let sun: serde_json::Value = json!({"date": "2026-06-21", "time": 12});
        let err = parse_sun(Some(&sun), &doc).unwrap_err().to_string();
        assert!(err.contains("time"), "{err}");
        // date as null
        let sun: serde_json::Value = json!({"date": null, "time": "12:00"});
        let err = parse_sun(Some(&sun), &doc).unwrap_err().to_string();
        assert!(err.contains("date"), "{err}");
    }

    #[test]
    fn parse_path_params_refuses_non_object_furnace() {
        let err = parse_path_params(&json!({"furnace": "foo"})).unwrap_err().to_string();
        assert!(err.contains("furnace"), "{err}");
        let err = parse_path_params(&json!({"furnace": 42})).unwrap_err().to_string();
        assert!(err.contains("furnace"), "{err}");
        let err = parse_path_params(&json!({"furnace": null})).unwrap_err().to_string();
        assert!(err.contains("furnace"), "{err}");
    }

    #[test]
    fn parse_path_params_refuses_non_array_snapshots() {
        let err = parse_path_params(&json!({"snapshots": "foo"})).unwrap_err().to_string();
        assert!(err.contains("snapshots"), "{err}");
        let err = parse_path_params(&json!({"snapshots": 42})).unwrap_err().to_string();
        assert!(err.contains("snapshots"), "{err}");
        let err = parse_path_params(&json!({"snapshots": null})).unwrap_err().to_string();
        assert!(err.contains("snapshots"), "{err}");
    }

    #[test]
    fn build_request_reads_out_and_ground() {
        let d = Drawing::new_metric();
        let r = build_request(&d, &json!({"path": "/tmp/test.png", "ground": true})).unwrap();
        assert_eq!(r.out.as_ref().map(|p| p.to_str().unwrap()), Some("/tmp/test.png"));
        assert!(r.ground);
        // Defaults when absent
        let r = build_request(&d, &json!({})).unwrap();
        assert!(r.out.is_none());
        assert!(!r.ground);
    }

    #[test]
    fn build_request_refuses_unknown_camera() {
        let d = Drawing::new_metric();
        let err = build_request(&d, &json!({"camera": "nonexistent"})).unwrap_err().to_string();
        assert!(err.contains("no camera named `nonexistent`"), "{err}");
    }

    #[test]
    fn parse_albedo_boundary_and_special_values() {
        let d = Drawing::new_metric();
        assert_eq!(build_request(&d, &json!({"albedo": 1e-10})).unwrap().albedo, Some(1e-10));
        assert_eq!(build_request(&d, &json!({"albedo": 0.999999})).unwrap().albedo, Some(0.999999));
        let err = build_request(&d, &json!({"albedo": null})).unwrap_err().to_string();
        assert!(err.contains("`albedo` must be a number"), "{err}");
        assert!(build_request(&d, &json!({"albedo": 0.0})).is_err());
        assert!(build_request(&d, &json!({"albedo": 1.0})).is_err());
    }

    #[test]
    fn render_reply_keys_are_unchanged_by_finish_reply() {
        let d = Drawing::new_metric();
        let req = build_request(&d, &json!({"albedo": 0.5})).unwrap();
        let mut reply = json!({"existing": 1});
        finish_reply(&mut reply, &req);
        assert_eq!(reply["existing"], 1);
        assert!(reply.get("look").is_some());
        assert!(reply.get("sunDir").is_some());
        assert!(reply.get("albedo").is_some());
        assert_eq!(reply["albedo"], 0.5);

        // Non-object reply is untouched
        let mut non_obj = json!("hello");
        finish_reply(&mut non_obj, &req);
        assert_eq!(non_obj, "hello");
    }

    #[test]
    fn finish_reply_says_whether_the_grids_light_the_reply() {
        let d = Drawing::new_metric();
        let mut reply = json!({});
        finish_reply(&mut reply, &build_request(&d, &json!({"final": "raster"})).unwrap());
        assert_eq!(reply["bounceLight"], "done", "shaded with bounce light on");
        let mut reply = json!({});
        finish_reply(&mut reply, &build_request(&d, &json!({"final": "raster", "bounceLight": false})).unwrap());
        assert_eq!(reply["bounceLight"], "off", "bounce light off");
        let mut reply = json!({});
        finish_reply(&mut reply, &build_request(&d, &json!({"final": "raster", "style": "technical"})).unwrap());
        assert_eq!(reply["bounceLight"], "off", "a style that takes no grids");
        let mut reply = json!({});
        finish_reply(&mut reply, &build_request(&d, &json!({})).unwrap());
        assert_eq!(reply["bounceLight"], "off", "the path tracer reads no grids");
        // Read from the reply, not the request: a path request that fell back to
        // the raster has the grids; the same request drawn as path does not.
        let mut reply = json!({"finalMode": "raster", "fallback": "no compute shaders"});
        finish_reply(&mut reply, &build_request(&d, &json!({})).unwrap());
        assert_eq!(reply["bounceLight"], "done", "a path picture fallen back to the raster");
        let mut reply = json!({"finalMode": "path"});
        finish_reply(&mut reply, &build_request(&d, &json!({"final": "raster"})).unwrap());
        assert_eq!(reply["bounceLight"], "off", "drawn as path, whatever was asked");
        // The card could not hold the probe texture: no reflected light, said once, not "done".
        let mut reply = json!({"probeLight": "fallback"});
        finish_reply(&mut reply, &build_request(&d, &json!({"final": "raster"})).unwrap());
        assert_eq!(reply["bounceLight"], "fallback", "a refused probe texture is not done");
        assert!(reply.get("probeLight").is_none(), "the transport key is not said twice");
        let mut reply = json!({"probeLight": "fallback"});
        finish_reply(&mut reply, &build_request(&d, &json!({"final": "raster", "bounceLight": false})).unwrap());
        assert_eq!(reply["bounceLight"], "off", "bounce light off is off, whatever the card said");
    }

    #[test]
    fn finish_reply_includes_sun_dir_value_when_set() {
        let d = Drawing::new_metric();
        let req = RenderRequest::new(&d, None, (8, 8), None, false, SunChoice::Default, "shaded".into(), false, 8, Vec::new())
            .with_look(Look::default(), Some([0.5, 0.5, 1.0]));
        let mut reply = json!({});
        finish_reply(&mut reply, &req);
        assert_eq!(reply["sunDir"], json!([0.5, 0.5, 1.0]));
    }

    #[test]
    fn finish_reply_nulls_absent_optional_fields() {
        let d = Drawing::new_metric();
        let req = RenderRequest::new(&d, None, (8, 8), None, false, SunChoice::Default, "shaded".into(), false, 8, Vec::new());
        let mut reply = json!({});
        finish_reply(&mut reply, &req);
        assert_eq!(reply["sunDir"], json!(null));
        assert_eq!(reply["albedo"], json!(null));
    }

    #[test]
    fn parse_final_edge_cases() {
        assert_eq!(parse_final(None).ok(), Some((false, FinalMode::Path)));
        assert_eq!(parse_final(Some(&json!(false))).ok(), Some((false, FinalMode::Path)));
        assert_eq!(parse_final(Some(&json!(true))).ok(), Some((true, FinalMode::Path)));
        assert_eq!(parse_final(Some(&json!("path"))).ok(), Some((true, FinalMode::Path)));
        assert_eq!(parse_final(Some(&json!("raster"))).ok(), Some((true, FinalMode::Raster)));

        // Invalid types
        assert!(parse_final(Some(&json!(1))).is_err());
        assert!(parse_final(Some(&json!("invalid"))).is_err());
        assert!(parse_final(Some(&json!(null))).is_err());
        assert!(parse_final(Some(&json!({}))).is_err());
    }

    #[test]
    fn parse_style_edge_cases() {
        assert_eq!(parse_style(None).ok().as_deref(), Some("shaded"));
        for s in ["shaded", "shaded-edges", "hidden-line", "glass-house", "clay", "technical"] {
            assert_eq!(parse_style(Some(&json!(s))).ok().as_deref(), Some(s));
        }

        // Invalid styles
        assert!(parse_style(Some(&json!("invalid"))).is_err());
        assert!(parse_style(Some(&json!(1))).is_err());
        assert!(parse_style(Some(&json!(null))).is_err());
        assert!(parse_style(Some(&json!(""))).is_err());
    }

    #[test]
    fn the_drawing_styles_are_render_styles() {
        let names = ["line-drawing", "vector", "watercolor", "duotone"];
        for s in names {
            assert_eq!(parse_style(Some(&json!(s))).ok().as_deref(), Some(s));
        }
        for s in ["Watercolor", "line drawing", "linedrawing", "watercolour", "duo-tone"] {
            let e = parse_style(Some(&json!(s))).map_err(|e| e.to_string()).err().unwrap_or_default();
            assert!(names.iter().all(|n| e.contains(n)), "{s}: {e}");
        }
        let help = crate::cmd::find_command("render").map(|c| c.params).unwrap_or_default();
        assert!(names.iter().all(|n| help.contains(n)) && help.contains("inks?"), "{help}");
    }

    /// `inks` are the dark ink and the paper of a duotone picture; anything else about them is refused
    /// in words that say what is wanted.
    #[test]
    fn duotone_takes_two_inks() {
        let d = Drawing::default();
        let inks = |v: Value| build_request(&d, &v).map(|r| r.inks).map_err(|e| e.to_string());
        assert_eq!(inks(json!({"style": "duotone"})), Ok(None));
        assert_eq!(inks(json!({"style": "duotone", "inks": ["#102030", "#FFEEdd"]})), Ok(Some([[16, 32, 48], [255, 238, 221]])));
        for bad in [
            json!("#102030"),
            json!(null),
            json!([]),
            json!(["#102030"]),
            json!(["#102030", "#ffffff", "#000000"]),
            json!(["#102030", "white"]),
            json!(["#102030", "#fff"]),
            json!(["#10203g", "#ffffff"]),
            json!(["#é0203", "#ffffff"]),
            json!([1, 2]),
        ] {
            let e = inks(json!({"style": "duotone", "inks": bad})).err().unwrap_or_default();
            assert!(e.contains("`inks` must be two colours") && e.contains("[\"#182a4a\",\"#f7efdf\"]"), "{bad}: {e}");
        }
        let e = inks(json!({"style": "duotone", "inks": ["#102030", "#102030"]})).err().unwrap_or_default();
        assert!(e.contains("`inks` must be two different colours"), "{e}");
        for style in ["shaded", "watercolor"] {
            let e = inks(json!({"style": style, "inks": ["#102030", "#ffffff"]})).err().unwrap_or_default();
            assert!(e.contains("`inks` are for the style duotone"), "{e}");
        }
    }

    #[test]
    fn parse_budget_edge_cases() {
        assert_eq!(parse_budget(None).ok(), Some(8));
        assert_eq!(parse_budget(Some(&json!(0))).ok(), Some(0));
        assert_eq!(parse_budget(Some(&json!(64))).ok(), Some(64));

        // Out of bounds
        assert!(parse_budget(Some(&json!(65))).is_err());
        assert!(parse_budget(Some(&json!(-1))).is_err());

        // Invalid types
        assert!(parse_budget(Some(&json!("8"))).is_err());
        assert!(parse_budget(Some(&json!(8.5))).is_err());
        assert!(parse_budget(Some(&json!(null))).is_err());
    }

    #[test]
    fn parse_path_params_edge_cases() {
        // Defaults
        let p = parse_path_params(&json!({})).unwrap();
        assert_eq!(p.spp, 256);
        assert_eq!(p.bounces, 4);
        assert_eq!(p.seed, 0);
        assert!(p.denoise);
        assert!(!p.rt);
        assert!(p.exposure.is_none());
        assert!(p.furnace.is_none());
        assert!(p.snapshots.is_empty());

        // Boundary values
        let p = parse_path_params(&json!({"spp": 1, "bounces": 0, "seed": 0})).unwrap();
        assert_eq!(p.spp, 1);
        assert_eq!(p.bounces, 0);
        assert_eq!(p.seed, 0);

        let p = parse_path_params(&json!({"spp": 65536, "bounces": 32, "seed": 4294967295u32})).unwrap();
        assert_eq!(p.spp, 65536);
        assert_eq!(p.bounces, 32);
        assert_eq!(p.seed, 4294967295);

        // Invalid values
        assert!(parse_path_params(&json!({"spp": 0})).is_err());
        assert!(parse_path_params(&json!({"spp": 65537})).is_err());
        assert!(parse_path_params(&json!({"bounces": 33})).is_err());
        assert!(parse_path_params(&json!({"seed": 4294967296u64})).is_err());
    }

    #[test]
    fn parse_path_params_snapshots() {
        let p = parse_path_params(&json!({"spp": 100, "snapshots": [1, 50, 100]})).unwrap();
        assert_eq!(p.snapshots, vec![1, 50, 100]);

        assert!(parse_path_params(&json!({"spp": 100, "snapshots": [101]})).is_err());
        assert!(parse_path_params(&json!({"spp": 100, "snapshots": [50, 50]})).is_err());
        assert!(parse_path_params(&json!({"spp": 100, "snapshots": [100, 50]})).is_err());
        assert!(parse_path_params(&json!({"snapshots": (0..9).map(|i| i+1).collect::<Vec<_>>()})).is_err()); // > 8 entries
    }

    #[test]
    fn parse_path_params_furnace() {
        let p = parse_path_params(&json!({"furnace": {"albedo": 0.5, "emission": 100.0}})).unwrap();
        assert_eq!(p.furnace, Some((0.5, 100.0)));

        assert!(parse_path_params(&json!({"furnace": {"albedo": 0.0, "emission": 1.0}})).is_err());
        assert!(parse_path_params(&json!({"furnace": {"albedo": 1.0, "emission": 1.0}})).is_err());
        assert!(parse_path_params(&json!({"furnace": {"albedo": 0.5, "emission": 0.0}})).is_err());
        assert!(parse_path_params(&json!({"furnace": {"albedo": 0.5, "emission": 1001.0}})).is_err());
        assert!(parse_path_params(&json!({"furnace": {"albedo": 0.5}})).is_err());
        assert!(parse_path_params(&json!({"furnace": {"emission": 1.0}})).is_err());
    }

    #[test]
    fn parse_sun_edge_cases() {
        let mut doc = Drawing::new_metric();

        // Default
        assert!(matches!(parse_sun(None, &doc), Ok(SunChoice::Default)));

        // Off
        assert!(matches!(parse_sun(Some(&json!(false)), &doc), Ok(SunChoice::Off)));

        // Default string
        assert!(matches!(parse_sun(Some(&json!("default")), &doc), Ok(SunChoice::Default)));

        // Invalid string
        assert!(parse_sun(Some(&json!("invalid")), &doc).is_err());

        // Object without site
        let sun_obj = json!({"date": "2026-06-21", "time": "12:00"});
        assert!(parse_sun(Some(&sun_obj), &doc).is_err());

        // Object with site
        doc.arch.site = Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.05, ..Default::default() });
        let res = parse_sun(Some(&sun_obj), &doc);
        assert!(matches!(res, Ok(SunChoice::Dir(_))));

        // Below horizon
        let night = json!({"date": "2026-06-21", "time": "02:00"});
        let res = parse_sun(Some(&night), &doc);
        assert!(matches!(res, Ok(SunChoice::Dir(_)))); // Accepted, elevation checked later or reported

        // Invalid date/time
        assert!(parse_sun(Some(&json!({"date": "invalid", "time": "12:00"})), &doc).is_err());
        assert!(parse_sun(Some(&json!({"date": "2026-06-21", "time": "invalid"})), &doc).is_err());
        assert!(parse_sun(Some(&json!({"date": "2026-06-21"})), &doc).is_err());
        assert!(parse_sun(Some(&json!({"time": "12:00"})), &doc).is_err());
    }

    #[test]
    fn parse_samples_edge_cases() {
        // Empty
        assert_eq!(parse_samples(None).unwrap().len(), 0);
        assert_eq!(parse_samples(Some(&json!([]))).unwrap().len(), 0);

        // Valid
        let samples = json!([[0.0, 0.0, 0.0], [1.0, 2.0, 3.0]]);
        assert_eq!(parse_samples(Some(&samples)).unwrap().len(), 2);

        // Too many
        let many: Vec<Value> = (0..65).map(|_| json!([0.0, 0.0, 0.0])).collect();
        assert!(parse_samples(Some(&json!(many))).is_err());

        // Invalid elements
        assert!(parse_samples(Some(&json!([[0.0, 0.0]]))).is_err());
        assert!(parse_samples(Some(&json!([[0.0, 0.0, 0.0, 0.0]]))).is_err());
        assert!(parse_samples(Some(&json!(["a", 0.0, 0.0]))).is_err());
        assert!(parse_samples(Some(&json!([[0.0, 0.0, 0.0], [0.0, 0.0, "b"]]))).is_err());

        // Non-finite
        assert!(parse_samples(Some(&json!([[f64::NAN, 0.0, 0.0]]))).is_err());
        assert!(parse_samples(Some(&json!([[0.0, f64::INFINITY, 0.0]]))).is_err());
    }

    #[test]
    fn parse_albedo_edge_cases() {
        let d = Drawing::new_metric();

        // Valid
        assert_eq!(build_request(&d, &json!({"albedo": 0.5})).unwrap().albedo, Some(0.5));
        assert_eq!(build_request(&d, &json!({"albedo": 0.0001})).unwrap().albedo, Some(0.0001));
        assert_eq!(build_request(&d, &json!({"albedo": 0.9999})).unwrap().albedo, Some(0.9999));

        // Invalid
        assert!(build_request(&d, &json!({"albedo": 0.0})).is_err());
        assert!(build_request(&d, &json!({"albedo": 1.0})).is_err());
        assert!(build_request(&d, &json!({"albedo": -0.1})).is_err());
        assert!(build_request(&d, &json!({"albedo": 1.1})).is_err());
        assert!(build_request(&d, &json!({"albedo": "0.5"})).is_err());
        assert!(build_request(&d, &json!({"albedo": null})).is_err());
        assert!(build_request(&d, &json!({"albedo": true})).is_err());
    }

    /// The path tracer draws no style. A request that names a drawing style gets it whatever technique the
    /// camera or the drawing was saved with; one that asks for the path tracer too is told what it gets.
    #[test]
    fn a_drawing_style_is_drawn_whatever_the_saved_technique() {
        let mut d = Drawing::new_metric();
        d.arch.look.technique = Technique::Photoreal;
        for style in DRAWING_STYLES {
            for technique in [Technique::Path, Technique::Photoreal] {
                d.arch.look.technique = technique;
                let r = build_request(&d, &json!({"style": style})).unwrap();
                assert!(!r.final_render && r.style == style, "{style}, {technique:?}");
            }
            assert!(STYLE_NAMES.split(", ").any(|name| name == style), "{style}");
        }
        assert!(build_request(&d, &json!({"style": "clay"})).unwrap().final_render, "the other styles do not");
        let warned = |params: Value, mode: &str| {
            let request = build_request(&d, &params).unwrap();
            let mut reply = json!({"finalMode": mode});
            finish_reply(&mut reply, &request);
            (request.final_render && request.final_mode == FinalMode::Path, reply["warnings"].to_string().contains("no style"))
        };
        for more in [json!({"final": true}), json!({"final": "path"}), json!({"technique": "path"}), json!({"rung": 3})] {
            let mut params = more.clone();
            params["style"] = json!("watercolor");
            assert_eq!(warned(params, "path"), (true, true), "{more}");
        }
        assert_eq!(warned(json!({"style": "watercolor", "final": "path"}), "raster"), (true, false), "without compute shaders it is drawn");
        assert_eq!(warned(json!({"style": "watercolor", "final": "raster"}), "raster"), (false, false));
        assert_eq!(warned(json!({"style": "clay", "final": "path"}), "path"), (true, false));
    }

    /// A technique picks the style and the Finalize mode the request leaves unnamed; an explicit
    /// `style` or `final` always wins, and `photoreal` is a path technique.
    #[test]
    fn technique_yields_to_explicit_style_and_final() {
        let d = Drawing::new_metric();
        let r = build_request(&d, &json!({"technique": "photoreal"})).unwrap();
        assert!(r.final_render, "photoreal path-traces without `final`");
        assert_eq!(r.final_mode, FinalMode::Path);
        assert_eq!(r.style, "shaded");

        // An explicit style survives the technique.
        let r = build_request(&d, &json!({"technique": "path", "style": "clay"})).unwrap();
        assert!(r.final_render && r.final_mode == FinalMode::Path);
        assert_eq!(r.style, "clay");

        // An explicit `final` survives it too.
        let r = build_request(&d, &json!({"technique": "path", "final": "raster"})).unwrap();
        assert!(r.final_render && r.final_mode == FinalMode::Raster);
        let r = build_request(&d, &json!({"technique": "technical", "final": true})).unwrap();
        assert!(r.final_render && r.final_mode == FinalMode::Path && r.style == "technical");

        // A technique the look does not know is refused, never defaulted.
        assert!(build_request(&d, &json!({"technique": "glossy"})).is_err());
    }
}
