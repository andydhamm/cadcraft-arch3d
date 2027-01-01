//! `look` command and the one reader/writer of look JSON (phase 19): technique, exposure, tone
//! map, sun, sky, light set, cutaway, clip box and near clip. `render` applies the same keys to
//! one render only ([`apply_look_params`] with `render = true`); `look` writes the drawing's
//! global look. Anything invalid is refused, never clamped, and a refused call changes nothing.

use cadcraft_arch::site::true_to_drawing;
use cadcraft_arch::sun::{Sun, sun_dir, sun_position};
use cadcraft_doc::arch::{ArchModel, Camera3d, ClipBox, ExposureSetting, Film, LensProjection, LightSet, Look, SunAngle, Technique, ToneMap};
use serde_json::{Map, Value, json};

use super::backdrop::describe as describe_backdrop;
use crate::cmd::{CommandSpec, bad};
use crate::prompt::Accept;
use crate::prompt::{Input, Interactive, Prompt, Step};
use crate::{EngineError, Session};

/// The keys the look reads (shared by `look` and `render`).
pub(crate) const LOOK_KEYS: &[&str] = &[
    "technique",
    "exposure",
    "toneMap",
    "sun",
    "sky",
    "lightSet",
    "cutaway",
    "clip",
    "nearClip",
    "projection",
    "compression",
    "shift",
    "aperture",
    "focus",
    "film",
    "windowStops",
    "bounceLight",
];

/// `look` command spec.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("look", "Render Look", run_look)
            .menu(&["Architecture", "Render", "Render Look"])
            .interactive(|_| Ok(Box::new(LookM::default()))),
    ]
}

/// Which look key the interactive tool is currently setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum LookState {
    #[default]
    Main,
    Technique,
    Exposure,
    ToneMap,
    Sun,
    Sky,
    LightSet,
    Cutaway,
    NearClip,
    Projection,
    Compression,
    Shift,
    Aperture,
    Focus,
    Film,
    Windows,
    Backdrop,
    Bounce,
}

/// What Render Look says, once per prompt, while a saved camera with its own look is in use: the
/// tool writes the drawing's look, which the view does not follow, so the picture does not move.
pub(crate) const CAMERA_OWN_LOOK_NOTE: &str =
    "The active camera has its own look, so Render Look changes only the drawing's look. Change the camera's with Edit Camera.";

/// Whether the camera in use has a look of its own: every look keyword of Render Look then writes
/// the drawing's look, which the view does not follow.
fn camera_has_own_look(s: &Session) -> bool {
    s.doc().ok().and_then(|d| d.arch.active_camera.as_deref().and_then(|n| d.arch.camera_by_name(n))).is_some_and(|c| c.look.is_some())
}

/// Interactive render-look tool: one keyword per look key, each applies at once.
#[derive(Debug, Default)]
struct LookM {
    state: LookState,
}

impl Interactive for LookM {
    fn name(&self) -> &'static str {
        "Render Look"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let mut prompt = match self.state {
            LookState::Main => {
                let mut p = Prompt::new("Look: pick a setting", Accept::TEXT);
                p.keywords = vec![
                    "Technique".into(),
                    "Exposure".into(),
                    "ToneMap".into(),
                    "Sun".into(),
                    "Sky".into(),
                    "Lights".into(),
                    "Cutaway".into(),
                    "Near".into(),
                    "Projection".into(),
                    "Compression".into(),
                    "Shift".into(),
                    "Aperture".into(),
                    "Focus".into(),
                    "Film".into(),
                    "Windows".into(),
                    "Backdrop".into(),
                    "Bounce light".into(),
                ];
                p
            }
            LookState::Technique => {
                let mut p = Prompt::new("Technique:", Accept::TEXT);
                p.keywords = vec!["standard".into(), "path".into(), "clay".into(), "technical".into(), "photoreal".into()];
                p
            }
            LookState::Exposure => {
                let mut p =
                    Prompt::new("Exposure EV100, higher is darker (sun 15, overcast 12, dusk 5, interior 7) or [Auto] <current>:", Accept::TEXT);
                p.keywords = vec!["Auto".into()];
                p
            }
            LookState::ToneMap => {
                let mut p = Prompt::new("Tone map:", Accept::TEXT);
                p.keywords = vec!["aces".into(), "hable".into(), "none".into()];
                p
            }
            LookState::Sun => {
                let angles: Vec<String> = s.doc().map(|d| d.arch.sun_angles.iter().map(|a| a.name.clone()).collect()).unwrap_or_default();
                let mut p = Prompt::new("Sun angle:", Accept::TEXT);
                p.keywords = angles;
                p
            }
            LookState::Sky => {
                let mut p = Prompt::new("Sky on/off:", Accept::TEXT);
                p.keywords = vec!["on".into(), "off".into()];
                p
            }
            LookState::LightSet => {
                let sets: Vec<String> = s.doc().map(|d| d.arch.light_sets.iter().map(|ls| ls.name.clone()).collect()).unwrap_or_default();
                let mut p = Prompt::new("Light set:", Accept::TEXT);
                p.keywords = sets;
                p
            }
            LookState::Cutaway => {
                let mut p = Prompt::new("Cutaway on/off:", Accept::TEXT);
                p.keywords = vec!["on".into(), "off".into()];
                p
            }
            LookState::NearClip => {
                let mut p = Prompt::new("Near clip (metres, empty = none):", Accept::TEXT);
                p
            }
            LookState::Projection => {
                let mut p = Prompt::new("Projection:", Accept::TEXT);
                p.keywords = vec!["rectilinear".into(), "panini".into()];
                p
            }
            LookState::Compression => {
                let mut p = Prompt::new("Compression (0..1):", Accept::TEXT);
                p
            }
            LookState::Shift => {
                let mut p = Prompt::new("Shift (-1..1):", Accept::TEXT);
                p
            }
            LookState::Aperture => {
                let mut p = Prompt::new("Aperture f-number (empty = none):", Accept::TEXT);
                p
            }
            LookState::Focus => {
                let mut p = Prompt::new("Focus distance (metres, empty = none):", Accept::TEXT);
                p
            }
            LookState::Film => {
                let mut p = Prompt::new("Film:", Accept::TEXT);
                p.keywords = vec!["none".into(), "photoreal".into()];
                p
            }
            LookState::Windows => {
                Prompt::new("Stops to darken the view out of the windows (0..10, 0 = off; 3 suits a lit room by day):", Accept::TEXT)
            }
            LookState::Backdrop => {
                let mut p = Prompt::new("Backdrop:", Accept::TEXT);
                p.keywords = vec!["sky".into(), "none".into()];
                p
            }
            LookState::Bounce => {
                let mut p = Prompt::new("Bounce light on/off:", Accept::TEXT);
                p.keywords = vec!["on".into(), "off".into()];
                p
            }
        };
        // One place for every keyword: a camera with its own look makes all of them write the
        // drawing's look instead, so every prompt says so before the next click.
        if camera_has_own_look(s) {
            prompt = prompt.note(CAMERA_OWN_LOOK_NOTE);
        }
        prompt
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, EngineError> {
        match i {
            Input::Enter => Ok(Step::Done),
            Input::Keyword(k) => {
                if matches!(self.state, LookState::Exposure) && k.eq_ignore_ascii_case("Auto") {
                    let params = json!({"exposure": "auto"});
                    self.state = LookState::Main;
                    return s.execute("look", &params).map(|_| Step::Continue);
                }
                let result = match self.state {
                    LookState::Main => {
                        self.state = match k.as_str() {
                            "Technique" => LookState::Technique,
                            "Exposure" => LookState::Exposure,
                            "ToneMap" => LookState::ToneMap,
                            "Sun" => LookState::Sun,
                            "Sky" => LookState::Sky,
                            "Lights" => LookState::LightSet,
                            "Cutaway" => LookState::Cutaway,
                            "Near" => LookState::NearClip,
                            "Projection" => LookState::Projection,
                            "Compression" => LookState::Compression,
                            "Shift" => LookState::Shift,
                            "Aperture" => LookState::Aperture,
                            "Focus" => LookState::Focus,
                            "Film" => LookState::Film,
                            "Windows" => LookState::Windows,
                            "Backdrop" => LookState::Backdrop,
                            "Bounce light" => LookState::Bounce,
                            _ => LookState::Main,
                        };
                        Ok(Value::Null)
                    }
                    LookState::Technique => {
                        let params = json!({"technique": k});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::ToneMap => {
                        let params = json!({"toneMap": k});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Sun => {
                        let params = json!({"sun": {"angle": k}});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Sky => {
                        let on = k == "on";
                        let params = json!({"sky": on});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::LightSet => {
                        let params = json!({"lightSet": k});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Cutaway => {
                        let on = k == "on";
                        let params = json!({"cutaway": on});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Bounce => {
                        let on = k == "on";
                        let params = json!({"bounceLight": on});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Projection => {
                        let params = json!({"projection": k});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Film => {
                        let params = if k == "none" { json!({"film": null}) } else { json!({"film": k}) };
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Backdrop => {
                        let params = if k == "sky" { json!({"kind": "sky"}) } else { json!({"kind": "none"}) };
                        self.state = LookState::Main;
                        s.execute("backdrop", &params)
                    }
                    _ => Ok(Value::Null),
                };
                match result {
                    Ok(_) => Ok(Step::Continue),
                    Err(_) => Ok(Step::Continue),
                }
            }
            Input::Text(t) => {
                let result = match self.state {
                    // A refusal at a prompt leaves the tool running (decision 103): the state moves
                    // to Main only when the look command accepted the answer.
                    LookState::Exposure => {
                        let trimmed = t.trim();
                        if trimmed.eq_ignore_ascii_case("auto") {
                            let got = s.execute("look", &json!({"exposure": "auto"}));
                            if got.is_ok() {
                                self.state = LookState::Main;
                            }
                            got
                        } else {
                            match trimmed.parse::<f64>() {
                                Ok(ev) if ev.is_finite() => {
                                    let got = s.execute("look", &json!({"exposure": {"ev100": ev}}));
                                    if got.is_ok() {
                                        self.state = LookState::Main;
                                    }
                                    got
                                }
                                // Empty, text, `inf` or `NaN` is not an EV100: stay at the prompt.
                                _ => return Ok(Step::Continue),
                            }
                        }
                    }
                    LookState::NearClip => {
                        let t = t.trim();
                        let params = if t.is_empty() {
                            json!({"nearClip": null})
                        } else {
                            let v: f64 = match t.parse() {
                                Ok(v) => v,
                                Err(_) => return Ok(Step::Continue),
                            };
                            json!({"nearClip": v})
                        };
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Compression => {
                        let v: f64 = match t.trim().parse() {
                            Ok(v) => v,
                            Err(_) => return Ok(Step::Continue),
                        };
                        let params = json!({"compression": v});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Windows => {
                        let v: f64 = match t.trim().parse() {
                            Ok(v) => v,
                            Err(_) => return Ok(Step::Continue),
                        };
                        let params = json!({"windowStops": v});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Shift => {
                        let v: f64 = match t.trim().parse() {
                            Ok(v) => v,
                            Err(_) => return Ok(Step::Continue),
                        };
                        let params = json!({"shift": v});
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Aperture => {
                        let t = t.trim();
                        let params = if t.is_empty() {
                            json!({"aperture": null})
                        } else {
                            let v: f64 = match t.parse() {
                                Ok(v) => v,
                                Err(_) => return Ok(Step::Continue),
                            };
                            json!({"aperture": v})
                        };
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    LookState::Focus => {
                        let t = t.trim();
                        let params = if t.is_empty() {
                            json!({"focus": null})
                        } else {
                            let v: f64 = match t.parse() {
                                Ok(v) => v,
                                Err(_) => return Ok(Step::Continue),
                            };
                            json!({"focus": v})
                        };
                        self.state = LookState::Main;
                        s.execute("look", &params)
                    }
                    _ => Ok(Value::Null),
                };
                match result {
                    Ok(_) => Ok(Step::Continue),
                    Err(_) => Ok(Step::Continue),
                }
            }
            _ => Ok(Step::Continue),
        }
    }
}

fn parse_err(cmd: &str, key: &str, v: &Value, want: &str) -> EngineError {
    bad(cmd, format!("`{key}` must be {want}, not {v}"))
}

fn check_keys(cmd: &str, what: &str, obj: &Map<String, Value>, allowed: &[&str]) -> Result<(), EngineError> {
    match obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(bad(cmd, format!("unknown key `{k}` in {what}"))),
        None => Ok(()),
    }
}

fn bool_of(cmd: &str, key: &str, v: &Value) -> Result<bool, EngineError> {
    v.as_bool().ok_or_else(|| parse_err(cmd, key, v, "true or false"))
}

fn num_of(cmd: &str, key: &str, v: &Value) -> Result<f64, EngineError> {
    v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| parse_err(cmd, key, v, "a finite number"))
}

/// Toward-sun direction (drawing space) for a compass azimuth and elevation.
fn compass_dir(model: &ArchModel, azimuth: f64, elevation: f64) -> Option<[f64; 3]> {
    if !azimuth.is_finite() || !elevation.is_finite() || !(-90.0..=90.0).contains(&elevation) {
        return None;
    }
    let d = sun_dir(&Sun { elevation_deg: elevation, azimuth_deg: azimuth, ..Default::default() });
    Some(true_to_drawing(model.site.as_ref(), d))
}

/// Parse a render-time sun direction in the form `"azimuth,elevation"`.
fn compass_angle(model: &ArchModel, s: &str) -> Option<[f64; 3]> {
    let mut parts = s.split(',').map(str::trim);
    let Some(azimuth) = parts.next().and_then(|p| p.parse::<f64>().ok()) else { return None };
    let Some(elevation) = parts.next().and_then(|p| p.parse::<f64>().ok()) else { return None };
    if parts.next().is_some() {
        return None;
    }
    compass_dir(model, azimuth, elevation)
}

/// Toward-sun direction (drawing space) for a date and time at the drawing's site.
fn clock_dir(model: &ArchModel, date: &str, time: &str) -> Option<[f64; 3]> {
    let site = model.site.as_ref()?;
    let sun = sun_position(site.latitude, date, time)?;
    Some(true_to_drawing(Some(site), sun_dir(&sun)))
}

/// The direction a named sun angle gives: date and time need a site (`None` without one).
pub(crate) fn sun_angle_dir(model: &ArchModel, a: &SunAngle) -> Option<[f64; 3]> {
    match (&a.date, &a.time, a.azimuth, a.elevation) {
        (Some(d), Some(t), None, None) => clock_dir(model, d, t),
        (None, None, Some(az), Some(el)) => compass_dir(model, az, el),
        _ => None,
    }
}

/// The sun direction a look asks for: the explicit one, else its named angle's, else `None`
/// (the default light).
pub fn effective_sun_dir(model: &ArchModel, look: &Look, explicit: Option<[f64; 3]>) -> Option<[f64; 3]> {
    if explicit.is_some() {
        return explicit;
    }
    let name = look.sun.angle.as_ref()?;
    model.sun_angles.iter().find(|a| &a.name == name).and_then(|a| sun_angle_dir(model, a)).or_else(|| compass_angle(model, name))
}

/// The look a view uses: the camera's own, else the global one with the drawing's backdrop (and a
/// legacy camera's light set).
pub fn effective_look(model: &ArchModel, camera: Option<&Camera3d>) -> Look {
    if let Some(l) = camera.and_then(|c| c.look.as_ref()) {
        return l.clone();
    }
    let mut l = model.look.clone();
    l.backdrop = model.backdrop.clone();
    if let Some(set) = camera.and_then(|c| c.light_set.as_ref()) {
        l.light_set = Some(set.clone());
    }
    l
}

/// The drawing's global look with its backdrop.
fn global_look(model: &ArchModel) -> Look {
    let mut l = model.look.clone();
    l.backdrop = model.backdrop.clone();
    l
}

/// A look as JSON, with exactly the keys the acceptance checks compare, and `windowStops` where it is set.
pub(crate) fn describe_look(l: &Look) -> Value {
    let enum_name = |v: Result<Value, serde_json::Error>| v.unwrap_or(Value::Null);
    let mut out = json!({
        "technique": enum_name(serde_json::to_value(l.technique)),
        "exposure": match l.exposure {
            ExposureSetting::Auto => json!("auto"),
            ExposureSetting::Manual { ev100 } => json!({"ev100": ev100}),
        },
        "toneMap": enum_name(serde_json::to_value(l.tone_map)),
        "sun": {"on": l.sun.on, "intensity": l.sun.intensity, "shadows": l.sun.shadows, "angle": l.sun.angle, "disc": l.sun.disc},
        "projection": enum_name(serde_json::to_value(l.lens.projection)),
        "compression": l.lens.compression,
        "shift": l.lens.shift,
        "aperture": l.lens.aperture,
        "focus": l.lens.focus,
        "film": {
            "bloom": l.film.bloom,
            "bloomThreshold": l.film.bloom_threshold,
            "vignette": l.film.vignette,
            "whiteBalance": l.film.white_balance,
            "contrast": l.film.contrast,
            "saturation": l.film.saturation,
            "lift": l.film.lift,
        },
        "sky": {
            "on": l.sky.on,
            "turbidity": l.sky.turbidity,
            "stars": l.sky.stars,
            "moon": {"lux": l.sky.moon.lux, "azimuth": l.sky.moon.azimuth, "elevation": l.sky.moon.elevation},
        },
        "backdrop": l.backdrop.as_ref().map_or(Value::Null, describe_backdrop),
        "lightSet": l.light_set,
        "cutaway": l.cutaway,
        "clip": l.clip.as_ref().map_or(Value::Null, |c| json!({"min": c.min, "max": c.max})),
        "nearClip": l.near_clip,
    });
    if let Some(o) = out.as_object_mut().filter(|_| l.window_stops != 0.0) {
        o.insert("windowStops".into(), json!(l.window_stops));
    }
    if !l.bounce_light {
        if let Some(o) = out.as_object_mut() {
            o.insert("bounceLight".into(), json!(false));
        }
    }
    if !l.sky.picture_sun {
        out["sky"]["pictureSun"] = json!(false);
    }
    out
}

fn parse_technique(cmd: &str, v: &Value) -> Result<Technique, EngineError> {
    match v.as_str() {
        Some("standard") => Ok(Technique::Standard),
        Some("path") => Ok(Technique::Path),
        Some("clay") => Ok(Technique::Clay),
        Some("technical") => Ok(Technique::Technical),
        Some("photoreal") => Ok(Technique::Photoreal),
        _ => Err(parse_err(cmd, "technique", v, "standard, path, clay, technical or photoreal")),
    }
}

fn parse_tone_map(cmd: &str, v: &Value) -> Result<ToneMap, EngineError> {
    match v.as_str() {
        Some("aces") => Ok(ToneMap::Aces),
        Some("hable") => Ok(ToneMap::Hable),
        Some("none") => Ok(ToneMap::None),
        _ => Err(parse_err(cmd, "toneMap", v, "aces, hable or none")),
    }
}

/// `exposure`: "auto" or {ev100}.
fn parse_exposure(cmd: &str, v: &Value, look: &mut Look) -> Result<(), EngineError> {
    match v {
        Value::String(s) if s == "auto" => look.exposure = ExposureSetting::Auto,
        Value::Object(o) => {
            check_keys(cmd, "`exposure`", o, &["ev100"])?;
            let ev = o.get("ev100").ok_or_else(|| bad(cmd, "`exposure` needs `ev100`"))?;
            look.exposure = ExposureSetting::Manual { ev100: num_of(cmd, "exposure.ev100", ev)? };
        }
        _ => return Err(parse_err(cmd, "exposure", v, "\"auto\" or {ev100: -10..24}")),
    }
    Ok(())
}

fn parse_sun(cmd: &str, model: &ArchModel, v: &Value, render: bool, look: &mut Look) -> Result<Option<[f64; 3]>, EngineError> {
    match v {
        Value::Bool(false) => {
            look.sun.on = false;
            if render {
                look.sky.on = false;
            }
            Ok(None)
        }
        Value::String(s) if s == "default" => Ok(None),
        Value::Object(o) => {
            check_keys(cmd, "`sun`", o, &["on", "intensity", "shadows", "angle", "disc", "date", "time", "azimuth", "elevation"])?;
            if let Some(x) = o.get("on") {
                look.sun.on = bool_of(cmd, "sun.on", x)?;
            }
            if let Some(x) = o.get("intensity") {
                look.sun.intensity = num_of(cmd, "sun.intensity", x)?;
            }
            if let Some(x) = o.get("shadows") {
                look.sun.shadows = bool_of(cmd, "sun.shadows", x)?;
            }
            if let Some(x) = o.get("disc") {
                look.sun.disc = num_of(cmd, "sun.disc", x)?;
            }
            let angle = match o.get("angle") {
                None => None,
                Some(Value::Null) => {
                    look.sun.angle = None;
                    None
                }
                Some(Value::String(name)) => {
                    let dir = model
                        .sun_angles
                        .iter()
                        .find(|a| &a.name == name)
                        .and_then(|a| sun_angle_dir(model, a))
                        .or_else(|| compass_angle(model, name));
                    if dir.is_none() {
                        return Err(bad(cmd, format!("no sun angle named `{name}`")));
                    }
                    look.sun.angle = Some(name.clone());
                    Some(dir)
                }
                Some(x) => return Err(parse_err(cmd, "sun.angle", x, "a sun angle name or null")),
            };
            let clock = o.contains_key("date") || o.contains_key("time");
            let compass = o.contains_key("azimuth") || o.contains_key("elevation");
            if !clock && !compass {
                return Ok(if render { angle.flatten() } else { None });
            }
            if !render {
                return Err(bad(
                    cmd,
                    "a sun direction (date/time or azimuth/elevation) applies to one render, not to the look: save it with sunangle",
                ));
            }
            if (clock && compass) || angle.is_some() {
                return Err(bad(cmd, "give one sun direction: date and time, azimuth and elevation, or `angle`"));
            }
            if clock {
                let (Some(d), Some(t)) = (o.get("date"), o.get("time")) else {
                    return Err(bad(cmd, "`sun` needs both `date` and `time`"));
                };
                let (Some(ds), Some(ts)) = (d.as_str(), t.as_str()) else {
                    return Err(bad(cmd, format!("`sun.date` and `sun.time` must be strings, not {d} and {t}")));
                };
                if model.site.is_none() {
                    return Err(bad(cmd, "sun needs a site location: run site first"));
                }
                clock_dir(model, ds, ts).map(Some).ok_or_else(|| bad(cmd, format!("invalid sun date or time: {ds} {ts}")))
            } else {
                let (Some(a), Some(e)) = (o.get("azimuth"), o.get("elevation")) else {
                    return Err(bad(cmd, "`sun` needs both `azimuth` and `elevation`"));
                };
                let (az, el) = (num_of(cmd, "sun.azimuth", a)?, num_of(cmd, "sun.elevation", e)?);
                compass_dir(model, az, el).map(Some).ok_or_else(|| bad(cmd, format!("`sun.elevation` must be from -90 to 90, not {el}")))
            }
        }
        _ => Err(parse_err(cmd, "sun", v, "false, \"default\" or an object")),
    }
}

/// The `{pick: [x, y]}` form of `focus`: the pixel to focus on, `None` for any other value.
/// A caller that renders resolves it to a distance along the view axis.
pub(crate) fn focus_pick(v: &Value) -> Result<Option<[f64; 2]>, EngineError> {
    let Value::Object(o) = v else { return Ok(None) };
    let cmd = "focus";
    check_keys(cmd, "`focus`", o, &["pick"])?;
    let p = o.get("pick").ok_or_else(|| bad(cmd, "`focus` object needs `pick: [x, y]`"))?;
    let arr = p.as_array().filter(|a| a.len() == 2).ok_or_else(|| parse_err(cmd, "focus.pick", p, "[x, y]"))?;
    let (Some(x), Some(y)) = (arr.first(), arr.get(1)) else { return Err(parse_err(cmd, "focus.pick", p, "[x, y]")) };
    let (x, y) = (num_of(cmd, "focus.pick", x)?, num_of(cmd, "focus.pick", y)?);
    if x < 0.0 || y < 0.0 {
        return Err(bad(cmd, format!("`focus.pick` must be a pixel inside the image, not {p}")));
    }
    Ok(Some([x, y]))
}

fn parse_projection(cmd: &str, v: &Value) -> Result<LensProjection, EngineError> {
    match v.as_str() {
        Some("rectilinear") => Ok(LensProjection::Rectilinear),
        Some("panini") => Ok(LensProjection::Panini),
        _ => Err(parse_err(cmd, "projection", v, "rectilinear or panini")),
    }
}

fn opt_num(cmd: &str, key: &str, v: &Value) -> Result<Option<f64>, EngineError> {
    if v.is_null() { Ok(None) } else { num_of(cmd, key, v).map(Some) }
}

/// `focus`: null, metres, or (where `allow_pick`) the pick form, which leaves the look alone.
fn parse_focus(cmd: &str, v: &Value, allow_pick: bool, look: &mut Look) -> Result<(), EngineError> {
    if v.is_object() {
        if !allow_pick {
            return Err(bad(cmd, "`focus: {pick}` needs a render: give a distance in metres or null"));
        }
        focus_pick(v)?;
        return Ok(());
    }
    look.lens.focus = opt_num(cmd, "focus", v).map_err(|_| parse_err(cmd, "focus", v, "null or a distance in metres"))?;
    Ok(())
}

fn parse_film(cmd: &str, v: &Value, look: &mut Look) -> Result<(), EngineError> {
    match v {
        Value::Null => look.film = Film::default(),
        Value::String(s) if s == "photoreal" => look.film = Film::photoreal(),
        Value::Object(o) => {
            check_keys(cmd, "`film`", o, &["bloom", "bloomThreshold", "vignette", "whiteBalance", "contrast", "saturation", "lift"])?;
            let f = &mut look.film;
            if let Some(x) = o.get("bloom") {
                f.bloom = num_of(cmd, "film.bloom", x)?;
            }
            if let Some(x) = o.get("bloomThreshold") {
                f.bloom_threshold = num_of(cmd, "film.bloomThreshold", x)?;
            }
            if let Some(x) = o.get("vignette") {
                f.vignette = num_of(cmd, "film.vignette", x)?;
            }
            if let Some(x) = o.get("whiteBalance") {
                f.white_balance = opt_num(cmd, "film.whiteBalance", x)?;
            }
            if let Some(x) = o.get("contrast") {
                f.contrast = num_of(cmd, "film.contrast", x)?;
            }
            if let Some(x) = o.get("saturation") {
                f.saturation = num_of(cmd, "film.saturation", x)?;
            }
            if let Some(x) = o.get("lift") {
                f.lift = num_of(cmd, "film.lift", x)?;
            }
        }
        _ => return Err(parse_err(cmd, "film", v, "null, \"photoreal\" or an object")),
    }
    Ok(())
}

fn parse_sky(cmd: &str, v: &Value, look: &mut Look) -> Result<(), EngineError> {
    match v {
        Value::Bool(b) => look.sky.on = *b,
        Value::Object(o) => {
            check_keys(cmd, "`sky`", o, &["on", "turbidity", "stars", "moon", "pictureSun"])?;
            if let Some(x) = o.get("on") {
                look.sky.on = bool_of(cmd, "sky.on", x)?;
            }
            if let Some(x) = o.get("turbidity") {
                look.sky.turbidity = num_of(cmd, "sky.turbidity", x)?;
            }
            if let Some(x) = o.get("stars") {
                look.sky.stars = bool_of(cmd, "sky.stars", x)?;
            }
            if let Some(x) = o.get("pictureSun") {
                look.sky.picture_sun = bool_of(cmd, "sky.pictureSun", x)?;
            }
            if let Some(m) = o.get("moon") {
                let Value::Object(mo) = m else { return Err(parse_err(cmd, "sky.moon", m, "an object")) };
                check_keys(cmd, "`sky.moon`", mo, &["lux", "azimuth", "elevation"])?;
                if let Some(x) = mo.get("lux") {
                    look.sky.moon.lux = num_of(cmd, "sky.moon.lux", x)?;
                }
                if let Some(x) = mo.get("azimuth") {
                    look.sky.moon.azimuth = num_of(cmd, "sky.moon.azimuth", x)?;
                }
                if let Some(x) = mo.get("elevation") {
                    look.sky.moon.elevation = num_of(cmd, "sky.moon.elevation", x)?;
                }
            }
        }
        _ => return Err(parse_err(cmd, "sky", v, "true, false or an object")),
    }
    Ok(())
}

fn parse_vec3(cmd: &str, key: &str, v: Option<&Value>) -> Result<[f64; 3], EngineError> {
    let missing = || bad(cmd, format!("`{key}` is required"));
    let v = v.ok_or_else(missing)?;
    let arr = v.as_array().filter(|a| a.len() == 3).ok_or_else(|| parse_err(cmd, key, v, "[x,y,z]"))?;
    let mut out = [0.0; 3];
    for (slot, x) in out.iter_mut().zip(arr) {
        *slot = num_of(cmd, key, x)?;
    }
    Ok(out)
}

fn parse_clip(cmd: &str, v: &Value, look: &mut Look) -> Result<(), EngineError> {
    match v {
        Value::Null => look.clip = None,
        Value::Object(o) => {
            check_keys(cmd, "`clip`", o, &["min", "max"])?;
            look.clip = Some(ClipBox {
                min: parse_vec3(cmd, "clip.min", o.get("min"))?,
                max: parse_vec3(cmd, "clip.max", o.get("max"))?,
                ..Default::default()
            });
        }
        _ => return Err(parse_err(cmd, "clip", v, "null or {min, max}")),
    }
    Ok(())
}

/// Apply the look keys in `params` to `look` (all or nothing: `look` is untouched on an error).
/// With `render` the keys are one render's own: `sun: false` is the legacy night (sky off too) and a sun
/// direction (`date`+`time`, or compass `azimuth`+`elevation`) is allowed. Returns the explicit
/// toward-sun direction, drawing space, when one was given.
pub(crate) fn apply_look_params(
    cmd: &str,
    params: &Value,
    model: &ArchModel,
    look: &mut Look,
    render: bool,
) -> Result<Option<[f64; 3]>, EngineError> {
    apply_look_params_with(cmd, params, model, look, render, render)
}

/// [`apply_look_params`] with `allow_pick` saying whether `focus: {pick}` is accepted (left for the
/// caller to resolve, `look.lens.focus` untouched): `render` and `camera` allow it.
pub(crate) fn apply_look_params_with(
    cmd: &str,
    params: &Value,
    model: &ArchModel,
    look: &mut Look,
    render: bool,
    allow_pick: bool,
) -> Result<Option<[f64; 3]>, EngineError> {
    let Some(obj) = params.as_object() else {
        return if params.is_null() { Ok(None) } else { Err(bad(cmd, "params must be an object")) };
    };
    let mut work = look.clone();
    let mut dir = None;
    for key in LOOK_KEYS {
        let Some(v) = obj.get(*key) else { continue };
        match *key {
            "technique" => work.technique = parse_technique(cmd, v)?,
            "exposure" => parse_exposure(cmd, v, &mut work)?,
            "toneMap" => work.tone_map = parse_tone_map(cmd, v)?,
            "sun" => dir = parse_sun(cmd, model, v, render, &mut work)?,
            "sky" => parse_sky(cmd, v, &mut work)?,
            "lightSet" => match v {
                Value::Null => work.light_set = None,
                Value::String(n) if model.light_sets.iter().any(|s| s.name == n.trim()) => work.light_set = Some(n.trim().to_string()),
                Value::String(n) => return Err(bad(cmd, format!("unknown light set `{n}`"))),
                _ => return Err(parse_err(cmd, "lightSet", v, "a light set name or null")),
            },
            "cutaway" => work.cutaway = bool_of(cmd, "cutaway", v)?,
            "clip" => parse_clip(cmd, v, &mut work)?,
            "projection" => work.lens.projection = parse_projection(cmd, v)?,
            "compression" => work.lens.compression = num_of(cmd, "compression", v)?,
            "shift" => work.lens.shift = num_of(cmd, "shift", v)?,
            "aperture" => {
                work.lens.aperture = opt_num(cmd, "aperture", v).map_err(|_| parse_err(cmd, "aperture", v, "null or an f-number"))?;
            }
            "focus" => parse_focus(cmd, v, allow_pick, &mut work)?,
            "film" => parse_film(cmd, v, &mut work)?,
            "windowStops" => work.window_stops = num_of(cmd, "windowStops", v)?,
            "bounceLight" => work.bounce_light = bool_of(cmd, "bounceLight", v)?,
            "nearClip" => match v {
                Value::Null => work.near_clip = None,
                _ => work.near_clip = Some(num_of(cmd, "nearClip", v)?),
            },
            _ => {}
        }
    }
    work.validate().map_err(|e| bad(cmd, e))?;
    *look = work;
    Ok(dir)
}

/// Report or set the drawing's global look.
fn run_look(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let model = &s.doc()?.arch;
    if !params.is_object() && !params.is_null() {
        return Err(bad("look", "params must be an object"));
    }
    let mut look = model.look.clone();
    let before = look.clone();
    apply_look_params("look", params, model, &mut look, false)?;
    look.backdrop = None;
    if look != before {
        let d = s.doc_mut()?;
        d.arch.look = look;
        d.touch_arch();
    }
    Ok(json!({"look": describe_look(&global_look(&s.doc()?.arch))}))
}

fn resolved_sun(model: &ArchModel, a: &SunAngle) -> Option<(f64, f64, [f64; 3])> {
    match (&a.date, &a.time, a.azimuth, a.elevation) {
        (Some(date), Some(time), None, None) => {
            let site = model.site.as_ref()?;
            let sun = sun_position(site.latitude, date, time)?;
            let dir = true_to_drawing(Some(site), sun_dir(&sun));
            Some((sun.azimuth_deg, sun.elevation_deg, dir))
        }
        (None, None, Some(azimuth), Some(elevation)) => {
            if !azimuth.is_finite() || !elevation.is_finite() || !(-90.0..=90.0).contains(&elevation) {
                return None;
            }
            let dir = true_to_drawing(model.site.as_ref(), sun_dir(&Sun { azimuth_deg: azimuth, elevation_deg: elevation, ..Sun::default() }));
            Some((azimuth, elevation, dir))
        }
        _ => None,
    }
}

/// `arch.inspect` keys `look` (the global look) and `sunAngles`.
pub(crate) fn inspect_look(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    if p.get("look").and_then(Value::as_bool).unwrap_or(false) {
        out.insert("look".to_string(), describe_look(&global_look(model)));
    }
    if p.get("sunAngles").and_then(Value::as_bool).unwrap_or(false) {
        let list: Vec<Value> = model
            .sun_angles
            .iter()
            .map(|a| {
                let resolved = resolved_sun(model, a);
                let (sun_azimuth, sun_elevation, dir) = resolved.unwrap_or((f64::NAN, f64::NAN, [0.0; 3]));
                let ok = sun_azimuth.is_finite() && sun_elevation.is_finite();
                json!({
                    "name": a.name,
                    "date": a.date,
                    "time": a.time,
                    "azimuth": a.azimuth,
                    "elevation": a.elevation,
                    "dir": ok.then_some(dir),
                    "sunElevation": ok.then_some(sun_elevation),
                    "sunAzimuth": ok.then_some(sun_azimuth),
                })
            })
            .collect();
        out.insert("sunAngles".to_string(), Value::Array(list));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::site::SiteLocation;

    fn model() -> ArchModel {
        ArchModel::default()
    }

    fn site_model(true_north: f64) -> ArchModel {
        let mut m = model();
        m.site = Some(SiteLocation { latitude: 51.05, true_north, ..SiteLocation::default() });
        m
    }

    fn apply(m: &ArchModel, p: Value, render: bool) -> Result<(Look, Option<[f64; 3]>), EngineError> {
        let mut l = Look::default();
        let d = apply_look_params("look", &p, m, &mut l, render)?;
        Ok((l, d))
    }

    #[test]
    fn look_command_report_set_undo_refuse() {
        let mut s = Session::new();
        let r = s.execute("look", &json!({})).unwrap();
        assert_eq!(r["look"]["toneMap"], "aces");
        assert_eq!(r["look"]["exposure"], json!("auto"));
        assert_eq!(r["look"]["sun"]["intensity"], 100000.0);
        assert!(r["look"]["backdrop"].is_null() && r["look"]["clip"].is_null());
        let r = s.execute("look", &json!({"exposure": {"ev100": 3}, "toneMap": "hable", "cutaway": true})).unwrap();
        assert_eq!(r["look"]["exposure"], json!({"ev100": 3.0}));
        assert_eq!(s.doc().unwrap().arch.look.tone_map, ToneMap::Hable);
        // Refused: nothing changes, not even the valid key beside the bad one.
        for bad_params in [
            json!({"toneMap": "filmic", "technique": "path"}),
            json!({"exposure": 5}),
            json!({"exposure": {"ev100": 99}}),
            json!({"sun": {"date": "2026-06-21", "time": "12:00"}}),
            json!({"sun": {"azimuth": 90, "elevation": 30}}),
            json!({"sun": {"angle": "Nope"}}),
            json!({"clip": {"min": [0, 0, 0], "max": [0, 1, 1]}}),
            json!({"nearClip": 0}),
            json!({"lightSet": "Nope"}),
            json!({"backdrop": {"kind": "sky"}}),
            json!({"bogus": 1}),
        ] {
            assert!(s.execute("look", &bad_params).is_err(), "should refuse {bad_params}");
        }
        assert_eq!(s.doc().unwrap().arch.look.technique, Technique::Standard);
        assert_eq!(s.doc().unwrap().arch.look.tone_map, ToneMap::Hable);
        assert_eq!(s.undo().unwrap(), Some("Render Look".to_string()));
        assert!(s.doc().unwrap().arch.look.is_default() || s.doc().unwrap().arch.look.tone_map == ToneMap::Aces);
    }

    #[test]
    fn apply_look_params_sun_forms() {
        let m = site_model(0.0);
        let (l, d) = apply(&m, json!({"sun": false}), true).unwrap();
        assert!(!l.sun.on && !l.sky.on && d.is_none());
        let (l, _) = apply(&m, json!({"sun": false}), false).unwrap();
        assert!(!l.sun.on && l.sky.on);
        let (_, d) = apply(&m, json!({"sun": "default"}), true).unwrap();
        assert!(d.is_none());
        let (l, d) = apply(&m, json!({"sun": {"intensity": 5000, "shadows": false, "azimuth": 90, "elevation": 30}}), true).unwrap();
        assert_eq!((l.sun.intensity, l.sun.shadows), (5000.0, false));
        let d = d.unwrap();
        assert!((d[0] - 30f64.to_radians().cos()).abs() < 1e-9 && d[1].abs() < 1e-9 && (d[2] - 0.5).abs() < 1e-9, "{d:?}");
        // A night sun is accepted.
        let (_, d) = apply(&m, json!({"sun": {"date": "2026-06-21", "time": "02:00"}}), true).unwrap();
        assert!(d.unwrap()[2] < 0.0);
        // True north turns the compass direction.
        let (_, d) = apply(&site_model(90.0), json!({"sun": {"azimuth": 0, "elevation": 0}}), true).unwrap();
        assert!((d.unwrap()[0] + 1.0).abs() < 1e-9);
        // No site: compass works, date/time is refused.
        assert!(apply(&model(), json!({"sun": {"azimuth": 90, "elevation": 30}}), true).is_ok());
        assert!(apply(&model(), json!({"sun": {"date": "2026-06-21", "time": "12:00"}}), true).is_err());
        // Refusals.
        for p in [
            json!({"sun": {"azimuth": 90}}),
            json!({"sun": {"azimuth": 90, "elevation": 91}}),
            json!({"sun": {"azimuth": 90, "elevation": 30, "date": "2026-06-21", "time": "12:00"}}),
            json!({"sun": {"azimuth": 90, "elevation": 30, "angle": "x"}}),
            json!({"sun": true}),
            json!({"sun": "off"}),
            json!({"sun": {"bogus": 1}}),
            json!({"sky": {"turbidity": 50}}),
            json!({"sky": {"pictureSun": 1}}),
            json!({"sky": {"moon": {"lux": -1}}}),
        ] {
            assert!(apply(&m, p.clone(), true).is_err(), "should refuse {p}");
        }
        // A named angle must exist; one that does is used.
        let mut m2 = site_model(0.0);
        m2.sun_angles.push(SunAngle { name: "noon".into(), azimuth: Some(180.0), elevation: Some(60.0), ..Default::default() });
        let (l, d) = apply(&m2, json!({"sun": {"angle": "noon"}}), false).unwrap();
        assert_eq!(l.sun.angle.as_deref(), Some("noon"));
        assert!(d.is_none());
        assert!(effective_sun_dir(&m2, &l, None).is_some_and(|d| d[2] > 0.8));
        assert!(effective_sun_dir(&m2, &l, Some([0.0, 0.0, 1.0])) == Some([0.0, 0.0, 1.0]));
        // A factor on the path tracer's exposure has a name of its own, `exposureFactor`.
        assert!(apply(&m, json!({"exposure": 0.5}), true).is_err());
    }

    #[test]
    fn look_reports_neutral_lens_film_and_disc() {
        let mut s = Session::new();
        let l = s.execute("look", &json!({})).unwrap()["look"].clone();
        let lens = json!({"projection": "rectilinear", "compression": 0.7, "shift": 0.0, "aperture": null, "focus": null});
        assert!(lens.as_object().unwrap().iter().all(|(k, v)| l[k] == *v), "{l}");
        assert_eq!(
            l["film"],
            json!({"bloom": 0.0, "bloomThreshold": 1.0, "vignette": 0.0, "whiteBalance": null, "contrast": 1.0, "saturation": 1.0, "lift": 0.0})
        );
        assert_eq!(l["sun"]["disc"], json!(0.0));
    }

    #[test]
    fn look_sets_and_refuses_lens_keys() {
        let mut s = Session::new();
        let r = s.execute("look", &json!({"projection": "panini", "compression": 0.5, "shift": 0.25, "aperture": 2.8, "focus": 4})).unwrap();
        let lens = json!({"projection": "panini", "compression": 0.5, "shift": 0.25, "aperture": 2.8, "focus": 4.0});
        assert!(lens.as_object().unwrap().iter().all(|(k, v)| r["look"][k] == *v), "{r}");
        let r = s.execute("look", &json!({"aperture": null, "focus": null})).unwrap();
        assert!(r["look"]["aperture"].is_null() && r["look"]["focus"].is_null());
        for p in [
            json!({"projection": "fisheye"}),
            json!({"compression": 1.5}),
            json!({"shift": -2}),
            json!({"aperture": 0.1}),
            json!({"aperture": "f2"}),
            json!({"focus": 0}),
            json!({"focus": 20000}),
            json!({"focus": {"pick": [1, 2]}}),
            json!({"shift": 0.1, "compression": "x"}),
        ] {
            assert!(s.execute("look", &p).is_err(), "should refuse {p}");
        }
        assert_eq!(s.doc().unwrap().arch.look.lens.shift, 0.25);
        assert_eq!(focus_pick(&json!({"pick": [3, 4]})).unwrap(), Some([3.0, 4.0]));
        assert_eq!(focus_pick(&json!(2.0)).unwrap(), None);
        assert!(focus_pick(&json!({"pick": [1]})).is_err());
        let mut l = Look::default();
        apply_look_params("render", &json!({"focus": {"pick": [1, 2]}}), &model(), &mut l, true).unwrap();
        assert_eq!(l.lens.focus, None);
    }

    #[test]
    fn film_object_and_photoreal_and_null_forms() {
        let mut s = Session::new();
        let r = s.execute("look", &json!({"film": {"bloom": 0.3, "whiteBalance": 5000}})).unwrap();
        assert_eq!(r["look"]["film"]["bloom"], json!(0.3));
        assert_eq!(r["look"]["film"]["whiteBalance"], json!(5000.0));
        let r = s.execute("look", &json!({"film": {"vignette": 0.2}})).unwrap();
        assert_eq!(r["look"]["film"]["bloom"], json!(0.3));
        assert_eq!(r["look"]["film"]["vignette"], json!(0.2));
        let r = s.execute("look", &json!({"film": {"whiteBalance": null}})).unwrap();
        assert!(r["look"]["film"]["whiteBalance"].is_null());
        let r = s.execute("look", &json!({"film": "photoreal"})).unwrap();
        assert_eq!(r["look"]["film"]["bloom"], json!(0.1));
        assert_eq!(r["look"]["film"]["vignette"], json!(0.15));
        assert_eq!(r["look"]["film"]["contrast"], json!(1.05));
        let r = s.execute("look", &json!({"film": null})).unwrap();
        assert_eq!(r["look"]["film"]["bloom"], json!(0.0));
        assert!(s.doc().unwrap().arch.look.film.is_neutral());
        for p in [
            json!({"film": "vintage"}),
            json!({"film": {"glow": 1}}),
            json!({"film": {"bloom": 2}}),
            json!({"film": {"bloomThreshold": 0}}),
            json!({"film": {"whiteBalance": 100}}),
            json!({"film": {"contrast": 3}}),
            json!({"film": {"saturation": -1}}),
            json!({"film": {"lift": 1}}),
            json!({"film": 5}),
        ] {
            assert!(s.execute("look", &p).is_err(), "should refuse {p}");
        }
    }

    #[test]
    fn camera_save_captures_lens_and_film() {
        let mut s = Session::new();
        s.execute("camera", &json!({"name": "c1", "azimuth": 30, "elevation": 20, "distance": 12, "projection": "panini", "shift": 0.1, "film": "photoreal", "sun": {"disc": 0.53}})).unwrap();
        let l = s.doc().unwrap().arch.camera_by_name("c1").and_then(|c| c.look.clone()).unwrap();
        assert_eq!(l.lens.projection, LensProjection::Panini);
        assert_eq!(l.lens.shift, 0.1);
        assert_eq!(l.film, Film::photoreal());
        assert_eq!(l.sun.disc, 0.53);
        s.execute("camera.edit", &json!({"name": "c1", "aperture": 4.0})).unwrap();
        let l = s.doc().unwrap().arch.camera_by_name("c1").and_then(|c| c.look.clone()).unwrap();
        assert_eq!((l.lens.aperture, l.lens.projection), (Some(4.0), LensProjection::Panini));
        assert!(s.execute("camera.edit", &json!({"name": "c1", "focus": {"pick": [1, 1]}})).is_err());
        assert!(s.execute("camera.edit", &json!({"name": "c1", "shift": 5})).is_err());
        let r = s.execute("arch.inspect", &json!({"cameras": true})).unwrap();
        assert_eq!(r["cameras"][0]["look"]["projection"], json!("panini"));
        assert!(s.doc().unwrap().arch.look.lens.is_default());
    }

    #[test]
    fn sun_disc_alone_keeps_the_direction() {
        let m = site_model(0.0);
        let (l, d) = apply(&m, json!({"sun": {"disc": 0.53}}), true).unwrap();
        assert_eq!(l.sun.disc, 0.53);
        assert!(d.is_none());
        let (l, d) = apply(&m, json!({"sun": {"disc": 1.0, "azimuth": 90, "elevation": 30}}), true).unwrap();
        assert_eq!(l.sun.disc, 1.0);
        assert!(d.is_some());
        assert!(apply(&m, json!({"sun": {"disc": 11}}), true).is_err());
        assert!(apply(&m, json!({"sun": {"disc": "wide"}}), false).is_err());
        let mut s = Session::new();
        let r = s.execute("look", &json!({"sun": {"disc": 0.5}})).unwrap();
        assert_eq!(r["look"]["sun"]["disc"], json!(0.5));
    }

    #[test]
    fn technique_photoreal_parses_and_echoes() {
        let mut s = Session::new();
        let r = s.execute("look", &json!({"technique": "photoreal"})).unwrap();
        assert_eq!(r["look"]["technique"], json!("photoreal"));
        assert_eq!(s.doc().unwrap().arch.look.technique, Technique::Photoreal);
        assert!(s.execute("look", &json!({"technique": "photo"})).is_err());
    }

    #[test]
    fn effective_look_prefers_the_camera() {
        let mut m = model();
        m.look.tone_map = ToneMap::Hable;
        m.backdrop = Some(cadcraft_doc::arch::Backdrop::Sky);
        let l = effective_look(&m, None);
        assert_eq!(l.tone_map, ToneMap::Hable);
        assert_eq!(l.backdrop, Some(cadcraft_doc::arch::Backdrop::Sky));
        let legacy = Camera3d { name: "c".into(), light_set: Some("Evening".into()), ..Default::default() };
        assert_eq!(effective_look(&m, Some(&legacy)).light_set.as_deref(), Some("Evening"));
        assert_eq!(effective_look(&m, Some(&legacy)).tone_map, ToneMap::Hable);
        let own = Look { tone_map: ToneMap::None, ..Look::default() };
        let cam = Camera3d { name: "d".into(), look: Some(own.clone()), light_set: Some("Evening".into()), ..Default::default() };
        assert_eq!(effective_look(&m, Some(&cam)), own);
        let d = describe_look(&own);
        let keys: Vec<&str> = d.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
        assert_eq!(keys.len(), 16, "{keys:?}");
    }

    #[test]
    fn view_look_uses_active_camera() {
        let mut d = cadcraft_doc::Drawing::new_imperial();
        d.arch.look.tone_map = ToneMap::Hable;
        let cam = Camera3d {
            name: "active".into(),
            kind: cadcraft_doc::arch::CameraKind::Overview,
            level: Some(2),
            lower_levels: Some(false),
            look: Some(Look { tone_map: ToneMap::None, ..Look::default() }),
            ..Default::default()
        };
        d.arch.cameras.push(cam.clone());
        d.arch.active_camera = Some("active".to_string());

        let v = crate::view_look(&d);
        assert_eq!(v.look.tone_map, ToneMap::None);
        assert_eq!(v.overview, Some((2, false)));
        assert_eq!(v.sun_dir, None);
    }

    #[test]
    fn look_empty_params_returns_current_look() {
        let mut s = Session::new();
        let r = s.execute("look", &json!({})).unwrap();
        assert!(r["look"].is_object());
        assert_eq!(r["look"]["toneMap"], "aces");
    }

    #[test]
    fn look_exposure_forms() {
        let mut s = Session::new();
        // auto
        let r = s.execute("look", &json!({"exposure": "auto"})).unwrap();
        assert_eq!(r["look"]["exposure"], json!("auto"));
        // fixed
        let r = s.execute("look", &json!({"exposure": {"ev100": 5}})).unwrap();
        assert_eq!(r["look"]["exposure"], json!({"ev100": 5.0}));
        // `mode` is no longer taken
        for mode in ["auto", "manual", "weird"] {
            let exposure = json!({"mode": mode});
            assert!(s.execute("look", &json!({ "exposure": exposure })).is_err(), "{mode}");
        }
        // nothing in it
        assert!(s.execute("look", &json!({"exposure": {}})).is_err());
    }

    #[test]
    fn look_sun_angle_null_clears_it() {
        let mut s = Session::new();
        let doc = s.doc_mut().unwrap();
        doc.arch.sun_angles.push(cadcraft_doc::arch::SunAngle {
            name: "test".into(),
            azimuth: Some(90.0),
            elevation: Some(45.0),
            ..Default::default()
        });
        doc.touch_arch();
        let r = s.execute("look", &json!({"sun": {"angle": "test"}})).unwrap();
        assert_eq!(r["look"]["sun"]["angle"], json!("test"));
        let r = s.execute("look", &json!({"sun": {"angle": null}})).unwrap();
        assert!(r["look"]["sun"]["angle"].is_null());
    }

    #[test]
    fn look_film_object_unknown_key_refused() {
        let mut s = Session::new();
        assert!(s.execute("look", &json!({"film": {"bloom": 0.1, "glow": 0.5}})).is_err());
        let r = s.execute("look", &json!({"film": {"bloom": 0.1}})).unwrap();
        assert_eq!(r["look"]["film"]["bloom"], json!(0.1));
    }

    #[test]
    fn bounce_light_is_on_by_default_and_one_undo_step() {
        let mut s = Session::new();
        assert!(s.execute("look", &json!({})).unwrap()["look"].get("bounceLight").is_none(), "told only where it is off");
        assert!(s.doc().unwrap().arch.look.bounce_light);
        assert_eq!(s.execute("look", &json!({"bounceLight": false})).unwrap()["look"]["bounceLight"], json!(false));
        assert!(!s.doc().unwrap().arch.look.bounce_light);
        for bad in [json!("off"), json!(0), json!(null)] {
            let e = s.execute("look", &json!({"bounceLight": bad})).unwrap_err().to_string();
            assert!(e.contains("bounceLight"), "{e}");
            assert!(!s.doc().unwrap().arch.look.bounce_light, "a refused call changes nothing");
        }
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.look.bounce_light, "one undo step back to on");
        s.redo().unwrap();
        assert!(!s.doc().unwrap().arch.look.bounce_light);
    }

    #[test]
    fn window_stops_are_set_kept_refused_and_undone() {
        let mut s = Session::new();
        assert!(s.execute("look", &json!({})).unwrap()["look"].get("windowStops").is_none(), "told only where it is set");
        s.execute("camera", &json!({"name": "outside", "azimuth": 0.0})).unwrap();
        assert_eq!(s.execute("look", &json!({"windowStops": 3})).unwrap()["look"]["windowStops"], json!(3.0));
        for bad in [json!(11), json!(-1), json!("dark"), json!(null), json!([1])] {
            let e = s.execute("look", &json!({"windowStops": bad})).unwrap_err().to_string();
            assert!(e.contains("windowStops"), "{e}");
            assert_eq!(s.doc().unwrap().arch.look.window_stops, 3.0, "a refused call changes nothing");
        }
        // A camera has its own.
        let r = s.execute("camera", &json!({"name": "inside", "azimuth": 0.0, "windowStops": 4})).unwrap();
        let stops: Vec<Value> = r["cameras"].as_array().unwrap().iter().map(|c| c["look"]["windowStops"].clone()).collect();
        assert_eq!(stops, [Value::Null, json!(4.0)]);
        s.undo().unwrap();
        s.undo().unwrap();
        assert_eq!(s.doc().unwrap().arch.look.window_stops, 0.0);
        s.redo().unwrap();
        assert_eq!(s.doc().unwrap().arch.look.window_stops, 3.0);
        // The interactive tool asks for the number, and asks again for what is not one.
        s.start("look").unwrap();
        s.input(Input::Keyword("Windows".to_string())).unwrap();
        s.input(Input::Text("dark".to_string())).unwrap();
        s.input(Input::Text("2.5".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.window_stops, 2.5);
    }

    #[test]
    fn look_clip_nearclip_cutaway() {
        let mut s = Session::new();
        let r = s
            .execute(
                "look",
                &json!({
                    "clip": {"min": [0.0, 0.0, 0.0], "max": [10.0, 10.0, 10.0]},
                    "nearClip": 0.5,
                    "cutaway": true
                }),
            )
            .unwrap();
        assert_eq!(r["look"]["clip"], json!({"min": [0.0, 0.0, 0.0], "max": [10.0, 10.0, 10.0]}));
        assert_eq!(r["look"]["nearClip"], json!(0.5));
        assert_eq!(r["look"]["cutaway"], json!(true));
        let r = s.execute("look", &json!({"clip": null})).unwrap();
        assert!(r["look"]["clip"].is_null());
        let r = s.execute("look", &json!({"nearClip": null})).unwrap();
        assert!(r["look"]["nearClip"].is_null());
    }

    #[test]
    fn look_sky_forms() {
        let mut s = Session::new();
        let r = s.execute("look", &json!({"sky": true})).unwrap();
        assert_eq!(r["look"]["sky"]["on"], json!(true));
        let r = s.execute("look", &json!({"sky": false})).unwrap();
        assert_eq!(r["look"]["sky"]["on"], json!(false));
        let r = s.execute("look", &json!({"sky": {"pictureSun": false}})).unwrap();
        assert_eq!(r["look"]["sky"]["pictureSun"], json!(false));
        let r = s.execute("look", &json!({"sky": {"pictureSun": true}})).unwrap();
        assert!(r["look"]["sky"].get("pictureSun").is_none(), "{r}");
        let r = s.execute("look", &json!({"sky": {"turbidity": 5.0, "stars": true}})).unwrap();
        assert_eq!(r["look"]["sky"]["turbidity"], json!(5.0));
        assert_eq!(r["look"]["sky"]["stars"], json!(true));
        let r = s.execute("look", &json!({"sky": {"moon": {"lux": 5.0, "azimuth": 90.0, "elevation": 30.0}}})).unwrap();
        assert_eq!(r["look"]["sky"]["moon"]["lux"], json!(5.0));
        assert_eq!(r["look"]["sky"]["moon"]["azimuth"], json!(90.0));
        assert_eq!(r["look"]["sky"]["moon"]["elevation"], json!(30.0));
    }

    #[test]
    fn look_all_techniques_and_tonemaps() {
        let mut s = Session::new();
        for t in ["standard", "path", "clay", "technical", "photoreal"] {
            let r = s.execute("look", &json!({"technique": t})).unwrap();
            assert_eq!(r["look"]["technique"], json!(t));
        }
        for m in ["aces", "hable", "none"] {
            let r = s.execute("look", &json!({"toneMap": m})).unwrap();
            assert_eq!(r["look"]["toneMap"], json!(m));
        }
    }

    #[test]
    fn look_focus_pick_refused_in_look() {
        let mut s = Session::new();
        assert!(s.execute("look", &json!({"focus": {"pick": [100, 100]}})).is_err());
        let r = s.execute("look", &json!({"focus": 5.0})).unwrap();
        assert_eq!(r["look"]["focus"], json!(5.0));
    }

    #[test]
    fn look_rejects_invalid_technique_and_tonemap() {
        let mut s = Session::new();
        // Invalid technique
        assert!(s.execute("look", &json!({"technique": "invalid"})).is_err());
        assert!(s.execute("look", &json!({"technique": 123})).is_err());
        // Invalid toneMap
        assert!(s.execute("look", &json!({"toneMap": "invalid"})).is_err());
        assert!(s.execute("look", &json!({"toneMap": null})).is_err());

        // Verify state unchanged
        let r = s.execute("look", &json!({})).unwrap();
        assert_eq!(r["look"]["technique"], "standard");
        assert_eq!(r["look"]["toneMap"], "aces");
    }

    #[test]
    fn look_rejects_invalid_exposure_and_sun() {
        let mut s = Session::new();
        // Invalid exposure
        assert!(s.execute("look", &json!({"exposure": "invalid"})).is_err());
        assert!(s.execute("look", &json!({"exposure": {"ev100": "invalid"}})).is_err());
        assert!(s.execute("look", &json!({"exposure": {"ev100": 1000}})).is_err()); // Out of range

        // Invalid sun
        assert!(s.execute("look", &json!({"sun": "invalid"})).is_err());
        assert!(s.execute("look", &json!({"sun": {"intensity": -1}})).is_err());
        assert!(s.execute("look", &json!({"sun": {"shadows": "invalid"}})).is_err());

        // Verify state unchanged
        let r = s.execute("look", &json!({})).unwrap();
        assert_eq!(r["look"]["exposure"], "auto");
        assert_eq!(r["look"]["sun"]["intensity"], 100000.0);
    }

    #[test]
    fn look_rejects_invalid_clip_and_nearclip() {
        let mut s = Session::new();
        // Invalid clip: min > max
        assert!(s.execute("look", &json!({"clip": {"min": [1.0, 1.0, 1.0], "max": [0.0, 0.0, 0.0]}})).is_err());
        // Invalid clip: non-finite
        assert!(s.execute("look", &json!({"clip": {"min": [f64::NAN, 0.0, 0.0], "max": [1.0, 1.0, 1.0]}})).is_err());
        // Invalid clip: wrong array length
        assert!(s.execute("look", &json!({"clip": {"min": [0.0, 0.0], "max": [1.0, 1.0, 1.0]}})).is_err());
        // Invalid nearClip: negative
        assert!(s.execute("look", &json!({"nearClip": -0.1})).is_err());
        // Null nearClip clears it (valid)
        assert!(s.execute("look", &json!({"nearClip": Value::Null})).is_ok());
        // Valid clip and nearClip
        let r = s.execute("look", &json!({"clip": {"min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0]}, "nearClip": 0.1})).unwrap();
        assert_eq!(r["look"]["clip"], json!({"min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0]}));
        assert_eq!(r["look"]["nearClip"], json!(0.1));
    }

    #[test]
    fn look_rejects_invalid_sky_moon() {
        let mut s = Session::new();
        // Invalid sky moon lux
        assert!(s.execute("look", &json!({"sky": {"moon": {"lux": -1.0}}})).is_err());
        // Invalid sky moon elevation
        assert!(s.execute("look", &json!({"sky": {"moon": {"elevation": 91.0}}})).is_err());
        // Invalid sky moon azimuth (non-finite)
        assert!(s.execute("look", &json!({"sky": {"moon": {"azimuth": f64::NAN}}})).is_err());
        // Valid sky moon
        let r = s.execute("look", &json!({"sky": {"moon": {"lux": 5.0, "elevation": 30.0, "azimuth": 90.0}}})).unwrap();
        assert_eq!(r["look"]["sky"]["moon"]["lux"], json!(5.0));
        assert_eq!(r["look"]["sky"]["moon"]["elevation"], json!(30.0));
        assert_eq!(r["look"]["sky"]["moon"]["azimuth"], json!(90.0));
    }

    #[test]
    fn look_rejects_invalid_film_white_balance() {
        let mut s = Session::new();
        // Invalid film white balance: too low
        assert!(s.execute("look", &json!({"film": {"whiteBalance": 1000}})).is_err());
        // Invalid film white balance: too high
        assert!(s.execute("look", &json!({"film": {"whiteBalance": 20000}})).is_err());
        // Null film white balance clears it (valid)
        assert!(s.execute("look", &json!({"film": {"whiteBalance": Value::Null}})).is_ok());
        // Valid film white balance
        let r = s.execute("look", &json!({"film": {"whiteBalance": 5500}})).unwrap();
        assert_eq!(r["look"]["film"]["whiteBalance"], json!(5500.0));
        // Null clears it
        let r = s.execute("look", &json!({"film": {"whiteBalance": null}})).unwrap();
        assert!(r["look"]["film"]["whiteBalance"].is_null());
    }

    #[test]
    fn look_rejects_invalid_lens_and_film() {
        let mut s = Session::new();
        // Invalid lens
        assert!(s.execute("look", &json!({"projection": "invalid"})).is_err());
        assert!(s.execute("look", &json!({"compression": 2.0})).is_err()); // Out of range 0..1
        assert!(s.execute("look", &json!({"shift": 2.0})).is_err()); // Out of range -1..1
        assert!(s.execute("look", &json!({"aperture": 0.1})).is_err()); // Out of range 0.5..64

        // Invalid film
        assert!(s.execute("look", &json!({"film": "invalid"})).is_err());
        assert!(s.execute("look", &json!({"film": {"bloom": 2.0}})).is_err()); // Out of range 0..1

        // Verify state unchanged
        let r = s.execute("look", &json!({})).unwrap();
        assert_eq!(r["look"]["projection"], "rectilinear");
        assert_eq!(r["look"]["film"]["bloom"], 0.0);
    }

    #[test]
    fn look_tool_keywords_set_one_look_key_each() {
        let mut s = Session::new();
        s.start("look").unwrap();

        // Technique
        s.input(Input::Keyword("Technique".to_string())).unwrap();
        s.input(Input::Keyword("path".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.technique, Technique::Path);

        // ToneMap
        s.input(Input::Keyword("ToneMap".to_string())).unwrap();
        s.input(Input::Keyword("hable".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.tone_map, ToneMap::Hable);

        // Projection
        s.input(Input::Keyword("Projection".to_string())).unwrap();
        s.input(Input::Keyword("panini".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.lens.projection, LensProjection::Panini);

        s.input(Input::Enter).unwrap();
    }

    #[test]
    fn look_tool_bounce_light_keyword_toggles_the_switch() {
        let mut s = Session::new();
        s.start("look").unwrap();
        assert!(s.current_prompt().unwrap().keywords.contains(&"Bounce light".to_string()));
        s.input(Input::Keyword("Bounce light".to_string())).unwrap();
        let prompt = s.current_prompt().unwrap();
        assert_eq!(prompt.keywords, vec!["on".to_string(), "off".to_string()]);
        s.input(Input::Keyword("off".to_string())).unwrap();
        assert!(!s.doc().unwrap().arch.look.bounce_light);
        // Back at Main: the switch can be put back on the same way.
        s.input(Input::Keyword("Bounce light".to_string())).unwrap();
        s.input(Input::Keyword("on".to_string())).unwrap();
        assert!(s.doc().unwrap().arch.look.bounce_light);
        s.input(Input::Enter).unwrap();
    }

    /// With a saved camera in use, every Render Look prompt says the camera has its own look, so
    /// a global change that leaves the picture alone is not a mystery; without one, it does not.
    #[test]
    fn look_tool_says_when_a_camera_has_its_own_look() {
        let mut s = Session::new();
        s.start("look").unwrap();
        assert_eq!(s.current_prompt().unwrap().note, None, "no camera in use: no note");
        s.input(Input::Enter).unwrap();

        s.execute("camera", &json!({"name": "inside", "azimuth": 0.0})).unwrap();
        assert!(s.doc().unwrap().arch.camera_by_name("inside").unwrap().look.is_some(), "a saved camera keeps its own look");
        s.start("look").unwrap();
        assert_eq!(s.current_prompt().unwrap().note, Some(CAMERA_OWN_LOOK_NOTE.to_string()), "the Main prompt says so");
        for keyword in ["Bounce light", "Sky", "Cutaway", "Technique", "Exposure", "Backdrop"] {
            s.start("look").unwrap();
            s.input(Input::Keyword(keyword.to_string())).unwrap();
            assert_eq!(s.current_prompt().unwrap().note, Some(CAMERA_OWN_LOOK_NOTE.to_string()), "the {keyword} prompt says so");
            s.cancel();
        }
        // The note is why: toggling globally leaves the camera's own switch alone.
        s.start("look").unwrap();
        s.input(Input::Keyword("Bounce light".to_string())).unwrap();
        s.input(Input::Keyword("off".to_string())).unwrap();
        assert!(!s.doc().unwrap().arch.look.bounce_light);
        assert!(s.doc().unwrap().arch.camera_by_name("inside").unwrap().look.as_ref().unwrap().bounce_light, "the camera still has its own");
        s.input(Input::Enter).unwrap();
    }

    #[test]
    fn look_tool_lists_saved_sun_angles_and_light_sets() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.sun_angles.push(SunAngle { name: "noon".into(), azimuth: Some(180.0), elevation: Some(60.0), ..Default::default() });
        d.arch.light_sets.push(LightSet { name: "Evening".into(), ..Default::default() });
        d.touch_arch();

        s.start("look").unwrap();

        // Sun should accept saved angle
        s.input(Input::Keyword("Sun".to_string())).unwrap();
        s.input(Input::Keyword("noon".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.sun.angle.as_deref(), Some("noon"));

        // Lights should accept light set
        s.input(Input::Keyword("Lights".to_string())).unwrap();
        s.input(Input::Keyword("Evening".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.light_set.as_deref(), Some("Evening"));

        s.input(Input::Enter).unwrap();
    }

    #[test]
    fn look_tool_enter_ends_and_keeps_the_look() {
        let mut s = Session::new();
        s.start("look").unwrap();

        // Set some look values
        s.input(Input::Keyword("Technique".to_string())).unwrap();
        s.input(Input::Keyword("path".to_string())).unwrap();
        s.input(Input::Keyword("ToneMap".to_string())).unwrap();
        s.input(Input::Keyword("hable".to_string())).unwrap();

        // Enter ends the tool
        s.input(Input::Enter).unwrap();

        // The look should be preserved
        assert_eq!(s.doc().unwrap().arch.look.technique, Technique::Path);
        assert_eq!(s.doc().unwrap().arch.look.tone_map, ToneMap::Hable);
    }

    #[test]
    fn look_tool_exposure_offers_auto() {
        let mut s = Session::new();
        s.start("look").unwrap();
        assert!(s.current_prompt().unwrap().keywords.contains(&"Exposure".to_string()));

        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        let prompt = s.current_prompt().unwrap();
        assert!(prompt.message.contains("Auto"));
        assert!(prompt.keywords.contains(&"Auto".to_string()));

        s.input(Input::Keyword("Auto".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Auto);

        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Text("7.0".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Manual { ev100: 7.0 });
    }

    #[test]
    fn look_without_keys_reports_the_look() {
        let mut s = Session::new();
        let doc = s.doc_mut().unwrap();
        doc.arch.look.exposure = ExposureSetting::Manual { ev100: 3.0 };
        doc.arch.look.tone_map = ToneMap::Hable;
        doc.touch_arch();

        let before = describe_look(&global_look(&s.doc().unwrap().arch));
        let got = s.execute("look", &json!({})).unwrap();
        assert_eq!(got["look"], before);
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Manual { ev100: 3.0 });
        assert_eq!(s.doc().unwrap().arch.look.tone_map, ToneMap::Hable);
    }

    #[test]
    fn look_tool_rejects_invalid_exposure_text() {
        let mut s = Session::new();
        s.start("look").unwrap();

        // Go to Exposure state
        s.input(Input::Keyword("Exposure".to_string())).unwrap();

        // Enter invalid text
        s.input(Input::Text("not_a_number".to_string())).unwrap();

        // Should not have changed exposure (still auto)
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Auto);

        // Should still be in Exposure state (prompt continues)
        // We can't easily check state directly, but we can try entering valid text now
        s.input(Input::Text("5.0".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Manual { ev100: 5.0 });
    }

    #[test]
    fn look_tool_rejects_invalid_near_clip_text() {
        let mut s = Session::new();
        s.start("look").unwrap();

        // Go to NearClip state
        s.input(Input::Keyword("Near".to_string())).unwrap();

        // Enter invalid text
        s.input(Input::Text("abc".to_string())).unwrap();

        // Should not have changed near clip (still None)
        assert_eq!(s.doc().unwrap().arch.look.near_clip, None);

        // Enter valid text
        s.input(Input::Text("1.5".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.near_clip, Some(1.5));
    }

    #[test]
    fn look_tool_rejects_invalid_compression_text() {
        let mut s = Session::new();
        s.start("look").unwrap();

        // Go to Compression state
        s.input(Input::Keyword("Compression".to_string())).unwrap();

        // Enter invalid text
        s.input(Input::Text("xyz".to_string())).unwrap();

        // Should not have changed compression (still default 0.7)
        assert_eq!(s.doc().unwrap().arch.look.lens.compression, 0.7);

        // Enter valid text
        s.input(Input::Text("0.5".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.lens.compression, 0.5);
    }

    /// The Exposure prompt says which way the EV100 scale runs and offers Auto (the phase-29 fix
    /// for guide 23's white picture).
    #[test]
    fn look_tool_exposure_prompt_names_the_direction_and_the_scale() {
        let mut s = Session::new();
        s.start("look").unwrap();
        assert!(s.current_prompt().unwrap().keywords.iter().any(|k| k.eq_ignore_ascii_case("Exposure")));

        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        let prompt = s.current_prompt().unwrap();
        assert!(prompt.message.starts_with("Exposure EV100"), "{}", prompt.message);
        assert!(prompt.message.contains("higher is darker"), "{}", prompt.message);
        for hint in ["sun 15", "overcast 12", "dusk 5", "interior 7"] {
            assert!(prompt.message.contains(hint), "{} lacks {hint}: {}", prompt.message, hint);
        }
        assert!(prompt.keywords.iter().any(|k| k.eq_ignore_ascii_case("Auto")), "{:?}", prompt.keywords);
    }

    /// Auto is the way back from a manual EV100, by keyword or typed, in any case.
    #[test]
    fn look_tool_exposure_auto_returns_from_a_manual_value() {
        let mut s = Session::new();
        s.start("look").unwrap();
        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Text("3".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Manual { ev100: 3.0 });

        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Keyword("Auto".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Auto);

        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Text(" 4.5 ".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Manual { ev100: 4.5 });

        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Text("AUTO".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Auto);

        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Keyword("auto".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Auto);
        s.input(Input::Enter).unwrap();
    }

    /// Hostile, empty, degenerate and out-of-range answers leave the tool at its prompt (decision
    /// 103) and change nothing.
    #[test]
    fn look_tool_exposure_keeps_running_on_a_refusal() {
        let mut s = Session::new();
        s.start("look").unwrap();
        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        for t in [
            "",
            "   ",
            "\t",
            "abc",
            "1,2",
            "{\"ev100\": 3}",
            "inf",
            "-inf",
            "Infinity",
            "NaN",
            "-nan",
            // `0` is legal inside the EV100 range; a zero-like malformed number must be refused.
            "0.0.0",
            "1e30",
            "1e308",
            "-11",
            "25",
            "24.0001",
            "-10.0001",
        ] {
            s.input(Input::Text(t.to_string())).unwrap();
            assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Auto, "refused {t:?}");
            // Still at the Exposure prompt, so the legal answer below must apply.
            assert!(s.current_prompt().unwrap().message.contains("EV100"), "{t:?} left the prompt: {}", s.current_prompt().unwrap().message);
        }
        // The edges of the range are legal, and a refusal before them changed nothing.
        s.input(Input::Text("-10".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Manual { ev100: -10.0 });
        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Text("24".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Manual { ev100: 24.0 });
        s.input(Input::Enter).unwrap();
    }

    /// `look {}` answers the look it has, the answer can be fed back through the same keys, and a
    /// report records no undo of its own.
    #[test]
    fn look_report_round_trips_and_records_no_undo() {
        let mut s = Session::new();
        s.execute("look", &json!({"technique": "photoreal", "exposure": {"ev100": 7}, "toneMap": "hable", "cutaway": true, "nearClip": 0.5}))
            .unwrap();
        let undo_before = s.undo().unwrap();

        let first = s.execute("look", &json!({})).unwrap()["look"].clone();
        // `undo` answers a `Result`; an `Err` adds no undo either, so both collapse to `None`.
        let after_report = s.undo().ok().flatten();
        assert!(
            after_report.is_none() || after_report.as_deref() == undo_before.as_deref(),
            "a report must not record undo: before {undo_before:?}, after {after_report:?}"
        );
        assert_eq!(first, describe_look(&global_look(&s.doc().unwrap().arch)));

        let replay = json!({
            "technique": first["technique"],
            "exposure": first["exposure"],
            "toneMap": first["toneMap"],
            "cutaway": first["cutaway"],
            "nearClip": first["nearClip"],
            "projection": first["projection"],
            "compression": first["compression"],
            "shift": first["shift"],
            "aperture": first["aperture"],
            "focus": first["focus"],
            "film": first["film"],
        });
        let second = s.execute("look", &replay).unwrap()["look"].clone();
        assert_eq!(second, first);

        for p in [json!({"exposure": {"ev100": 1e308}}), json!({"compression": 1.5}), json!({"technique": "photo"})] {
            assert!(s.execute("look", &p).is_err(), "should refuse {p}");
        }
        assert_eq!(s.execute("look", &json!({})).unwrap()["look"], first);
    }

    /// Zero is inside the legal EV100 range, so the tool accepts it by typing.
    #[test]
    fn look_tool_exposure_accepts_zero_ev100() {
        let mut s = Session::new();
        s.start("look").unwrap();
        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Text("0".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.look.exposure, ExposureSetting::Manual { ev100: 0.0 });
        s.input(Input::Enter).unwrap();
    }

    /// The neutral look answers itself and can be fed back through the same keys.
    #[test]
    fn look_report_round_trips_neutral_look() {
        let mut s = Session::new();
        let first = s.execute("look", &json!({})).unwrap()["look"].clone();
        let replay = json!({
            "technique": first["technique"],
            "exposure": first["exposure"],
            "toneMap": first["toneMap"],
            "sun": first["sun"],
            "sky": first["sky"],
            "lightSet": first["lightSet"],
            "cutaway": first["cutaway"],
            "clip": first["clip"],
            "nearClip": first["nearClip"],
            "projection": first["projection"],
            "compression": first["compression"],
            "shift": first["shift"],
            "aperture": first["aperture"],
            "focus": first["focus"],
            "film": first["film"],
        });
        let second = s.execute("look", &replay).unwrap()["look"].clone();
        assert_eq!(second, first);
    }

    /// Choosing Auto returns the tool to the Main prompt, so the next choice is another look key.
    #[test]
    fn look_tool_exposure_prompt_returns_to_main_after_auto_keyword() {
        let mut s = Session::new();
        s.start("look").unwrap();
        s.input(Input::Keyword("Exposure".to_string())).unwrap();
        s.input(Input::Keyword("Auto".to_string())).unwrap();
        let prompt = s.current_prompt().unwrap();
        assert!(prompt.keywords.iter().any(|k| k.eq_ignore_ascii_case("Technique")));
        assert!(prompt.keywords.iter().any(|k| k.eq_ignore_ascii_case("Exposure")));
        s.input(Input::Enter).unwrap();
    }
}

#[cfg(test)]
mod menu_group_tests {
    /// Every render-related command sits under Architecture > Render.
    #[test]
    fn render_commands_sit_in_the_render_menu_group() {
        let table = [
            ("render", "Render 3D"),
            ("render.ladder", "Realism Ladder"),
            ("look", "Render Look"),
            ("sun", "Sun"),
            ("sunangle", "Sun Angle"),
            ("sunstudy", "Sun Study"),
            ("backdrop", "Backdrop"),
            ("material", "Material"),
            ("paint.material", "Material Painter"),
            ("paint.object", "Object Painter"),
            ("paint.pick", "Material Eyedropper"),
            ("build3d", "Build 3D"),
            ("pick3d", "Pick 3D"),
        ];
        let specs = crate::cmd::command_specs();
        for (id, last) in table {
            let found = specs.iter().find(|c| c.id == id);
            assert!(found.is_some(), "command {id} is missing");
            if let Some(c) = found {
                assert_eq!(c.menu, ["Architecture", "Render", last], "menu path of {id}");
            }
        }
    }
}
