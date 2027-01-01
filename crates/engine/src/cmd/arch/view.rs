//! Architecture 3D view commands.
//!
//! `view3d` builds and reports the architectural 3D scene. `camera`
//! validates and echoes the orbit camera parameters used by the 3D pane.

use super::level_ref::level_named;
use serde_json::{Map, Value, json};

use cadcraft_doc::arch::{ArchModel, Camera3d, CameraKind};
use cadcraft_doc::{EntityKind, Line};
use cadcraft_geom::Vec2;

use super::look::{LOOK_KEYS, apply_look_params, apply_look_params_with, effective_look};
use super::render::{PICTURE_KEYS, apply_picture_params, picture_json};
use crate::{
    Accept, EngineError, Input, Interactive, Prompt, Session, Step,
    cmd::{CommandSpec, bad},
};

/// Largest accepted orbit distance, in metres (matches the 3D pane's limit).
const MAX_DISTANCE: f64 = 1_000_000.0;
/// Walkthrough inputs at or beyond this magnitude are refused.
const MAX_WALK: f64 = 1e6;
/// Eye height above the active level of a camera placed by clicks, in metres.
const EYE_HEIGHT: f64 = 1.6;

/// `view3d`, `camera` and `walkthrough` command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("view3d", "3D View", run_view3d).menu(&["Architecture", "Views and Sheets", "3D View"]).noundo(),
        CommandSpec::new("camera", "Camera", run_camera).interactive(|_| Ok(Box::new(CameraM::default()))),
        CommandSpec::new("camera.use", "Use Camera", run_camera_use),
        CommandSpec::new("camera.delete", "Delete Camera", run_camera_delete),
        CommandSpec::new("camera.list", "List Cameras", |s, _| cameras_json(s)).noundo(),
        CommandSpec::new("camera.reset", "Reset Camera", run_camera_reset),
        CommandSpec::new("camera.orbit", "Orbit Camera", run_camera_orbit),
        CommandSpec::new("camera.edit", "Edit Camera", run_camera_edit),
        CommandSpec::new("walkthrough", "Walkthrough", run_walkthrough).menu(&["Architecture", "Views and Sheets", "Walkthrough"]).noundo(),
    ]
}

/// Build the 3D scene from the arch model and report its state.
///
/// Returns `{"ok":true,"meshes":N,"revision":rev}`. When the drawing carries
/// no arch walls, `meshes` is 0. The full scene build is deferred to the
/// render3d pane which re-renders when the revision changes.
fn run_view3d(s: &mut Session, _params: &Value) -> Result<Value, EngineError> {
    let doc = s.doc()?;
    let revision = doc.arch_revision;
    // Count meshes by building the scene (empty ArchModel yields 0).
    let meshes: usize = {
        let arch = &doc.arch;
        if arch.walls.is_empty() { 0 } else { cadcraft_arch3d::build(arch).meshes.len() }
    };
    Ok(json!({ "ok": true, "meshes": meshes, "revision": revision }))
}

/// `camera.use {name}`: make a camera the active one.
fn run_camera_use(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let name = known_camera("camera.use", s, params)?;
    let doc = s.doc_mut()?;
    doc.arch.active_camera = Some(name);
    doc.touch_arch();
    cameras_json(s)
}

/// `camera.delete {name}`.
fn run_camera_delete(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let name = known_camera("camera.delete", s, params)?;
    let doc = s.doc_mut()?;
    doc.arch.remove_camera(&name);
    doc.touch_arch();
    cameras_json(s)
}

/// The camera `name` names, which must be there.
fn known_camera(cmd: &str, s: &Session, params: &Value) -> Result<String, EngineError> {
    let name = name_param(cmd, params)?;
    match s.doc()?.arch.camera_by_name(&name) {
        Some(_) => Ok(name),
        None => Err(bad(cmd, format!("no camera named `{name}`"))),
    }
}

/// The required `name` of a camera.
fn name_param(cmd: &str, params: &Value) -> Result<String, EngineError> {
    match params.get("name").and_then(Value::as_str) {
        Some(n) if !n.trim().is_empty() => Ok(n.to_string()),
        _ => Err(bad(cmd, "`name` must be a non-empty camera name")),
    }
}

/// An optional finite number.
fn opt_f64(params: &Value, key: &str) -> Result<Option<f64>, EngineError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite()).map(Some).ok_or_else(|| bad("camera", format!("`{key}` must be a finite number"))),
    }
}

/// An optional array of exactly `N` finite numbers.
fn opt_vec<const N: usize>(params: &Value, key: &str) -> Result<Option<[f64; N]>, EngineError> {
    let Some(v) = params.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let msg = || bad("camera", format!("`{key}` must be an array of {N} finite numbers"));
    let a = v.as_array().filter(|a| a.len() == N).ok_or_else(msg)?;
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(a) {
        *o = x.as_f64().filter(|n| n.is_finite()).ok_or_else(msg)?;
    }
    Ok(Some(out))
}

/// `camera {name}`: store a new camera and make it active; a name that is taken is refused.
fn run_camera(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let name = name_param("camera", params)?;
    let kind = match params.get("kind") {
        None | Some(Value::Null) => CameraKind::Orbit,
        Some(Value::String(k)) if k == "orbit" => CameraKind::Orbit,
        Some(Value::String(k)) if k == "full" => CameraKind::Full,
        Some(Value::String(k)) if k == "overview" => CameraKind::Overview,
        Some(v) => return Err(bad("camera", format!("`kind` must be \"orbit\", \"full\" or \"overview\", not {v}"))),
    };
    let mut cam = Camera3d { name, kind, ..Default::default() };
    // Reset optional fields to None to avoid inheriting invalid defaults (e.g. NaN)
    cam.target = None;
    cam.azimuth_deg = None;
    cam.elevation_deg = None;
    cam.distance = None;
    cam.fov_deg = None;
    cam.eye = None;
    cam.eye_height = None;
    cam.light_set = None;

    if let Some(t) = opt_vec::<3>(params, "target")? {
        cam.target = Some(t);
    }
    if let Some(a) = opt_f64(params, "azimuth")? {
        cam.azimuth_deg = Some(a);
    }
    if let Some(e) = opt_f64(params, "elevation")? {
        if !(-89.0..=89.0).contains(&e) {
            return Err(bad("camera", "`elevation` must be within [-89, 89] degrees"));
        }
        cam.elevation_deg = Some(e);
    }
    if let Some(d) = opt_f64(params, "distance")? {
        if !(d > 0.0 && d <= MAX_DISTANCE) {
            return Err(bad("camera", format!("`distance` must be in (0, {MAX_DISTANCE}]")));
        }
        cam.distance = Some(d);
    }
    let eye_param = params.get("eye").filter(|v| !v.is_null());
    let eye_3d: Option<[f64; 3]>;
    let eye_2d: Option<[f64; 2]>;

    if let Some(v) = eye_param {
        let a = v.as_array().ok_or_else(|| bad("camera", "`eye` must be an array"))?;
        if a.len() == 3 {
            let mut e = [0.0; 3];
            for (o, x) in e.iter_mut().zip(a) {
                *o = x.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("camera", "`eye` components must be finite numbers"))?;
            }
            eye_3d = Some(e);
            eye_2d = None;
        } else if a.len() == 2 {
            let mut e = [0.0; 2];
            for (o, x) in e.iter_mut().zip(a) {
                *o = x.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("camera", "`eye` components must be finite numbers"))?;
            }
            eye_2d = Some(e);
            eye_3d = None;
        } else {
            return Err(bad("camera", "`eye` must be an array of 2 or 3 finite numbers"));
        }
    } else {
        eye_3d = None;
        eye_2d = None;
    }

    let eye_height_param = opt_f64(params, "eyeHeight")?;

    if let Some(e) = eye_3d {
        if kind != CameraKind::Full {
            return Err(bad("camera", "`eye` with 3 components requires `kind`: \"full\""));
        }
        if eye_height_param.is_some() {
            return Err(bad("camera", "`eye` with 3 components cannot be combined with `eyeHeight`"));
        }
        cam.eye = Some([e[0], e[1]]);
        cam.eye_height = Some(e[2]);
    } else if let Some(e) = eye_2d {
        cam.eye = Some(e);
        if let Some(h) = eye_height_param {
            cam.eye_height = Some(h);
        }
    } else if let Some(h) = eye_height_param {
        cam.eye_height = Some(h);
    } else if kind != CameraKind::Full {
        // Ensure orbit cameras without explicit eye have no eye stored,
        // overriding any default from Camera3d::default().
        cam.eye = None;
        cam.eye_height = None;
    }

    if let Some(f) = opt_f64(params, "fov")? {
        if !(f > 0.0 && f < 180.0) {
            return Err(bad("camera", "`fov` must be within (0, 180) degrees"));
        }
        cam.fov_deg = Some(f);
    }
    if let Some(v) = params.get("level").filter(|v| !v.is_null()) {
        if kind != CameraKind::Overview {
            return Err(bad("camera", format!("`level` needs `kind`: \"overview\" (got {v})")));
        }
        cam.level = Some(level_named("camera", "level", &s.doc()?.arch, v)?);
    }
    if let Some(v) = params.get("lowerLevels").filter(|v| !v.is_null()) {
        if kind != CameraKind::Overview {
            return Err(bad("camera", format!("`lowerLevels` needs `kind`: \"overview\" (got {v})")));
        }
        cam.lower_levels = Some(v.as_bool().ok_or_else(|| bad("camera", format!("`lowerLevels` must be true or false, not {v}")))?);
    }
    if kind == CameraKind::Overview {
        // The overview pose is an orbit; the target and distance are fitted at render time when absent.
        cam.azimuth_deg.get_or_insert(30.0);
        cam.elevation_deg.get_or_insert(50.0);
    }
    if kind == CameraKind::Orbit {
        if cam.azimuth_deg.is_none() {
            return Err(bad("camera", "an `orbit` camera needs `azimuth`"));
        }
        if cam.elevation_deg.is_none() {
            cam.elevation_deg = Some(30.0);
        }
        if cam.distance.is_none() {
            cam.distance = Some(10.0);
        }
    }
    if kind == CameraKind::Full {
        if eye_3d.is_none() && eye_2d.is_none() {
            return Err(bad("camera", "a `full` camera needs `eye`"));
        }
        let e = cam.eye.ok_or_else(|| bad("camera", "a `full` camera needs `eye`"))?;
        let t = cam.target.unwrap_or([0.0; 3]);
        if e == [t[0], t[1]] {
            return Err(bad("camera", "`eye` must differ from `target`"));
        }
    }
    // The camera keeps its look: the effective global look (with the backdrop) under this call's
    // own look keys, stored complete so later global changes never reach it.
    let mut look = effective_look(&s.doc()?.arch, None);
    apply_look_params_with("camera", params, &s.doc()?.arch, &mut look, false, true)?;
    cam.light_set = look.light_set.clone();
    cam.look = Some(look);
    apply_picture_params("camera", params, &mut cam.picture)?;
    cam.saved = Some(Box::new(cam.clone()));
    let name = cam.name.clone();
    let doc = s.doc_mut()?;
    doc.arch.set_camera(cam).map_err(|e| bad("camera", format!("cannot save camera: {e}")))?;
    doc.arch.active_camera = Some(name);
    doc.touch_arch();
    cameras_json(s)
}

/// The pose keys `camera.edit` reads.
const POSE_KEYS: &[&str] = &["target", "azimuth", "elevation", "distance", "eye", "eyeHeight", "fov", "level", "lowerLevels"];

/// The camera a `camera.*` command acts on: `name`, else the active camera.
fn target_camera(cmd: &str, s: &Session, params: &Value) -> Result<String, EngineError> {
    let arch = &s.doc()?.arch;
    let name = match params.get("name") {
        None | Some(Value::Null) => arch.active_camera.clone().ok_or_else(|| bad(cmd, "no `name` given and no active camera"))?,
        Some(Value::String(n)) if !n.trim().is_empty() => n.trim().to_string(),
        Some(v) => return Err(bad(cmd, format!("`name` must be a camera name, not {v}"))),
    };
    if arch.camera_by_name(&name).is_none() {
        return Err(bad(cmd, format!("no camera named `{name}`")));
    }
    Ok(name)
}

/// A finite number the command was given, else a refusal naming the key and value.
fn num_key(cmd: &str, params: &Value, key: &str) -> Result<Option<f64>, EngineError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number, not {v}"))),
    }
}

/// Write `cam` back over the camera of the same name (undoable; the caller validated it).
fn store_camera(s: &mut Session, cam: Camera3d) -> Result<Value, EngineError> {
    let doc = s.doc_mut()?;
    let Some(slot) = doc.arch.cameras.iter_mut().find(|c| c.name == cam.name) else {
        return Err(bad("camera", format!("no camera named `{}`", cam.name)));
    };
    *slot = cam;
    doc.touch_arch();
    cameras_json(s)
}

/// `camera.reset`: the live camera returns to its saved pose and look.
fn run_camera_reset(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let name = target_camera("camera.reset", s, params)?;
    let Some(cam) = s.doc()?.arch.camera_by_name(&name).cloned() else {
        return Err(bad("camera.reset", format!("no camera named `{name}`")));
    };
    let Some(saved) = cam.saved.clone() else {
        return Err(bad("camera.reset", format!("camera `{name}` has no saved state")));
    };
    let mut live = *saved;
    live.name = cam.name.clone();
    live.saved = cam.saved;
    store_camera(s, live)
}

/// `camera.orbit`: change the live pose by deltas.
fn run_camera_orbit(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    const CMD: &str = "camera.orbit";
    let name = target_camera(CMD, s, params)?;
    let (daz, del) = (num_key(CMD, params, "azimuthBy")?, num_key(CMD, params, "elevationBy")?);
    let factor = match num_key(CMD, params, "distanceFactor")? {
        Some(f) if f <= 0.0 => return Err(bad(CMD, format!("`distanceFactor` must be greater than 0, not {f}"))),
        f => f,
    };
    if daz.is_none() && del.is_none() && factor.is_none() {
        return Err(bad(CMD, "nothing to change: give `azimuthBy`, `elevationBy` or `distanceFactor`"));
    }
    let Some(mut cam) = s.doc()?.arch.camera_by_name(&name).cloned() else {
        return Err(bad(CMD, format!("no camera named `{name}`")));
    };
    let scaled = |d: f64, f: f64| -> Result<f64, EngineError> {
        let n = d * f;
        if n.is_finite() && n > 0.0 && n <= MAX_DISTANCE {
            Ok(n)
        } else {
            Err(bad(CMD, format!("`distanceFactor` {f} takes the distance outside (0, {MAX_DISTANCE}]")))
        }
    };
    let (daz, del) = (daz.unwrap_or(0.0), del.unwrap_or(0.0));
    if cam.kind == CameraKind::Full {
        // Rotate the eye about the target around +Z and pitch it; scale its distance.
        let t = cam.target.unwrap_or([0.0; 3]);
        let e = cam.eye.unwrap_or([0.0, -10.0]);
        let v = [e[0] - t[0], e[1] - t[1], cam.eye_height.unwrap_or(1.6) - t[2]];
        let r = v[0].hypot(v[1]);
        let dist = (r * r + v[2] * v[2]).sqrt();
        if dist <= 0.0 {
            return Err(bad(CMD, format!("camera `{name}` has its eye on its target")));
        }
        let yaw = v[1].atan2(v[0]) + daz.to_radians();
        let pitch = (v[2].atan2(r).to_degrees() + del).clamp(-89.0, 89.0).to_radians();
        let dist = match factor {
            Some(f) => scaled(dist, f)?,
            None => dist,
        };
        let (cp, sp) = (pitch.cos(), pitch.sin());
        let eye = [t[0] + dist * cp * yaw.cos(), t[1] + dist * cp * yaw.sin(), t[2] + dist * sp];
        if !eye.iter().all(|x| x.is_finite()) {
            return Err(bad(CMD, "the new eye is not finite"));
        }
        cam.eye = Some([eye[0], eye[1]]);
        cam.eye_height = Some(eye[2]);
    } else {
        let az = cam.azimuth_deg.unwrap_or(if cam.kind == CameraKind::Overview { 30.0 } else { 0.0 }) + daz;
        let el = cam.elevation_deg.unwrap_or(if cam.kind == CameraKind::Overview { 50.0 } else { 30.0 }) + del;
        if !az.is_finite() || !el.is_finite() {
            return Err(bad(CMD, "the new angles are not finite"));
        }
        cam.azimuth_deg = Some(az);
        cam.elevation_deg = Some(el.clamp(-89.0, 89.0));
        if let Some(f) = factor {
            let Some(d) = cam.distance else {
                return Err(bad(CMD, format!("camera `{name}` has no distance yet (an overview fits it at render time): set one with camera.edit")));
            };
            cam.distance = Some(scaled(d, f)?);
        }
    }
    store_camera(s, cam)
}

/// `camera.edit`: apply pose and look keys to the live camera, then save the live camera.
fn run_camera_edit(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    const CMD: &str = "camera.edit";
    let name = target_camera(CMD, s, params)?;
    // A new name is the one change of a command that touches every sheet that shows this camera.
    let renamed = params.get("rename").is_some();
    let viewed = POSE_KEYS.iter().chain(LOOK_KEYS).any(|k| params.get(*k).is_some());
    if !viewed && !renamed && !PICTURE_KEYS.iter().any(|k| params.get(*k).is_some()) {
        return Err(bad(
            CMD,
            "nothing to change: give pose keys (target, azimuth, elevation, distance, eye, eyeHeight, fov, level, lowerLevels), a new name, look \
             keys or picture keys (size, spp, bounces, denoise)",
        ));
    }
    let doc = s.doc()?;
    let Some(mut cam) = doc.arch.camera_by_name(&name).cloned() else {
        return Err(bad(CMD, format!("no camera named `{name}`")));
    };
    // The new name, looked for before the first change: another camera may not have it.
    let new_name = match params.get("rename").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => {
            let text = v.as_str().ok_or_else(|| bad(CMD, format!("`rename` must be a camera name, not {v}")))?;
            let text = text.trim();
            if text.is_empty() {
                return Err(bad(CMD, "`rename` must be a non-empty camera name"));
            }
            if doc.arch.cameras.iter().any(|c| c.name == text) {
                return Err(bad(CMD, format!("there is a camera `{text}` already")));
            }
            Some(text.to_string())
        }
    };
    apply_picture_params(CMD, params, &mut cam.picture)?;
    if !viewed && new_name.is_none() {
        // The picture settings alone: a view that was turned and not saved stays that way.
        if let Some(saved) = cam.saved.as_mut() {
            saved.picture = cam.picture;
        }
        return store_camera(s, cam);
    }
    if let Some(t) = opt_vec::<3>(params, "target")? {
        cam.target = Some(t);
    }
    if let Some(a) = num_key(CMD, params, "azimuth")? {
        cam.azimuth_deg = Some(a);
    }
    if let Some(e) = num_key(CMD, params, "elevation")? {
        if !(-89.0..=89.0).contains(&e) {
            return Err(bad(CMD, format!("`elevation` must be within [-89, 89] degrees, not {e}")));
        }
        cam.elevation_deg = Some(e);
    }
    if let Some(d) = num_key(CMD, params, "distance")? {
        if !(d > 0.0 && d <= MAX_DISTANCE) {
            return Err(bad(CMD, format!("`distance` must be in (0, {MAX_DISTANCE}], not {d}")));
        }
        cam.distance = Some(d);
    }
    if let Some(v) = params.get("eye").filter(|v| !v.is_null()) {
        let nums: Option<Vec<f64>> = v.as_array().and_then(|a| a.iter().map(|x| x.as_f64().filter(|n| n.is_finite())).collect());
        match nums.as_deref() {
            Some([x, y]) => cam.eye = Some([*x, *y]),
            Some([x, y, z]) if cam.kind == CameraKind::Full => {
                cam.eye = Some([*x, *y]);
                cam.eye_height = Some(*z);
            }
            _ => return Err(bad(CMD, format!("`eye` must be [x, y] (or [x, y, z] on a full camera), not {v}"))),
        }
    }
    if let Some(h) = num_key(CMD, params, "eyeHeight")? {
        cam.eye_height = Some(h);
    }
    if let Some(f) = num_key(CMD, params, "fov")? {
        if !(f > 0.0 && f < 180.0) {
            return Err(bad(CMD, format!("`fov` must be within (0, 180) degrees, not {f}")));
        }
        cam.fov_deg = Some(f);
    }
    if let Some(v) = params.get("level").filter(|v| !v.is_null()) {
        if cam.kind != CameraKind::Overview {
            return Err(bad(CMD, format!("`level` needs an overview camera (got {v})")));
        }
        cam.level = Some(level_named(CMD, "level", &doc.arch, v)?);
    }
    if let Some(v) = params.get("lowerLevels").filter(|v| !v.is_null()) {
        if cam.kind != CameraKind::Overview {
            return Err(bad(CMD, format!("`lowerLevels` needs an overview camera (got {v})")));
        }
        cam.lower_levels = Some(v.as_bool().ok_or_else(|| bad(CMD, format!("`lowerLevels` must be true or false, not {v}")))?);
    }
    if cam.kind == CameraKind::Full {
        let (e, t) = (cam.eye.unwrap_or([0.0; 2]), cam.target.unwrap_or([0.0; 3]));
        if e == [t[0], t[1]] {
            return Err(bad(CMD, "`eye` must differ from `target`"));
        }
    }
    let mut look = effective_look(&doc.arch, Some(&cam));
    apply_look_params(CMD, params, &doc.arch, &mut look, false)?;
    cam.light_set = look.light_set.clone();
    cam.look = Some(look);
    cam.saved = None;
    cam.saved = Some(Box::new(cam.clone()));
    let Some(new_name) = new_name else {
        return store_camera(s, cam);
    };
    // The 3D pane loads its camera by name, so the camera keeps its place in the list and its pose
    // field for field, and only the name moves — with the active camera, every sheet that shows it
    // and the camera a picture was taken with.
    let old = cam.name.clone();
    cam.name = new_name.clone();
    if let Some(saved) = cam.saved.as_mut() {
        saved.name = new_name.clone();
    }
    let doc = s.doc_mut()?;
    let Some(slot) = doc.arch.cameras.iter_mut().find(|c| c.name == old) else {
        return Err(bad(CMD, format!("no camera named `{old}`")));
    };
    *slot = cam;
    doc.arch.active_camera = Some(new_name.clone());
    for sheet in doc.arch.sheets.iter_mut() {
        for view in sheet.views.iter_mut() {
            if let Some(cadcraft_doc::arch::SheetSource::Camera { name }) = view.source.as_mut() {
                if name == &old {
                    *name = new_name.clone();
                }
            }
            if let Some(taken) = view.taken.as_mut() {
                if taken.name == old {
                    taken.name = new_name.clone();
                }
            }
        }
    }
    doc.touch_arch();
    cameras_json(s)
}

/// What the running `camera` tool is asking for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    Points,
    Name,
    Height,
    Lens,
}

/// The `camera` tool: a click where the camera stands, a click on what it looks at, then Enter
/// saves it (keywords `Name`, `Height`, `Lens`) through the JSON `camera` command.
struct CameraM {
    ask: Ask,
    eye: Option<Vec2>,
    target: Option<Vec2>,
    /// The typed name; `None` takes the first free `Camera <n>`.
    name: Option<String>,
    /// Eye height above the floor under it, in metres.
    height: f64,
    /// Field of view in degrees; `None` leaves the command's default.
    fov: Option<f64>,
}

impl Default for CameraM {
    fn default() -> Self {
        CameraM { ask: Ask::Points, eye: None, target: None, name: None, height: EYE_HEIGHT, fov: None }
    }
}

/// The first `Camera <n>` no saved camera has. The search is bounded so it cannot loop for ever.
fn free_name(arch: &ArchModel) -> String {
    let mut n = 1_usize;
    while n < usize::MAX {
        let name = format!("Camera {n}");
        if arch.camera_by_name(&name).is_none() {
            return name;
        }
        n += 1;
    }
    format!("Camera {}", usize::MAX)
}

/// A refusal as a re-prompt message (no `invalid parameters for` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

impl CameraM {
    /// The `camera` params for the two clicked points: a level `full` camera.
    fn params(&self, arch: &ArchModel) -> Option<Value> {
        let (eye, target) = (self.eye?, self.target?);
        let level = arch.plan_level.and_then(|i| arch.level(i)).or_else(|| arch.levels.first());
        let z = level.map_or(0.0, |l| cadcraft_arch::floor::floor_at(arch, l.index, eye)) + self.height;
        let mut params = Map::new();
        params.insert("name".to_string(), json!(self.name.clone().unwrap_or_else(|| free_name(arch))));
        params.insert("kind".to_string(), json!("full"));
        params.insert("eye".to_string(), json!([eye.x, eye.y, z]));
        params.insert("target".to_string(), json!([target.x, target.y, z]));
        if let Some(fov) = self.fov {
            params.insert("fov".to_string(), json!(fov));
        }
        Some(Value::Object(params))
    }

    /// Take the answer to the `Name`, `Height` or `Lens` question; Enter keeps the current value.
    fn answer(&mut self, s: &mut Session, i: Input) -> Result<Step, EngineError> {
        let text = match i {
            Input::Text(t) | Input::Keyword(t) => t.trim().to_string(),
            Input::Enter => String::new(),
            _ => return Ok(Step::Continue),
        };
        if !text.is_empty() {
            let number = text.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
            match self.ask {
                Ask::Name => {
                    if s.doc()?.arch.camera_by_name(&text).is_some() {
                        return Err(EngineError::Other(format!("A camera named `{text}` already exists.")));
                    }
                    self.name = Some(text);
                }
                Ask::Height => {
                    self.height = number.filter(|v| *v < MAX_WALK).ok_or_else(|| EngineError::Other("Enter a height above zero.".into()))?;
                }
                Ask::Lens => {
                    let fov = number.filter(|v| *v < 180.0);
                    self.fov = Some(fov.ok_or_else(|| EngineError::Other("Enter an angle between 0 and 180 degrees.".into()))?);
                }
                Ask::Points => {}
            }
        }
        self.ask = Ask::Points;
        Ok(Step::Continue)
    }
}

impl Interactive for CameraM {
    fn name(&self) -> &'static str {
        "camera"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let message = match (self.ask, self.eye, self.target) {
            (Ask::Name, ..) => {
                let name = self.name.clone().or_else(|| s.doc().ok().map(|d| free_name(&d.arch)));
                return Prompt::new("Enter camera name", Accept::TEXT).default(name.unwrap_or_default());
            }
            (Ask::Height, ..) => return Prompt::new("Enter eye height above the level", Accept::NUMBER).default(self.height.to_string()),
            (Ask::Lens, ..) => {
                let p = Prompt::new("Enter field of view in degrees", Accept::NUMBER);
                return match self.fov {
                    Some(f) => p.default(f.to_string()),
                    None => p,
                };
            }
            (Ask::Points, None, _) => "Specify where the camera stands",
            (Ask::Points, Some(_), None) => "Specify what the camera looks at",
            (Ask::Points, Some(_), Some(_)) => "Press Enter to save the camera",
        };
        Prompt::new(message, Accept::POINT).kw(&["Name", "Height", "Lens"]).base_opt(self.eye.filter(|_| self.target.is_none()))
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, EngineError> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        if self.ask != Ask::Points {
            return self.answer(s, i);
        }
        // Keywords may be typed as text, and a blank line is Enter.
        let i = match i {
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) => match self.prompt(s).match_keyword(&t) {
                Some(k) => Input::Keyword(k),
                None => Input::Text(t),
            },
            other => other,
        };
        match i {
            Input::Point(p) if p.is_finite() => match self.eye {
                None => self.eye = Some(p),
                Some(eye) if eye.near(p, 1e-6) => {
                    return Err(EngineError::Other("The camera must look at a point away from where it stands.".into()));
                }
                Some(_) => self.target = Some(p),
            },
            Input::Keyword(k) if k.eq_ignore_ascii_case("Name") => self.ask = Ask::Name,
            Input::Keyword(k) if k.eq_ignore_ascii_case("Height") => self.ask = Ask::Height,
            Input::Keyword(k) if k.eq_ignore_ascii_case("Lens") => self.ask = Ask::Lens,
            Input::Enter => {
                let Some(params) = self.params(&s.doc()?.arch) else {
                    return Err(EngineError::Other("Click where the camera stands and what it looks at first.".into()));
                };
                return s.execute("camera", &params).map(|_| Step::Done).map_err(retry);
            }
            _ => {}
        }
        Ok(Step::Continue)
    }

    /// The line of sight and the two edges of the view.
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let Some(eye) = self.eye else { return Vec::new() };
        let sight = self.target.unwrap_or(cursor) - eye;
        if !sight.is_finite() || eye.near(eye + sight, 1e-6) {
            return Vec::new();
        }
        let half = (self.fov.unwrap_or(60.0) / 2.0).to_radians();
        [0.0, half, -half]
            .into_iter()
            .map(|a| {
                let (sin, cos) = a.sin_cos();
                let end = eye + Vec2::new(sight.x * cos - sight.y * sin, sight.x * sin + sight.y * cos);
                EntityKind::Line(Line { a: eye.to3(0.0), b: end.to3(0.0) })
            })
            .collect()
    }
}

/// `{"ok":true,"cameras":[…],"active":name|null}` for the current drawing.
fn cameras_json(s: &Session) -> Result<Value, EngineError> {
    let arch = &s.doc()?.arch;
    let cams: Vec<Value> = arch
        .cameras
        .iter()
        .map(|c| {
            let kind = match c.kind {
                CameraKind::Full => "full",
                CameraKind::Overview => "overview",
                _ => "orbit",
            };
            let eye = if c.kind == CameraKind::Full {
                match (c.eye, c.eye_height) {
                    (Some([x, y]), Some(z)) => json!([x, y, z]),
                    (Some([x, y]), None) => json!([x, y, 0.0]),
                    _ => json!(null),
                }
            } else {
                json!(c.eye)
            };
            let mut camera = json!({
                "name": c.name,
                "kind": kind,
                "target": c.target.unwrap_or([0.0, 0.0, 0.0]),
                "azimuth": c.azimuth_deg,
                "elevation": c.elevation_deg,
                "distance": c.distance,
                "eye": eye,
                "eyeHeight": c.eye_height,
                "fov": c.fov_deg,
                "lightSet": c.light_set,
                "level": c.level,
                "lowerLevels": c.lower_levels,
                "look": c.look.as_ref().map_or(Value::Null, super::look::describe_look),
            });
            if let Some(m) = camera.as_object_mut() {
                picture_json(&c.picture, m);
            }
            camera
        })
        .collect();
    Ok(json!({ "ok": true, "cameras": cams, "active": arch.active_camera }))
}

/// A finite number with magnitude below [`MAX_WALK`]; `default` when absent.
fn walk_num(params: &Value, key: &str, default: Option<f64>) -> Result<f64, EngineError> {
    let v = match params.get(key) {
        None | Some(Value::Null) => default.ok_or_else(|| bad("walkthrough", format!("`{key}` is required")))?,
        Some(v) => v.as_f64().ok_or_else(|| bad("walkthrough", format!("`{key}` must be a number")))?,
    };
    if !v.is_finite() || v.abs() >= MAX_WALK {
        return Err(bad("walkthrough", format!("`{key}` must be finite with magnitude below {MAX_WALK}")));
    }
    Ok(v)
}

/// Pure walkthrough calculator: move `forward`/`strafe` metres (times `step`)
/// from `eye` facing `yaw` (degrees, 0 = +Y, increasing toward +X), apply
/// `turn`, and return the new `eye` and normalised `yaw` in (-180, 180].
/// Never reads or writes the drawing.
fn run_walkthrough(_s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let eye = match params.get("eye").and_then(Value::as_array) {
        Some(a) if a.len() == 3 => {
            let mut e = [0.0; 3];
            for (o, x) in e.iter_mut().zip(a) {
                *o = x
                    .as_f64()
                    .filter(|n| n.is_finite() && n.abs() < MAX_WALK)
                    .ok_or_else(|| bad("walkthrough", "`eye` components must be finite numbers below 1e6"))?;
            }
            e
        }
        _ => return Err(bad("walkthrough", "`eye` must be an array of three numbers")),
    };
    let yaw = walk_num(params, "yaw", None)?;
    let forward = walk_num(params, "forward", Some(0.0))?;
    let strafe = walk_num(params, "strafe", Some(0.0))?;
    let turn = walk_num(params, "turn", Some(0.0))?;
    let step = walk_num(params, "step", Some(1.0))?;
    if !(step > 0.0 && step <= 100.0) {
        return Err(bad("walkthrough", "`step` must be in (0, 100]"));
    }
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (f, r) = (forward * step, strafe * step);
    let x = eye[0] + f * sy + r * cy;
    let y = eye[1] + f * cy - r * sy;
    let mut n = (yaw + turn) % 360.0;
    if n > 180.0 {
        n -= 360.0;
    } else if n <= -180.0 {
        n += 360.0;
    }
    Ok(json!({ "ok": true, "eye": [x, y, eye[2]], "yaw": n }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam_count(s: &Session) -> usize {
        s.doc().unwrap().arch.cameras.len()
    }

    /// Start the tool, click both points, press Enter.
    fn click_camera(s: &mut Session, eye: Vec2, target: Vec2) {
        s.start("camera").unwrap();
        s.input(Input::Point(eye)).unwrap();
        s.input(Input::Point(target)).unwrap();
        s.input(Input::Enter).unwrap();
    }

    #[test]
    fn camera_tool_saves_a_camera_from_two_clicks() {
        let mut s = Session::new();
        click_camera(&mut s, Vec2::new(12.0, 0.0), Vec2::new(12.0, 9.0));
        assert!(s.current_prompt().is_none());
        assert_eq!(cam_count(&s), 1);
        let cam = s.doc().unwrap().arch.cameras[0].clone();
        assert_eq!(cam.kind, CameraKind::Full);
        assert_eq!(cam.eye, Some([12.0, 0.0]));
        assert_eq!(cam.target.map(|t| [t[0], t[1]]), Some([12.0, 9.0]));
        s.execute("u", &json!({})).unwrap();
        assert_eq!(cam_count(&s), 0);

        // Enter too early and a second click on the first stay at the prompt; Escape saves nothing.
        s.start("camera").unwrap();
        let asks = |s: &Session| s.current_prompt().map(|p| p.message);
        s.input(Input::Enter).unwrap();
        assert_eq!(asks(&s).as_deref(), Some("Specify where the camera stands"));
        s.input(Input::Point(Vec2::new(1.0, 1.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 1.0))).unwrap();
        assert_eq!(asks(&s).as_deref(), Some("Specify what the camera looks at"));
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
        assert_eq!(cam_count(&s), 0);
    }

    #[test]
    fn camera_tool_defaults_its_name_and_eye_height() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "Camera 1", "azimuth": 0.0 })).unwrap();
        click_camera(&mut s, Vec2::new(0.0, 0.0), Vec2::new(0.0, 5.0));
        let floor = s.doc().unwrap().arch.levels.first().map_or(0.0, |l| l.elevation);
        let cam = s.doc().unwrap().arch.camera_by_name("Camera 2").cloned().unwrap();
        assert_eq!(cam.eye_height, Some(floor + EYE_HEIGHT));
        assert_eq!(cam.target.map(|t| t[2]), cam.eye_height);

        // The keywords change the name, the eye height and the lens.
        s.start("camera").unwrap();
        for (keyword, value) in [("Name", "Porch"), ("Height", "2.5"), ("Lens", "40")] {
            s.input(Input::Keyword(keyword.into())).unwrap();
            s.input(Input::Text(value.into())).unwrap();
        }
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let cam = s.doc().unwrap().arch.camera_by_name("Porch").cloned().unwrap();
        assert_eq!(cam.eye_height, Some(floor + 2.5));
        assert_eq!(cam.fov_deg, Some(40.0));
    }

    #[test]
    fn camera_tool_makes_the_camera_current() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "old", "azimuth": 0.0 })).unwrap();
        click_camera(&mut s, Vec2::new(12.0, 0.0), Vec2::new(12.0, 9.0));
        assert_eq!(s.doc().unwrap().arch.active_camera.as_deref(), Some("Camera 1"));
    }

    #[test]
    fn camera_save_list_use_and_delete() {
        let mut s = Session::new();
        let r = s.execute("camera", &json!({ "name": "front", "azimuth": 10.0, "distance": 20.0 })).unwrap();
        assert_eq!(r["active"], json!("front"));
        assert_eq!(r["cameras"][0]["distance"], json!(20.0));
        s.execute("camera", &json!({ "name": "plan", "kind": "full", "eye": [5.0, 5.0], "fov": 60.0 })).unwrap();
        let l = s.execute("camera.list", &json!({})).unwrap();
        assert_eq!(l["cameras"].as_array().unwrap().len(), 2);
        assert_eq!(l["cameras"][1]["kind"], json!("full"));
        assert_eq!(l["active"], json!("plan"));
        let u = s.execute("camera.use", &json!({ "name": "front" })).unwrap();
        assert_eq!(u["active"], json!("front"));
        assert!(s.execute("camera.use", &json!({ "name": "nope" })).is_err());
        let d = s.execute("camera.delete", &json!({ "name": "front" })).unwrap();
        assert_eq!(d["active"], json!(null));
        assert_eq!(cam_count(&s), 1);
        assert!(s.execute("camera.delete", &json!({ "name": "front" })).is_err());
        s.execute("u", &json!({})).unwrap();
        assert_eq!(cam_count(&s), 2);
    }

    #[test]
    fn camera_list_does_not_mutate_the_document() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        let rev = s.doc().unwrap().arch_revision;
        let cams = s.doc().unwrap().arch.cameras.clone();
        s.execute("camera.list", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch_revision, rev);
        assert_eq!(s.doc().unwrap().arch.cameras, cams);
    }

    #[test]
    fn a_cameras_light_set_applies_to_its_renders() {
        let mut s = Session::new();
        let mut doc = s.doc_mut().unwrap();
        doc.arch.lights.push(cadcraft_doc::arch::LightFixture::new(
            cadcraft_doc::arch::ArchId(0),
            "Recessed can",
            cadcraft_geom::Vec2::new(0.0, 0.0),
        ));
        doc.touch_arch();
        s.execute("lightset", &json!({ "name": "night", "lights": { "lf0": { "on": false, "brightness": 0.25 } } })).unwrap();
        s.execute("camera", &json!({ "name": "front", "azimuth": 0.0, "lightSet": "night" })).unwrap();
        let camera = s.doc().unwrap().arch.camera_by_name("front").unwrap();
        assert_eq!(camera.light_set.as_deref(), Some("night"));
        let set = s.doc().unwrap().arch.light_sets.iter().find(|set| set.name == "night").unwrap();
        assert!(!set.lights["lf0"].on);
    }

    #[test]
    fn camera_save_refuses_duplicate_and_non_finite() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        for p in [
            json!({ "name": "a" }),
            json!({ "name": "  " }),
            json!({ "name": "b", "distance": 0.0 }),
            json!({ "name": "b", "distance": 1e7 }),
            json!({ "name": "b", "elevation": 90.0 }),
            json!({ "name": "b", "fov": 180.0 }),
            json!({ "name": "b", "fov": 0.0 }),
            json!({ "name": "b", "azimuth": "x" }),
            json!({ "name": "b", "target": [1.0, "nan", 0.0] }),
            json!({ "name": "b", "kind": "full" }),
            json!({ "name": "b", "kind": "full", "eye": [0.0, 0.0] }),
            json!({ "name": "b", "kind": "weird" }),
        ] {
            let r = s.execute("camera", &p);
            assert!(matches!(r, Err(EngineError::BadParams { .. })), "{p:?} -> {r:?}");
        }
        assert_eq!(cam_count(&s), 1);
    }

    #[test]
    fn a_camera_without_a_name_is_refused() {
        let mut s = Session::new();
        for p in [json!({ "azimuth": 2.0 }), json!({ "name": null, "azimuth": 2.0 }), json!({ "name": " ", "azimuth": 2.0 })] {
            let e = s.execute("camera", &p).unwrap_err().to_string();
            assert!(e.contains("`name`"), "{p}: {e}");
        }
        assert_eq!(cam_count(&s), 0);
    }

    #[test]
    fn walkthrough_forward_and_strafe_are_orthogonal() {
        let mut s = Session::new();
        let r = s.execute("walkthrough", &json!({ "eye": [1.0, 2.0, 1.6], "yaw": 0.0, "forward": 2.0 })).unwrap();
        assert!((r["eye"][0].as_f64().unwrap() - 1.0).abs() < 1e-9);
        assert!((r["eye"][1].as_f64().unwrap() - 4.0).abs() < 1e-9);
        assert_eq!(r["eye"][2], json!(1.6));
        let r = s.execute("walkthrough", &json!({ "eye": [0.0, 0.0, 0.0], "yaw": 0.0, "strafe": 3.0 })).unwrap();
        assert!((r["eye"][0].as_f64().unwrap() - 3.0).abs() < 1e-9);
        assert!(r["eye"][1].as_f64().unwrap().abs() < 1e-9);
        let r = s.execute("walkthrough", &json!({ "eye": [0.0, 0.0, 0.0], "yaw": 90.0, "forward": 1.0, "step": 2.0 })).unwrap();
        assert!((r["eye"][0].as_f64().unwrap() - 2.0).abs() < 1e-9);
        assert!(r["eye"][1].as_f64().unwrap().abs() < 1e-9);
    }

    #[test]
    fn walkthrough_turn_adds_to_yaw_and_normalises() {
        let mut s = Session::new();
        let r = s.execute("walkthrough", &json!({ "eye": [0, 0, 0], "yaw": 170.0, "turn": 20.0 })).unwrap();
        assert!((r["yaw"].as_f64().unwrap() + 170.0).abs() < 1e-9);
        let r = s.execute("walkthrough", &json!({ "eye": [0, 0, 0], "yaw": -170.0, "turn": -10.0 })).unwrap();
        assert!((r["yaw"].as_f64().unwrap() - 180.0).abs() < 1e-9);
    }

    #[test]
    fn walkthrough_refuses_huge_steps() {
        let mut s = Session::new();
        for p in [
            json!({ "eye": [0, 0, 0], "yaw": 0.0, "forward": 1e6 }),
            json!({ "eye": [0, 0, 0], "yaw": 0.0, "strafe": -1e9 }),
            json!({ "eye": [0, 0, 0], "yaw": 0.0, "step": 101.0 }),
            json!({ "eye": [0, 0, 0], "yaw": 0.0, "step": 0.0 }),
            json!({ "eye": [1e6, 0, 0], "yaw": 0.0 }),
            json!({ "eye": [0, 0], "yaw": 0.0 }),
            json!({ "eye": [0, 0, 0] }),
            json!({ "eye": [0, 0, 0], "yaw": 1e6 }),
        ] {
            let r = s.execute("walkthrough", &p);
            assert!(matches!(r, Err(EngineError::BadParams { .. })), "{p:?} -> {r:?}");
        }
    }

    /// `view3d` on a fresh drawing (no walls) reports `ok` with zero meshes
    /// and revision 0.
    #[test]
    fn view3d_command_reports_the_scene() {
        let mut s = Session::new();
        let r = s.execute("view3d", &json!({})).unwrap();
        assert!(r["ok"].as_bool().unwrap());
        assert_eq!(r["meshes"].as_u64().unwrap(), 0);
        assert_eq!(r["revision"].as_u64().unwrap(), 0);
    }

    /// The row `camera` replies with for a camera "c" stored with `more`.
    fn stored(s: &mut Session, more: Value) -> Result<Value, EngineError> {
        let mut p = json!({ "name": "c" });
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        s.execute("camera", &p).map(|r| r["cameras"][0].clone())
    }

    /// `camera` stores the parameters given; omitted fields other than `azimuth` fall
    /// back to the defaults.
    #[test]
    fn camera_command_stores_the_orbit() {
        let mut s = Session::new();
        let r = stored(&mut s, json!({ "azimuth": 1.5, "elevation": 0.3, "distance": 25.0 })).unwrap();
        assert_eq!(r["azimuth"].as_f64().unwrap(), 1.5);
        assert_eq!(r["elevation"].as_f64().unwrap(), 0.3);
        assert_eq!(r["distance"].as_f64().unwrap(), 25.0);

        // Defaults when only the azimuth is given.
        let r2 = stored(&mut Session::new(), json!({ "azimuth": 0 })).unwrap();
        assert_eq!(r2["azimuth"].as_f64().unwrap(), 0.0);
        assert_eq!(r2["elevation"].as_f64().unwrap(), 30.0);
        assert_eq!(r2["distance"].as_f64().unwrap(), 10.0);
    }

    /// Supplied fields are stored verbatim; omitted or null fields fall back to the defaults
    /// (elevation `30`, distance `10.0`, target the origin).
    #[test]
    fn camera_command_updates_the_orbit() {
        let mut s = Session::new();

        let r = stored(&mut s, json!({ "azimuth": 0.9, "elevation": 0.5, "distance": 5.0, "target": [1.0, 2.0, 3.0] })).unwrap();
        assert_eq!(r["azimuth"].as_f64().unwrap(), 0.9);
        assert_eq!(r["elevation"].as_f64().unwrap(), 0.5);
        assert_eq!(r["distance"].as_f64().unwrap(), 5.0);
        assert_eq!(r["target"], json!([1.0, 2.0, 3.0]));

        assert!(stored(&mut s, json!({ "azimuth": 0.9 })).is_err(), "the name is taken");

        // Null fields fall back to the defaults too.
        let r2 = stored(&mut Session::new(), json!({ "azimuth": 0, "elevation": null, "distance": null, "target": null })).unwrap();
        assert_eq!(r2["azimuth"].as_f64().unwrap(), 0.0);
        assert_eq!(r2["elevation"].as_f64().unwrap(), 30.0);
        assert_eq!(r2["distance"].as_f64().unwrap(), 10.0);
        assert_eq!(r2["target"], json!([0.0, 0.0, 0.0]));
    }

    /// `camera` rejects unusable values instead of defaulting: a non-positive or
    /// non-numeric `distance`, a non-numeric `azimuth`/`elevation`, and a
    /// `target` that is not an array of exactly three finite numbers each
    /// return `EngineError::BadParams` that names the field. A valid three-component `target` is
    /// stored.
    #[test]
    fn camera_command_rejects_unusable_values() {
        let mut s = Session::new();
        for (key, bad) in [
            ("distance", json!(-5.0)),
            ("distance", json!(0.0)),
            ("azimuth", json!("east")),
            ("elevation", json!([1])),
            ("target", json!([1, 2])),
            ("target", json!([1, 2, "z"])),
        ] {
            refuses(&mut s, key, bad);
        }
        let r = stored(&mut s, json!({ "azimuth": 0, "target": [1.0, 2.0, 3.0] })).unwrap();
        assert_eq!(r["target"], json!([1.0, 2.0, 3.0]));
    }

    /// `camera` refuses `bad` for `key` in a call that is right in all else, and stores nothing.
    fn refuses(s: &mut Session, key: &str, bad: Value) {
        let mut p = json!({ "azimuth": 0.5, "elevation": 0.3, "distance": 5.0, "target": [1.0, 2.0, 3.0] });
        p[key] = bad;
        let r = stored(s, p.clone());
        assert!(
            matches!(&r, Err(EngineError::BadParams { cmd: _, msg }) if msg.contains(&format!("`{key}`"))),
            "camera({p:?}) should be rejected, got {r:?}"
        );
        assert_eq!(cam_count(s), 0);
    }

    /// Empty or oversized target arrays and non-numeric scalars (booleans,
    /// objects, string numbers) are rejected for every field.
    #[test]
    fn camera_command_rejects_malformed_targets_and_scalars() {
        let mut s = Session::new();
        for (key, bad) in [
            ("target", json!([])),
            ("target", json!([1.0, 2.0, 3.0, 4.0])),
            ("azimuth", json!(true)),
            ("elevation", json!(false)),
            ("distance", json!({})),
            ("azimuth", json!("1.5")),
        ] {
            refuses(&mut s, key, bad);
        }
    }

    /// Zero is valid for azimuth and elevation (but not distance); a very large finite azimuth is
    /// stored, and an elevation or a distance no camera can have is refused.
    #[test]
    fn camera_command_accepts_zero_and_large_values() {
        let mut s = Session::new();
        refuses(&mut s, "elevation", json!(1e308));
        refuses(&mut s, "distance", json!(1e308));

        let r = stored(&mut s, json!({ "azimuth": 0.0, "elevation": 0.0, "distance": 5.0 })).unwrap();
        assert_eq!(r["azimuth"].as_f64().unwrap(), 0.0);
        assert_eq!(r["elevation"].as_f64().unwrap(), 0.0);

        let r2 = stored(&mut Session::new(), json!({ "azimuth": 1e308, "distance": MAX_DISTANCE })).unwrap();
        assert_eq!(r2["azimuth"].as_f64().unwrap(), 1e308);
        assert_eq!(r2["distance"].as_f64().unwrap(), MAX_DISTANCE);
    }

    /// When any field is bad the whole call is rejected, even if the other
    /// fields are valid; a fully valid call with all four fields succeeds.
    #[test]
    fn camera_command_rejects_when_any_field_is_bad() {
        let mut s = Session::new();
        refuses(&mut s, "distance", json!(-1.0));
        refuses(&mut s, "target", json!([1.0]));

        let r3 = stored(&mut s, json!({ "azimuth": 0.5, "elevation": 0.3, "distance": 5.0, "target": [1.0, 2.0, 3.0] })).unwrap();
        assert_eq!(r3["azimuth"].as_f64().unwrap(), 0.5);
        assert_eq!(r3["elevation"].as_f64().unwrap(), 0.3);
        assert_eq!(r3["distance"].as_f64().unwrap(), 5.0);
        assert_eq!(r3["target"], json!([1.0, 2.0, 3.0]));
    }

    #[test]
    fn camera_save_full_accepts_a_3d_eye() {
        let mut s = Session::new();
        let r = s
            .execute(
                "camera",
                &json!({
                    "name": "front",
                    "kind": "full",
                    "eye": [3.0, -8.0, 1.6],
                    "target": [3.0, 0.0, 1.05],
                    "fov": 60.0
                }),
            )
            .unwrap();
        assert_eq!(r["active"], json!("front"));
        assert_eq!(r["cameras"][0]["kind"], json!("full"));
        assert_eq!(r["cameras"][0]["eye"], json!([3.0, -8.0, 1.6]));
        assert_eq!(r["cameras"][0]["eyeHeight"], json!(1.6));
        assert_eq!(r["cameras"][0]["target"], json!([3.0, 0.0, 1.05]));
        assert_eq!(r["cameras"][0]["fov"], json!(60.0));
    }

    #[test]
    fn camera_save_full_still_accepts_eye_xy_with_eye_height() {
        let mut s = Session::new();
        let r = s
            .execute(
                "camera",
                &json!({
                    "name": "front",
                    "kind": "full",
                    "eye": [3.0, -8.0],
                    "eyeHeight": 1.6,
                    "target": [3.0, 0.0, 1.05],
                    "fov": 60.0
                }),
            )
            .unwrap();
        assert_eq!(r["active"], json!("front"));
        assert_eq!(r["cameras"][0]["kind"], json!("full"));
        assert_eq!(r["cameras"][0]["eye"], json!([3.0, -8.0, 1.6]));
        assert_eq!(r["cameras"][0]["eyeHeight"], json!(1.6));
    }

    #[test]
    fn camera_reply_reports_a_full_eye_with_its_height() {
        let mut s = Session::new();
        s.execute(
            "camera",
            &json!({
                "name": "front",
                "kind": "full",
                "eye": [3.0, -8.0, 1.6],
                "target": [3.0, 0.0, 1.05]
            }),
        )
        .unwrap();
        s.execute(
            "camera",
            &json!({
                "name": "overview",
                "kind": "orbit",
                "azimuth": 0.0,
                "distance": 20.0
            }),
        )
        .unwrap();

        let l = s.execute("camera.list", &json!({})).unwrap();
        let cams = l["cameras"].as_array().unwrap();
        assert_eq!(cams.len(), 2);

        // Find front
        let front = cams.iter().find(|c| c["name"] == json!("front")).unwrap();
        assert_eq!(front["kind"], json!("full"));
        assert_eq!(front["eye"], json!([3.0, -8.0, 1.6]));
        assert_eq!(front["eyeHeight"], json!(1.6));

        // Find overview
        let overview = cams.iter().find(|c| c["name"] == json!("overview")).unwrap();
        assert_eq!(overview["kind"], json!("orbit"));
        assert!(overview["eye"].is_null());
    }

    #[test]
    fn camera_save_full_refuses_a_3d_eye_with_eye_height() {
        let mut s = Session::new();
        let r = s.execute(
            "camera",
            &json!({
                "name": "front",
                "kind": "full",
                "eye": [3.0, -8.0, 1.6],
                "eyeHeight": 2.0
            }),
        );
        assert!(matches!(r, Err(EngineError::BadParams { .. })));
        assert_eq!(cam_count(&s), 0);
    }

    /// A 4-component eye is rejected for both full and orbit cameras.
    #[test]
    fn camera_save_full_refuses_4_component_eye() {
        let mut s = Session::new();
        for p in [
            json!({ "name": "a", "kind": "full", "eye": [1.0, 2.0, 3.0, 4.0] }),
            json!({ "name": "b", "kind": "orbit", "eye": [1.0, 2.0, 3.0, 4.0] }),
        ] {
            let r = s.execute("camera", &p);
            assert!(matches!(r, Err(EngineError::BadParams { .. })), "{p:?} -> {r:?}");
        }
        assert_eq!(cam_count(&s), 0);
    }

    /// Null (or NaN) in any eye component is rejected.
    #[test]
    fn camera_save_full_refuses_null_in_eye() {
        let mut s = Session::new();
        for p in [
            json!({ "name": "a", "kind": "full", "eye": [null, 2.0, 3.0] }),
            json!({ "name": "b", "kind": "full", "eye": [1.0, null, 3.0] }),
            json!({ "name": "c", "kind": "full", "eye": [1.0, 2.0, null] }),
            json!({ "name": "d", "kind": "full", "eye": [null, 2.0] }),
        ] {
            let r = s.execute("camera", &p);
            assert!(matches!(r, Err(EngineError::BadParams { .. })), "{p:?} -> {r:?}");
        }
        assert_eq!(cam_count(&s), 0);
    }

    /// An orbit camera with a 3-component eye is rejected.
    #[test]
    fn camera_save_full_refuses_orbit_with_3d_eye() {
        let mut s = Session::new();
        let r = s.execute("camera", &json!({ "name": "a", "kind": "orbit", "eye": [1.0, 2.0, 3.0] }));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "orbit with 3D eye should be rejected");
        assert_eq!(cam_count(&s), 0);
    }

    /// A full camera without a target defaults to the origin.
    #[test]
    fn camera_save_full_without_target_defaults_to_origin() {
        let mut s = Session::new();
        let r = s.execute("camera", &json!({ "name": "a", "kind": "full", "eye": [3.0, -8.0, 1.6] })).unwrap();
        assert_eq!(r["active"], json!("a"));
        assert_eq!(r["cameras"][0]["target"], json!([0.0, 0.0, 0.0]));
        assert_eq!(r["cameras"][0]["eye"], json!([3.0, -8.0, 1.6]));
    }

    /// Negative and very large finite eye values are accepted.
    #[test]
    fn camera_save_full_accepts_negative_and_large_eye() {
        let mut s = Session::new();
        let r = s.execute("camera", &json!({ "name": "neg", "kind": "full", "eye": [-100.0, -200.0, -50.0] })).unwrap();
        assert_eq!(r["cameras"][0]["eye"], json!([-100.0, -200.0, -50.0]));

        let r2 = s.execute("camera", &json!({ "name": "big", "kind": "full", "eye": [1e308, 1e308, 1e308] })).unwrap();
        assert_eq!(r2["cameras"][1]["eye"], json!([1e308, 1e308, 1e308]));
        assert_eq!(cam_count(&s), 2);
    }

    /// Saving a camera is an undoable drawing mutation.
    #[test]
    fn camera_save_can_be_undone() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0, "distance": 5.0 })).unwrap();
        assert_eq!(cam_count(&s), 1);
        s.execute("u", &json!({})).unwrap();
        assert_eq!(cam_count(&s), 0);
    }

    /// The `step` parameter scales both forward and strafe movement.
    #[test]
    fn walkthrough_step_scales_movement() {
        let mut s = Session::new();
        // step=2 doubles the forward movement (yaw 0 = +Y)
        let r = s.execute("walkthrough", &json!({ "eye": [0.0, 0.0, 0.0], "yaw": 0.0, "forward": 1.0, "step": 2.0 })).unwrap();
        assert!((r["eye"][1].as_f64().unwrap() - 2.0).abs() < 1e-9);
        // step=0.5 halves the strafe (yaw 0, strafe = +X)
        let r2 = s.execute("walkthrough", &json!({ "eye": [0.0, 0.0, 0.0], "yaw": 0.0, "strafe": 1.0, "step": 0.5 })).unwrap();
        assert!((r2["eye"][0].as_f64().unwrap() - 0.5).abs() < 1e-9);
    }

    /// An orbit camera may store an explicit 2D eye position.
    #[test]
    fn orbit_camera_can_have_explicit_eye() {
        let mut s = Session::new();
        let r = s.execute("camera", &json!({ "name": "a", "kind": "orbit", "azimuth": 0.0, "eye": [1.0, 2.0], "distance": 5.0 })).unwrap();
        assert_eq!(r["active"], json!("a"));
        assert_eq!(r["cameras"][0]["eye"], json!([1.0, 2.0]));
        assert_eq!(r["cameras"][0]["kind"], json!("orbit"));
    }

    /// Cameras appear in the list in the order they were saved.
    #[test]
    fn camera_list_preserves_save_order() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "first", "azimuth": 0.0 })).unwrap();
        s.execute("camera", &json!({ "name": "second", "azimuth": 0.0 })).unwrap();
        s.execute("camera", &json!({ "name": "third", "azimuth": 0.0 })).unwrap();
        let l = s.execute("camera.list", &json!({})).unwrap();
        let names: Vec<String> = l["cameras"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, vec!["first", "second", "third"]);
    }

    /// `use` changes the active camera and is itself an undo step.
    #[test]
    fn camera_use_sets_active_and_is_undone() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        s.execute("camera", &json!({ "name": "b", "azimuth": 0.0 })).unwrap();
        // active is now "b"
        let u = s.execute("camera.use", &json!({ "name": "a" })).unwrap();
        assert_eq!(u["active"], json!("a"));
        s.execute("u", &json!({})).unwrap();
        let l = s.execute("camera.list", &json!({})).unwrap();
        assert_eq!(l["active"], json!("b"));
    }

    #[test]
    fn save_captures_global_look_and_ignores_later_changes() {
        let mut s = Session::new();
        // Set a global look
        let doc = s.doc_mut().unwrap();
        doc.arch.look.tone_map = cadcraft_doc::arch::ToneMap::Hable;
        doc.arch.look.exposure = cadcraft_doc::arch::ExposureSetting::Manual { ev100: 3.0 };
        doc.touch_arch();
        // Save a camera — it captures the global look
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        // Change the global look
        let doc = s.doc_mut().unwrap();
        doc.arch.look.tone_map = cadcraft_doc::arch::ToneMap::Aces;
        doc.arch.look.exposure = cadcraft_doc::arch::ExposureSetting::Manual { ev100: 6.0 };
        doc.touch_arch();
        // The camera still has the look it captured at save time
        let cam = s.doc().unwrap().arch.camera_by_name("a").unwrap();
        let look = cam.look.as_ref().unwrap();
        assert_eq!(look.tone_map, cadcraft_doc::arch::ToneMap::Hable);
        assert_eq!(look.exposure, cadcraft_doc::arch::ExposureSetting::Manual { ev100: 3.0 });
    }

    #[test]
    fn orbit_changes_live_reset_restores_update_saves() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0, "distance": 10.0 })).unwrap();
        // Orbit changes the live pose
        s.execute("camera.orbit", &json!({ "name": "a", "azimuthBy": 30.0 })).unwrap();
        let cam = s.doc().unwrap().arch.camera_by_name("a").unwrap();
        assert_eq!(cam.azimuth_deg, Some(30.0));
        // Reset restores the saved pose
        s.execute("camera.reset", &json!({ "name": "a" })).unwrap();
        let cam = s.doc().unwrap().arch.camera_by_name("a").unwrap();
        assert_eq!(cam.azimuth_deg, Some(0.0));
        // Update applies and saves
        s.execute("camera.edit", &json!({ "name": "a", "azimuth": 45.0 })).unwrap();
        let cam = s.doc().unwrap().arch.camera_by_name("a").unwrap();
        assert_eq!(cam.azimuth_deg, Some(45.0));
        // After update, reset goes to the new saved state
        s.execute("camera.orbit", &json!({ "name": "a", "azimuthBy": 10.0 })).unwrap();
        s.execute("camera.reset", &json!({ "name": "a" })).unwrap();
        let cam = s.doc().unwrap().arch.camera_by_name("a").unwrap();
        assert_eq!(cam.azimuth_deg, Some(45.0));
    }

    #[test]
    fn camera_update_refuses_no_keys() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        assert!(s.execute("camera.edit", &json!({ "name": "a" })).is_err());
    }

    #[test]
    fn camera_update_refuses_invalid_elevation() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        assert!(s.execute("camera.edit", &json!({ "name": "a", "elevation": 90.0 })).is_err());
        assert!(s.execute("camera.edit", &json!({ "name": "a", "elevation": -90.0 })).is_err());
        let r = s.execute("camera.edit", &json!({ "name": "a", "elevation": 45.0 })).unwrap();
        assert_eq!(r["cameras"][0]["elevation"], json!(45.0));
    }

    #[test]
    fn camera_update_refuses_invalid_distance() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        assert!(s.execute("camera.edit", &json!({ "name": "a", "distance": 0.0 })).is_err());
        assert!(s.execute("camera.edit", &json!({ "name": "a", "distance": 2000000.0 })).is_err());
        let r = s.execute("camera.edit", &json!({ "name": "a", "distance": 50.0 })).unwrap();
        assert_eq!(r["cameras"][0]["distance"], json!(50.0));
    }

    #[test]
    fn camera_update_refuses_level_on_non_overview() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        assert!(s.execute("camera.edit", &json!({ "name": "a", "level": 0 })).is_err());
    }

    #[test]
    fn camera_update_refuses_lowerlevels_on_non_overview() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        assert!(s.execute("camera.edit", &json!({ "name": "a", "lowerLevels": true })).is_err());
    }

    #[test]
    fn camera_update_refuses_eye_pick() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        assert!(s.execute("camera.edit", &json!({ "name": "a", "focus": { "pick": [100, 100] } })).is_err());
    }

    #[test]
    fn camera_orbit_refuses_no_deltas() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0 })).unwrap();
        assert!(s.execute("camera.orbit", &json!({ "name": "a" })).is_err());
    }

    #[test]
    fn camera_orbit_on_full_camera() {
        let mut s = Session::new();
        s.execute(
            "camera",
            &json!({
                "name": "a",
                "kind": "full",
                "eye": [3.0, -8.0, 1.6],
                "target": [3.0, 0.0, 1.05]
            }),
        )
        .unwrap();
        let r = s.execute("camera.orbit", &json!({ "name": "a", "azimuthBy": 90.0 })).unwrap();
        let cam = &r["cameras"][0];
        assert!(cam["eye"][0] != json!(3.0) || cam["eye"][1] != json!(-8.0));
        assert_eq!(cam["target"], json!([3.0, 0.0, 1.05]));
    }

    #[test]
    fn camera_reset_refuses_no_saved_state() {
        let mut s = Session::new();
        let doc = s.doc_mut().unwrap();
        doc.arch.cameras.push(cadcraft_doc::arch::Camera3d {
            name: "a".into(),
            kind: cadcraft_doc::arch::CameraKind::Orbit,
            azimuth_deg: Some(0.0),
            distance: Some(10.0),
            saved: None,
            ..Default::default()
        });
        doc.touch_arch();
        assert!(s.execute("camera.reset", &json!({ "name": "a" })).is_err());
    }

    /// A drawing with a wall and a camera that has the settings of its picture.
    fn pictured() -> Session {
        let mut s = Session::new();
        s.execute(
            "camera",
            &json!({"name": "Main", "kind": "full", "eye": [9, -9, 2], "target": [0, 0, 1],
            "size": [320, 180], "spp": 24, "bounces": 6, "denoise": "learned"}),
        )
        .unwrap();
        s
    }

    #[test]
    fn a_render_takes_the_picture_settings_of_its_camera() {
        use crate::cmd::arch::render::{FinalMode, build_request};
        use cadcraft_doc::arch::DenoiseMode;
        let s = pictured();
        let ask = |p: Value| {
            let r = build_request(s.doc().unwrap(), &p).unwrap();
            let traced = r.final_render && r.final_mode == FinalMode::Path;
            (r.size, r.path.spp, r.path.bounces, r.photo.denoise, traced)
        };
        let own = ((320, 180), 24, 6, DenoiseMode::Learned, true);
        assert_eq!(ask(json!({"camera": "Main"})), own);
        assert_eq!(ask(json!({})), own, "the active camera is the one it renders");
        assert_eq!(
            ask(json!({"camera": "Main", "size": [64, 64], "spp": 2, "bounces": 0, "denoise": false})),
            ((64, 64), 2, 0, DenoiseMode::None, true)
        );
        assert_eq!(ask(json!({"spp": 2})), ((320, 180), 2, 6, DenoiseMode::Learned, true), "the others stay the camera's");
        for quick in [json!({"final": false}), json!({"final": "raster"}), json!({"style": "hidden-line"}), json!({"technique": "clay"})] {
            let (size, .., traced) = ask(quick.clone());
            assert!(size == (320, 180) && !traced, "{quick}");
        }
        let rung = ask(json!({"rung": 7}));
        assert!(rung.0 == (320, 180) && rung.1 != 24, "a step of the ladder has samples of its own: {rung:?}");
        let loose = build_request(s.doc().unwrap(), &json!({"camera": {"kind": "full", "eye": [9, -9, 2], "target": [0, 0, 1]}})).unwrap();
        assert!(loose.size == (1200, 800) && !loose.final_render, "a camera given in place has none");
    }

    #[test]
    fn picture_settings_are_saved_changed_and_taken_away() {
        let mut s = pictured();
        let text = String::from_utf8(serde_json::to_vec(&s.doc().unwrap().arch).unwrap()).unwrap();
        let back: ArchModel = serde_json::from_str(&text).unwrap();
        assert_eq!(back.cameras, s.doc().unwrap().arch.cameras);
        // The view is turned and not saved: other picture settings leave it alone, and so its saved state.
        s.execute("camera.orbit", &json!({"azimuthBy": 30})).unwrap();
        let turned = s.doc().unwrap().arch.cameras[0].clone();
        let r = s.execute("camera.edit", &json!({"spp": 48, "denoise": null})).unwrap();
        let c = &r["cameras"][0];
        assert_eq!((&c["size"], &c["spp"], c.get("denoise")), (&json!([320, 180]), &json!(48), None));
        let now = &s.doc().unwrap().arch.cameras[0];
        assert!(now.eye == turned.eye && now.saved.as_ref().unwrap().eye == turned.saved.as_ref().unwrap().eye);
        s.execute("camera.reset", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.cameras[0].picture.spp, Some(48), "Reset camera keeps the settings");
        s.execute("camera.edit", &json!({"size": null, "spp": null, "bounces": null})).unwrap();
        assert!(s.doc().unwrap().arch.cameras[0].picture.is_empty());
        let text = serde_json::to_string(&s.doc().unwrap().arch.cameras).unwrap();
        assert!(!text.contains("picture"), "a camera without them is saved as before: {text}");
        for wrong in
            [json!({"size": [0, 9]}), json!({"size": 9}), json!({"spp": 0}), json!({"spp": 70000}), json!({"bounces": 33}), json!({"denoise": "x"})]
        {
            let e = s.execute("camera.edit", &wrong).unwrap_err().to_string();
            assert!(e.contains("camera.edit") && e.contains(wrong.as_object().unwrap().keys().next().unwrap().as_str()), "{e}");
        }
    }

    #[test]
    fn camera_save_overview_defaults() {
        let mut s = Session::new();
        let r = s
            .execute(
                "camera",
                &json!({
                    "name": "a",
                    "kind": "overview",
                    "level": 0
                }),
            )
            .unwrap();
        let cam = &r["cameras"][0];
        assert_eq!(cam["azimuth"], json!(30.0));
        assert_eq!(cam["elevation"], json!(50.0));
    }

    #[test]
    fn camera_update_eye_equals_target_refused() {
        let mut s = Session::new();
        s.execute(
            "camera",
            &json!({
                "name": "a",
                "kind": "full",
                "eye": [3.0, -8.0, 1.6],
                "target": [3.0, 0.0, 1.05]
            }),
        )
        .unwrap();
        assert!(
            s.execute(
                "camera.edit",
                &json!({
                    "name": "a",
                    "eye": [3.0, 0.0],
                    "eyeHeight": 1.05
                })
            )
            .is_err()
        );
    }

    #[test]
    fn camera_save_captures_sun_disc() {
        let mut s = Session::new();
        let r = s
            .execute(
                "camera",
                &json!({
                    "name": "a",
                    "azimuth": 0.0,
                    "sun": { "disc": 0.53 }
                }),
            )
            .unwrap();
        let cam = &r["cameras"][0];
        assert_eq!(cam["look"]["sun"]["disc"], json!(0.53));
    }

    #[test]
    fn camera_orbit_on_overview_without_distance_refused() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "o", "kind": "overview", "level": 0 })).unwrap();
        // Overview cameras have no distance until camera.edit sets one.
        let r = s.execute("camera.orbit", &json!({ "name": "o", "distanceFactor": 2.0 }));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "orbit an overview without a distance must be refused");
    }

    #[test]
    fn walkthrough_yaw_exactly_180_normalises_to_180() {
        let mut s = Session::new();
        let r = s.execute("walkthrough", &json!({ "eye": [0, 0, 0], "yaw": 180.0, "turn": 0.0 })).unwrap();
        assert!((r["yaw"].as_f64().unwrap() - 180.0).abs() < 1e-9, "yaw 180 must normalise to 180");
        let r2 = s.execute("walkthrough", &json!({ "eye": [0, 0, 0], "yaw": -180.0, "turn": 0.0 })).unwrap();
        assert!((r2["yaw"].as_f64().unwrap() - 180.0).abs() < 1e-9, "yaw -180 must normalise to 180");
    }

    #[test]
    fn camera_save_all_optional_fields_at_boundaries() {
        let mut s = Session::new();
        let r = s
            .execute(
                "camera",
                &json!({
                    "name": "a",
                    "azimuth": 359.99,
                    "elevation": 89.0,
                    "distance": 1000000.0,
                    "fov": 179.99,
                    "target": [1e15, -1e15, 0.0]
                }),
            )
            .unwrap();
        let cam = &r["cameras"][0];
        assert_eq!(cam["azimuth"], json!(359.99));
        assert_eq!(cam["elevation"], json!(89.0));
        assert_eq!(cam["distance"], json!(1000000.0));
        assert_eq!(cam["fov"], json!(179.99));
        assert_eq!(cam["target"], json!([1e15, -1e15, 0.0]));
    }

    #[test]
    fn camera_save_elevation_exactly_minus_89() {
        let mut s = Session::new();
        let r = s.execute("camera", &json!({ "name": "a", "azimuth": 0.0, "elevation": -89.0 })).unwrap();
        let cam = &r["cameras"][0];
        assert_eq!(cam["elevation"], json!(-89.0));
    }

    /// A saved camera stores its look complete: `camera.reset` brings that look back (technique,
    /// exposure, cutaway and all), not the drawing's current one.
    #[test]
    fn camera_reset_restores_the_saved_look_too() {
        let mut s = Session::new();
        let doc = s.doc_mut().unwrap();
        doc.arch.look.tone_map = cadcraft_doc::arch::ToneMap::Hable;
        doc.arch.look.cutaway = true;
        doc.touch_arch();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0, "distance": 10.0 })).unwrap();

        // The global look changes, and so does the live pose.
        let doc = s.doc_mut().unwrap();
        doc.arch.look.tone_map = cadcraft_doc::arch::ToneMap::Aces;
        doc.arch.look.cutaway = false;
        doc.touch_arch();
        s.execute("camera.orbit", &json!({ "name": "a", "azimuthBy": 30.0 })).unwrap();
        let live = s.doc().unwrap().arch.camera_by_name("a").unwrap();
        assert_eq!(live.look.as_ref().map(|l| l.tone_map), Some(cadcraft_doc::arch::ToneMap::Hable));

        s.execute("camera.reset", &json!({ "name": "a" })).unwrap();
        let cam = s.doc().unwrap().arch.camera_by_name("a").unwrap();
        assert_eq!(cam.azimuth_deg, Some(0.0), "the pose is the saved one");
        let look = cam.look.as_ref().expect("a saved camera carries a look");
        assert_eq!(look.tone_map, cadcraft_doc::arch::ToneMap::Hable, "the look is the saved one");
        assert!(look.cutaway, "the saved look's cutaway comes back with it");
    }

    /// `camera.orbit` refuses hostile deltas — a non-number, a factor that takes the distance out of
    /// (0, MAX_DISTANCE], an unknown name, a name that is not a name — and leaves the camera alone.
    #[test]
    fn camera_orbit_refuses_hostile_deltas() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0, "distance": 10.0 })).unwrap();
        let before = s.doc().unwrap().arch.camera_by_name("a").cloned();
        for p in [
            json!({ "name": "a", "azimuthBy": "east" }),
            json!({ "name": "a", "azimuthBy": true }),
            json!({ "name": "a", "elevationBy": [] }),
            json!({ "name": "a", "distanceFactor": 0.0 }),
            json!({ "name": "a", "distanceFactor": -2.0 }),
            json!({ "name": "a", "distanceFactor": 1e308 }),
            json!({ "name": "nope", "azimuthBy": 10.0 }),
            json!({ "name": 5, "azimuthBy": 10.0 }),
        ] {
            assert!(s.execute("camera.orbit", &p).is_err(), "accepted {p}");
        }
        let after = s.doc().unwrap().arch.camera_by_name("a").cloned();
        assert_eq!(after, before, "a refused orbit changes nothing");
    }

    /// `camera.orbit` on a full camera scales the eye-to-target distance about the target and keeps
    /// the direction and the target.
    #[test]
    fn camera_orbit_scales_a_full_camera_about_its_target() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "kind": "full", "eye": [3.0, -8.0, 1.6], "target": [3.0, 0.0, 1.05] })).unwrap();
        let r = s.execute("camera.orbit", &json!({ "name": "a", "distanceFactor": 2.0 })).unwrap_or(Value::Null);
        let cam = &r["cameras"][0];
        assert_eq!(cam["target"], json!([3.0, 0.0, 1.05]), "the target does not move");
        let eye = cam["eye"].as_array().cloned().unwrap_or_default();
        assert_eq!(eye.len(), 3, "{cam}");
        let (ex, ey, ez) = (eye[0].as_f64().unwrap_or(0.0), eye[1].as_f64().unwrap_or(0.0), eye[2].as_f64().unwrap_or(0.0));
        let dist = ((ex - 3.0).powi(2) + ey.powi(2) + (ez - 1.05).powi(2)).sqrt();
        let want = 2.0 * (8.0f64.powi(2) + 0.55f64.powi(2)).sqrt();
        assert!((dist - want).abs() < 1e-9, "the distance doubled: {dist} against {want}");
        assert!((ex - 3.0).abs() < 1e-9 && ey < 0.0, "the eye stayed due south of the target: {cam}");
    }

    /// A refused `camera.edit` changes nothing: the live camera is byte for byte what it was and
    /// the architectural revision does not move.
    #[test]
    fn camera_update_refuses_a_bad_pose_and_changes_nothing() {
        let mut s = Session::new();
        s.execute("camera", &json!({ "name": "a", "azimuth": 0.0, "distance": 10.0 })).unwrap();
        let before = s.doc().unwrap().arch.camera_by_name("a").cloned();
        let rev = s.doc().unwrap().arch_revision;
        for p in [
            json!({ "name": "a", "elevation": 90.0 }),
            json!({ "name": "a", "distance": 0.0 }),
            json!({ "name": "a", "eye": [] }),
            json!({ "name": "a", "eye": [1.0, 2.0, 3.0] }),
            json!({ "name": "a", "eye": "north" }),
            json!({ "name": "a", "fov": 0.0 }),
            json!({ "name": "a", "level": 0 }),
            json!({ "name": "a", "lowerLevels": true }),
        ] {
            assert!(s.execute("camera.edit", &p).is_err(), "accepted {p}");
        }
        let after = s.doc().unwrap().arch.camera_by_name("a").cloned();
        assert_eq!(after, before, "a refused update changes nothing");
        assert_eq!(s.doc().unwrap().arch_revision, rev, "a refused update does not touch the drawing");
    }

    /// `view3d` takes no parameters: any name is refused, it reports the scene of the
    /// drawing as it is, and it leaves the arch revision and the undo stack alone (`.noundo()`).
    #[test]
    fn view3d_refuses_junk_and_records_no_undo() {
        let mut s = Session::new();
        let undo_before = s.state().expect("state").undo.len();
        let rev = s.doc().unwrap().arch_revision;
        let r = s.execute("view3d", &json!({})).expect("view3d takes no parameters");
        assert_eq!(r["ok"], json!(true));
        assert_eq!(r["meshes"], json!(0), "no walls in a fresh drawing");
        assert_eq!(r["revision"], json!(rev));
        for p in [json!({ "revision": 99 }), json!({ "meshes": 1000 }), json!({ "junk": [1, 2, "nan"] }), json!({ "ok": false })] {
            let e = s.execute("view3d", &p).unwrap_err().to_string();
            assert!(e.contains("is not a parameter"), "{p}: {e}");
            assert_eq!(s.doc().unwrap().arch_revision, rev, "a view reports, it does not edit: {p}");
        }
        assert_eq!(s.state().expect("state").undo.len(), undo_before, "view3d records no undo");
    }

    /// A camera round-trips the extremes a drawing can carry (a huge finite angle or target), and
    /// an unknown key is refused without touching the drawing.
    #[test]
    fn a_camera_round_trips_extremes_and_refuses_unknown_keys() {
        let mut s = Session::new();
        let rev = s.doc().unwrap().arch_revision;
        let e = stored(&mut s, json!({ "azimuth": 1.0, "unknown": { "a": 1 } })).unwrap_err().to_string();
        assert!(e.contains("`unknown` is not a parameter"), "{e}");
        assert_eq!(cam_count(&s), 0, "a refused camera is not stored");
        assert_eq!(s.doc().unwrap().arch_revision, rev, "and does not touch the drawing");
        let r = stored(&mut s, json!({ "azimuth": -1e308, "elevation": 0.0, "distance": 1.0, "target": [-1e308, 0.0, 1e308] })).unwrap();
        assert_eq!(r["azimuth"], json!(-1e308));
        assert_eq!(r["elevation"], json!(0.0));
        assert_eq!(r["distance"], json!(1.0));
        assert_eq!(r["target"], json!([-1e308, 0.0, 1e308]));
    }
}
