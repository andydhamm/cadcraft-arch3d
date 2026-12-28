//! `sunstudy`: a series of stills from the current camera with the site's sun (phase 10),
//! rendered through the app's render hook. The engine has no GPU; the app (CLI / desktop)
//! installs a renderer via [`render::set_render_hooks`], which is what the hook calls.
//!
//! One still per time `from … to` inclusive by `step`, at or above the horizon only (below
//! horizon is listed but not rendered). Times are solar times as `sun` takes them.

use std::path::PathBuf;

use cadcraft_arch::site::true_to_drawing;
use cadcraft_arch::sun;
use cadcraft_arch3d::camera::Camera;
use cadcraft_doc::Drawing;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::{EngineError, Session};

use super::pick::parse_camera;
use super::render::{RenderRequest, SunChoice, render_hooks};

/// Largest accepted still size per edge, in pixels (matches the `render`/`pick` caps).
const MAX_SIZE: u64 = 8192;
/// At most this many stills in one study; more is refused.
const MAX_STILLS: usize = 96;
/// Minimum accepted step, in minutes; anything smaller is refused.
const MIN_STEP_MIN: i64 = 5;

/// The `sunstudy` command spec.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("sunstudy", "Sun Study", run).menu(&["Architecture", "Render", "Sun Study"]).noundo()]
}

/// Inclusive list of solar times from `from` to `to` by `step`.
///
/// `from`/`to` are `HH:MM` strings; `step` is `<n>h` or `<n>min` with n whole and the
/// total step at least 5 minutes. Times are capped at `MAX_STILLS`.
///
/// Returns an error string on malformed input, `from > to`, or too many stills.
pub fn study_times(from: &str, to: &str, step: &str) -> Result<Vec<String>, String> {
    let from_mins = parse_time(from)?;
    let to_mins = parse_time(to)?;
    let step_mins = parse_step(step)?;

    if from_mins > to_mins {
        return Err("from must be <= to".to_string());
    }

    let mut times = Vec::new();
    let mut t = from_mins;
    while t <= to_mins {
        times.push(format!("{:02}:{:02}", t / 60, t % 60));
        t += step_mins;
    }

    if times.is_empty() {
        return Err("no times in range".to_string());
    }

    if times.len() > MAX_STILLS {
        return Err(format!("at most {MAX_STILLS} stills in one study; got {}", times.len(),));
    }

    Ok(times)
}

/// Parse an `HH:MM` solar-time string to minutes since midnight.
fn parse_time(s: &str) -> Result<i64, String> {
    let mut parts = s.splitn(2, ':');
    let h: i64 = parts.next().and_then(|p| p.parse().ok()).ok_or_else(|| format!("bad time {s:?}"))?;
    let m: i64 = parts.next().and_then(|p| p.parse().ok()).ok_or_else(|| format!("bad time {s:?}"))?;
    if h < 0 || h > 23 || m < 0 || m > 59 {
        return Err(format!("time {s:?} out of range"));
    }
    Ok(h * 60 + m)
}

/// Parse a step string (`<n>h` or `<n>min`) to minutes, refusing steps
/// smaller than `MIN_STEP_MIN`.
fn parse_step(s: &str) -> Result<i64, String> {
    let n: i64 = if s.ends_with('h') {
        if s.len() <= 1 {
            return Err(format!("bad step {s:?}"));
        }
        s[..s.len().saturating_sub(1)].parse().map_err(|_| format!("bad step {s:?}"))?
    } else if s.ends_with("min") {
        if s.len() <= 3 {
            return Err(format!("bad step {s:?}"));
        }
        s[..s.len().saturating_sub(3)].parse().map_err(|_| format!("bad step {s:?}"))?
    } else {
        return Err(format!("step {s:?} must be <n>h or <n>min"));
    };
    if n < 1 {
        return Err(format!("step {s:?} must be >= 1"));
    }
    let mins = if s.ends_with('h') { n * 60 } else { n };
    if mins < MIN_STEP_MIN {
        return Err(format!("step {s:?} must be >= {} min", MIN_STEP_MIN));
    }
    Ok(mins)
}

/// The camera of the stills: `camera` as `render` takes it (the name of a saved one, or a pose), or the pose keys
/// beside the date. `None` leaves it to the renderer: the active camera, else an orbit fitted to the house.
fn camera_of(params: &Value, drawing: &Drawing) -> Result<Option<Camera>, EngineError> {
    const POSE: [&str; 8] = ["kind", "target", "azimuth", "elevation", "distance", "eye", "eyeHeight", "fov"];
    let given = |k: &&str| params.get(*k).is_some_and(|v| !v.is_null());
    let named = params.get("camera").filter(|v| !v.is_null());
    match (named, POSE.iter().find(|k| given(k))) {
        (Some(_), Some(k)) => Err(bad("sunstudy", format!("give `camera` or `{k}`, not both"))),
        (Some(Value::String(_) | Value::Object(_)), None) => super::render::camera_from_params(named, drawing).map(|(camera, _)| camera),
        (Some(v), None) => Err(bad("sunstudy", format!("`camera` must be the name of a camera or {{kind, azimuth, ..}}, not {v}"))),
        (None, Some(_)) => parse_camera(params).map(Some),
        (None, None) => Ok(None),
    }
}

/// `[w, h]`, whole pixels.
fn size_of(v: &Value) -> Result<(u32, u32), EngineError> {
    let side = |v: &Value| v.as_u64().filter(|n| (1..=MAX_SIZE).contains(n)).map(|n| n as u32);
    match v.as_array().map(Vec::as_slice) {
        Some([w, h]) => side(w).zip(side(h)),
        _ => None,
    }
    .ok_or_else(|| bad("sunstudy", format!("`size` must be [w, h], whole numbers from 1 to {MAX_SIZE}")))
}

/// JSON handler for `sunstudy`.
fn run(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let date = params.get("date").and_then(|v| v.as_str()).ok_or_else(|| bad("sunstudy", "date (YYYY-MM-DD) required"))?;
    let from = params.get("from").and_then(|v| v.as_str()).unwrap_or("08:00");
    let to = params.get("to").and_then(|v| v.as_str()).unwrap_or("18:00");
    let step = params.get("step").and_then(|v| v.as_str()).unwrap_or("1h");
    let out = params.get("path").and_then(|v| v.as_str()).ok_or_else(|| bad("sunstudy", "`path` (dir/prefix) required"))?;

    let times = study_times(from, to, step).map_err(|e| bad("sunstudy", e))?;

    let drawing = session.doc()?;
    let site = drawing.arch.site.as_ref().ok_or_else(|| bad("sunstudy", "sunstudy needs a site location: run site first"))?;

    let hooks = render_hooks().ok_or_else(|| {
        bad(
            "sunstudy",
            "sunstudy needs the 3D renderer, which this program does not have (cadcraft-cli run, cadcraft-cli mcp and the desktop app do)",
        )
    })?;

    let (w, h) = match params.get("size").filter(|v| !v.is_null()) {
        None => (1200, 800),
        Some(v) => size_of(v)?,
    };

    let camera = camera_of(params, drawing)?;
    let final_render = params.get("final").and_then(|v| v.as_bool()).unwrap_or(false);
    let ground = params.get("ground").and_then(|v| v.as_bool()).unwrap_or(true);

    let mut stills: Vec<Value> = Vec::new();
    let mut count: usize = 0;

    let frame = |time: &str| format!("{out}-{}.png", time.replace(':', ""));
    for t in &times {
        crate::file_access::check_write(frame(t)).map_err(|e| bad("sunstudy", e))?;
    }

    for t in &times {
        let sun_opt = sun::sun_position(site.latitude, date, t);
        match sun_opt {
            Some(s) if s.elevation_deg < 0.0 => {
                stills.push(json!({
                    "time": t,
                    "azimuth": s.azimuth_deg,
                    "elevation": s.elevation_deg,
                    "file": null,
                    "belowHorizon": true,
                }));
            }
            Some(s) => {
                let dir = true_to_drawing(Some(site), sun::sun_dir(&s));
                let file_name = frame(t);
                let request = RenderRequest::new(
                    drawing,
                    camera.clone(),
                    (w, h),
                    Some(PathBuf::from(&file_name)),
                    final_render,
                    SunChoice::Dir(dir),
                    "shaded".to_string(),
                    ground,
                    8,
                    Vec::new(),
                );
                (hooks.render)(&request).map_err(|e| bad("sunstudy", format!("{file_name}: {e}")))?;
                count += 1;
                stills.push(json!({
                    "time": t,
                    "azimuth": s.azimuth_deg,
                    "elevation": s.elevation_deg,
                    "file": file_name,
                    "belowHorizon": false,
                }));
            }
            None => {
                stills.push(json!({
                    "time": t,
                    "azimuth": 0.0,
                    "elevation": -90.0,
                    "file": null,
                    "belowHorizon": true,
                }));
            }
        }
    }

    Ok(json!({
        "date": date,
        "stills": stills,
        "count": count,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    #[test]
    fn study_times_hourly_from_eight_to_six() {
        let t = study_times("08:00", "18:00", "1h").unwrap();
        assert_eq!(t.len(), 11);
        assert_eq!(t[0], "08:00");
        assert_eq!(t[1], "09:00");
        assert_eq!(t[10], "18:00");
    }

    #[test]
    fn study_times_half_hourly() {
        let t = study_times("08:00", "18:00", "30min").unwrap();
        assert_eq!(t.len(), 21);
    }

    /// `camera` was dropped without a word, and so was an error in the pose keys: the stills came from an orbit about
    /// the drawing's zero.
    #[test]
    fn the_stills_are_taken_from_the_camera_that_is_named() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[20, 20], [28, 20]]})).unwrap();
        s.execute("camera", &json!({"kind": "orbit", "azimuth": 200, "elevation": 40, "distance": 15, "name": "Garden"})).unwrap();
        let d = s.doc().unwrap();
        let azimuth = |p: Value| match camera_of(&p, d).unwrap() {
            Some(Camera::Orbit(o)) => o.azimuth,
            other => panic!("{other:?}"),
        };
        assert_eq!(azimuth(json!({"camera": "Garden"})), 200.0);
        assert_eq!(azimuth(json!({"kind": "orbit", "azimuth": 10})), 10.0);
        assert_eq!(azimuth(json!({"camera": {"kind": "orbit", "azimuth": 70, "target": [24, 20, 1]}})), 70.0, "as `render` takes it");
        assert!(camera_of(&json!({}), d).unwrap().is_none(), "the renderer fits an orbit to the house");
        for p in [
            json!({"camera": "Street"}),
            json!({"camera": 3}),
            json!({"camera": "Garden", "azimuth": 1}),
            json!({"camera": {"kind": "orbit", "azimuth": 1}, "azimuth": 1}),
            json!({"kind": "orbit", "azimuth": "north"}),
        ] {
            assert!(camera_of(&p, d).is_err(), "{p}");
        }
    }

    #[test]
    fn sunstudy_needs_a_site() {
        let mut s = Session::new();
        let r = s.execute(
            "sunstudy",
            &json!({
                "date": "2026-06-21",
                "from": "08:00",
                "to": "08:30",
                "step": "1h",
                "path": "test",
            }),
        );
        let msg = r.unwrap_err().to_string();
        assert!(msg.contains("sunstudy needs a site location: run site first"));
    }

    #[test]
    fn sunstudy_refuses_a_tiny_step() {
        let mut s = Session::new();
        let r = s.execute(
            "sunstudy",
            &json!({
                "date": "2026-06-21",
                "from": "08:00",
                "to": "08:30",
                "step": "2min",
                "path": "test",
            }),
        );
        let msg = r.unwrap_err().to_string();
        assert!(msg.contains(">= 5 min"));
    }

    #[test]
    fn study_times_refuses_from_after_to() {
        let r = study_times("18:00", "08:00", "1h");
        assert!(r.is_err());
        assert!(r.unwrap_err().contains("from must be <= to"));
    }

    #[test]
    fn study_times_exact_cap_passes() {
        // 07:50 to 23:55 step 10min = 97 entries (over cap)
        // 08:00 to 23:55 step 10min = 96 entries (exact cap, passes)
        let t = study_times("08:00", "23:55", "10min").unwrap();
        assert_eq!(t.len(), 96);
    }

    #[test]
    fn study_times_over_cap_refused() {
        // 07:50 to 23:55 step 10min = 97 entries (over cap)
        let r = study_times("07:50", "23:55", "10min");
        assert!(r.is_err());
        assert!(r.unwrap_err().contains("at most 96 stills"));
    }

    #[test]
    fn parse_time_rejects_out_of_range() {
        assert!(parse_time("25:00").is_err());
        assert!(parse_time("08:60").is_err());
        assert!(parse_time("08").is_err());
        assert!(parse_time("").is_err());
    }

    #[test]
    fn parse_step_rejects_zero_step() {
        assert!(parse_step("0h").is_err());
        assert!(parse_step("0min").is_err());
    }
}
