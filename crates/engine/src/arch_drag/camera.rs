//! Dragging the active saved camera by its plan handles: eye, target and eye height.

use cadcraft_arch3d::camera::Orbit;
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{Camera3d, CameraKind};
use cadcraft_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::{DragHandle, DragPart, DragPreview, DragTarget, HandleSet, refused_preview};

/// The eye-height handle sits this many pixels below the eye on screen.
const HEIGHT_HANDLE_PX: f64 = 28.0;
/// Eye heights stay inside this range (below ground is allowed).
const MIN_EYE_HEIGHT: f64 = -100.0;
const MAX_EYE_HEIGHT: f64 = 1000.0;
/// The steepest look an orbit camera can have, in degrees.
const MAX_ELEVATION: f64 = 89.0;
/// The largest orbit distance `camera.update` takes.
const MAX_DISTANCE: f64 = 1_000_000.0;

/// A camera is dragged by its handles only, never by a hit on the plan.
pub(super) fn hit(_d: &Drawing, _level: usize, _p: Vec2, _aperture: f64) -> Option<DragTarget> {
    None
}

/// The pose a drag works on: eye (x, y, z) and target in metres.
struct Pose {
    eye: Vec3,
    target: Vec3,
}

/// The camera's eye and target, or `None` for an overview camera or a pose that is not finite.
fn pose(c: &Camera3d) -> Option<Pose> {
    let t = c.target.unwrap_or([0.0; 3]);
    let target = Vec3::new(t[0], t[1], t[2]);
    let eye = match c.kind {
        CameraKind::Overview => return None,
        CameraKind::Full => {
            let e = c.eye.unwrap_or([0.0, -10.0]);
            Vec3::new(e[0], e[1], c.eye_height.unwrap_or(1.6))
        }
        CameraKind::Orbit => {
            Orbit::new(target, c.azimuth_deg.unwrap_or(0.0), c.elevation_deg.unwrap_or(30.0), c.distance.unwrap_or(10.0), c.fov_deg.unwrap_or(45.0))
                .eye()
        }
    };
    let ok = [eye.x, eye.y, eye.z, target.x, target.y, target.z].iter().all(|v| v.is_finite());
    ok.then_some(Pose { eye, target })
}

fn refuse(msg: &str) -> DragPreview {
    DragPreview { refused: Some(msg.to_string()), ..DragPreview::default() }
}

/// Round to the 0.05 step.
fn step(v: f64) -> f64 {
    (v * 20.0).round() / 20.0
}

/// The eye, target and height handles of the active camera, with the line eye to target.
pub(super) fn handles(d: &Drawing, id: &str, unit_per_px: f64, out: &mut HandleSet) {
    let Some(p) = d.arch.camera_by_name(id).and_then(pose) else { return };
    let eye = Vec2::new(p.eye.x, p.eye.y);
    let target = Vec2::new(p.target.x, p.target.y);
    let below = Vec2::new(eye.x, eye.y - HEIGHT_HANDLE_PX * unit_per_px);
    for (part, at) in [(DragPart::Eye, eye), (DragPart::Target, target), (DragPart::Height, below)] {
        out.handles.push(DragHandle { id: id.to_string(), part, at });
    }
    out.lines.push([eye, target]);
}

/// Preview a handle drag of the camera named by `target.id`.
pub(super) fn preview(d: &Drawing, target: &DragTarget, press: Vec2, pointer: Vec2, unit_per_px: f64) -> DragPreview {
    let Some(cam) = d.arch.camera_by_name(&target.id) else { return refused_preview() };
    let Some(old) = pose(cam) else { return refused_preview() };
    let delta = pointer - press;
    let (mut eye, mut tgt) = (old.eye, old.target);
    let label_at;
    match target.part {
        DragPart::Eye => {
            eye.x = step(old.eye.x + delta.x);
            eye.y = step(old.eye.y + delta.y);
        }
        DragPart::Target => {
            tgt.x = step(old.target.x + delta.x);
            tgt.y = step(old.target.y + delta.y);
        }
        DragPart::Height => {
            eye.z = step(old.eye.z + delta.y).clamp(MIN_EYE_HEIGHT, MAX_EYE_HEIGHT);
            // Keep a full camera level: its target drops with the eye.
            if matches!(cam.kind, CameraKind::Full) {
                tgt.z = old.target.z + (eye.z - old.eye.z);
            }
        }
        _ => return refused_preview(),
    }
    if !(eye.x.is_finite() && eye.y.is_finite() && eye.z.is_finite() && tgt.x.is_finite() && tgt.y.is_finite()) {
        return refused_preview();
    }
    label_at = Vec2::new(eye.x, eye.y - HEIGHT_HANDLE_PX * unit_per_px);
    let values = json!({ "eye": [eye.x, eye.y], "eyeHeight": eye.z, "target": [tgt.x, tgt.y, tgt.z] });
    let mut out = DragPreview { values, snap: Some("step"), ..DragPreview::default() };
    let name = cam.name.clone();
    let (lunits, luprec) = (d.header.i64("LUNITS", 2), d.header.i64("LUPREC", 4));
    out.labels.push((label_at, crate::units::format_distance(eye.z, lunits, luprec)));
    match cam.kind {
        CameraKind::Full => {
            if eye.x == tgt.x && eye.y == tgt.y {
                return refuse("The eye cannot sit on the target.");
            }
            let params = match target.part {
                DragPart::Eye => json!({ "name": name, "eye": [eye.x, eye.y] }),
                DragPart::Target => json!({ "name": name, "target": [tgt.x, tgt.y, tgt.z] }),
                DragPart::Height => json!({ "name": name, "eyeHeight": eye.z, "target": [tgt.x, tgt.y, tgt.z] }),
                _ => json!({ "name": name, "eyeHeight": eye.z }),
            };
            out.commit = Some(("camera.update".to_string(), params));
        }
        _ => {
            let (v, dz) = (Vec2::new(eye.x - tgt.x, eye.y - tgt.y), eye.z - tgt.z);
            let dist = (v.x * v.x + v.y * v.y + dz * dz).sqrt();
            if !(dist > 0.0 && dist <= MAX_DISTANCE) {
                return refuse("The eye cannot sit on the target.");
            }
            let elevation = (dz / dist).clamp(-1.0, 1.0).asin().to_degrees();
            if elevation.abs() > MAX_ELEVATION {
                return refuse("The camera cannot look straight up or down.");
            }
            let params = if target.part == DragPart::Target {
                json!({ "name": name, "target": [tgt.x, tgt.y, tgt.z] })
            } else {
                // Keep the azimuth when the eye is straight above the target in plan.
                let az = if v.x == 0.0 && v.y == 0.0 { cam.azimuth_deg.unwrap_or(0.0) } else { v.x.atan2(v.y).to_degrees() };
                json!({ "name": name, "azimuth": az, "elevation": elevation, "distance": dist })
            };
            out.commit = Some(("camera.update".to_string(), params));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use crate::arch_drag::DragKind;

    fn session(cam: Value) -> Session {
        let mut s = Session::new();
        s.execute("camera", &cam).unwrap();
        s
    }

    fn full() -> Session {
        session(json!({ "save": "c", "kind": "full", "eye": [0.0, -5.0, 1.6], "target": [0.0, 0.0, 1.6] }))
    }

    fn tgt(part: DragPart) -> DragTarget {
        DragTarget { id: "c".into(), kind: DragKind::Camera, part }
    }

    #[test]
    fn arch_drag_camera_handles_show_eye_target_and_height() {
        let s = full();
        let mut out = HandleSet::default();
        handles(s.doc().unwrap(), "c", 0.5, &mut out);
        let at = |p: DragPart| out.handles.iter().find(|h| h.part == p).map(|h| h.at);
        assert_eq!(at(DragPart::Eye), Some(Vec2::new(0.0, -5.0)));
        assert_eq!(at(DragPart::Target), Some(Vec2::new(0.0, 0.0)));
        assert_eq!(at(DragPart::Height), Some(Vec2::new(0.0, -19.0)));
        assert_eq!(out.lines.len(), 1);
        assert!(hit(s.doc().unwrap(), 0, Vec2::ZERO, 1.0).is_none());
    }

    #[test]
    fn arch_drag_camera_height_goes_below_ground() {
        let s = full();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, -3.0), 1.0);
        assert!(p.refused.is_none());
        assert!(p.values["eyeHeight"].as_f64().unwrap() < 0.0);
        assert_eq!(p.snap, Some("step"));
        let (cmd, params) = p.commit.unwrap();
        assert_eq!(cmd, "camera.update");
        let mut s = s;
        s.execute(&cmd, &params).unwrap();
        assert!(s.doc().unwrap().arch.camera_by_name("c").unwrap().eye_height.unwrap() < 0.0);
        let far = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, -5000.0), 1.0);
        assert!(far.values["eyeHeight"].as_f64().unwrap() >= MIN_EYE_HEIGHT);
    }

    #[test]
    fn height_drag_keeps_a_full_camera_level() {
        let s = full();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, -3.0), 1.0);
        assert!(p.refused.is_none());
        assert_eq!(p.values["eyeHeight"].as_f64().unwrap(), -1.4);
        assert_eq!(p.values["target"], json!([0.0, 0.0, -1.4]));
        assert_eq!(p.values["eye"], json!([0.0, -5.0]));
        let (cmd, params) = p.commit.unwrap();
        assert_eq!(cmd, "camera.update");
        let mut s = s;
        s.execute(&cmd, &params).unwrap();
        let c = s.doc().unwrap().arch.camera_by_name("c").unwrap().clone();
        assert_eq!(c.eye_height.unwrap(), -1.4);
        assert_eq!(c.target, Some([0.0, 0.0, -1.4]));
        // One undo step restores both.
        s.execute("u", &json!({})).unwrap();
        let c = s.doc().unwrap().arch.camera_by_name("c").unwrap().clone();
        assert_eq!(c.eye_height.unwrap(), 1.6);
        assert_eq!(c.target, Some([0.0, 0.0, 1.6]));
    }

    #[test]
    fn arch_drag_camera_eye_drag_keeps_the_target() {
        let s = full();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Eye), Vec2::ZERO, Vec2::new(2.0, 1.0), 1.0);
        assert_eq!(p.values["eye"], json!([2.0, -4.0]));
        assert_eq!(p.values["target"], json!([0.0, 0.0, 1.6]));
        let (cmd, params) = p.commit.unwrap();
        let mut s = s;
        s.execute(&cmd, &params).unwrap();
        let c = s.doc().unwrap().arch.camera_by_name("c").unwrap().clone();
        assert_eq!(c.eye, Some([2.0, -4.0]));
        assert_eq!(c.target, Some([0.0, 0.0, 1.6]));
    }

    #[test]
    fn arch_drag_camera_orbit_eye_below_ground_gives_negative_elevation() {
        let s = session(json!({ "save": "c", "azimuth": 0.0, "elevation": 10.0, "distance": 10.0, "target": [0.0, 0.0, 1.0] }));
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, -6.0), 1.0);
        let (cmd, params) = p.commit.unwrap();
        assert!(params["elevation"].as_f64().unwrap() < 0.0);
        let mut s = s;
        s.execute(&cmd, &params).unwrap();
        assert!(s.doc().unwrap().arch.camera_by_name("c").unwrap().elevation_deg.unwrap() < 0.0);
        // Straight up is refused.
        let up = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, 900.0), 1.0);
        assert_eq!(up.refused.as_deref(), Some("The camera cannot look straight up or down."));
    }

    #[test]
    fn arch_drag_camera_commit_is_one_undo_step() {
        let mut s = full();
        let before = s.doc().unwrap().arch.camera_by_name("c").unwrap().clone();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Eye), Vec2::ZERO, Vec2::new(3.0, 0.0), 1.0);
        let (cmd, params) = p.commit.unwrap();
        s.execute(&cmd, &params).unwrap();
        assert_ne!(s.doc().unwrap().arch.camera_by_name("c").unwrap().eye, before.eye);
        s.execute("u", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.camera_by_name("c").unwrap().eye, before.eye);
    }

    #[test]
    fn arch_drag_camera_overview_pushes_no_handles() {
        let s = session(json!({ "save": "c", "kind": "overview", "level": 0 }));
        let mut out = HandleSet::default();
        handles(s.doc().unwrap(), "c", 0.5, &mut out);
        assert!(out.handles.is_empty());
        assert!(out.lines.is_empty());
    }

    #[test]
    fn arch_drag_camera_coincident_eye_target_refused() {
        let s = full();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Eye), Vec2::ZERO, Vec2::new(0.0, 5.0), 1.0);
        assert_eq!(p.refused.as_deref(), Some("The eye cannot sit on the target."));
    }

    #[test]
    fn arch_drag_camera_nan_values_refused() {
        let mut s = session(json!({ "save": "c", "kind": "full", "eye": [0.0, -5.0, 1.6], "target": [0.0, 0.0, 1.6] }));
        let doc = s.doc_mut().unwrap();
        for cam in doc.arch.cameras.iter_mut() {
            if cam.name == "c" {
                cam.eye = Some([f64::NAN, -5.0]);
            }
        }
        let mut out = HandleSet::default();
        handles(s.doc().unwrap(), "c", 0.5, &mut out);
        assert!(out.handles.is_empty());
    }

    #[test]
    fn arch_drag_camera_height_clamped_at_max() {
        let s = full();
        let far = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, 2000.0), 1.0);
        assert!(far.values["eyeHeight"].as_f64().unwrap() <= MAX_EYE_HEIGHT);
    }

    #[test]
    fn arch_drag_camera_orbit_target_drag_works() {
        let s = session(json!({ "save": "c", "azimuth": 0.0, "elevation": 10.0, "distance": 10.0, "target": [0.0, 0.0, 1.0] }));
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Target), Vec2::ZERO, Vec2::new(2.0, 1.0), 1.0);
        assert!(p.refused.is_none());
        let (cmd, params) = p.commit.unwrap();
        assert_eq!(cmd, "camera.update");
        assert_eq!(params["target"], json!([2.0, 1.0, 1.0]));
    }

    #[test]
    fn arch_drag_camera_orbit_nan_azimuth_pushes_no_handles() {
        let mut s = session(json!({ "save": "c", "azimuth": 0.0, "elevation": 30.0, "distance": 10.0, "target": [0.0, 0.0, 1.0] }));
        let doc = s.doc_mut().unwrap();
        for cam in doc.arch.cameras.iter_mut() {
            if cam.name == "c" {
                cam.azimuth_deg = Some(f64::NAN);
            }
        }
        let mut out = HandleSet::default();
        handles(s.doc().unwrap(), "c", 0.5, &mut out);
        assert!(out.handles.is_empty());
    }

    #[test]
    fn arch_drag_camera_nan_target_pushes_no_handles() {
        let mut s = session(json!({ "save": "c", "kind": "full", "eye": [0.0, -5.0, 1.6], "target": [0.0, 0.0, 1.6] }));
        let doc = s.doc_mut().unwrap();
        for cam in doc.arch.cameras.iter_mut() {
            if cam.name == "c" {
                cam.target = Some([f64::NAN, 0.0, 1.6]);
            }
        }
        let mut out = HandleSet::default();
        handles(s.doc().unwrap(), "c", 0.5, &mut out);
        assert!(out.handles.is_empty());
    }

    #[test]
    fn arch_drag_camera_zero_delta_eye_drag_is_noop() {
        let s = full();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Eye), Vec2::ZERO, Vec2::ZERO, 1.0);
        assert_eq!(p.values["eye"], json!([0.0, -5.0]));
        assert!(p.refused.is_none());
    }

    #[test]
    fn height_drag_on_orbit_camera_does_not_move_target_z() {
        let s = session(json!({ "save": "c", "azimuth": 0.0, "elevation": 10.0, "distance": 10.0, "target": [0.0, 0.0, 1.0] }));
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, -3.0), 1.0);
        assert!(p.refused.is_none());
        // Orbit cameras change elevation/distance, not target z.
        assert_eq!(p.values["target"], json!([0.0, 0.0, 1.0]));
        let (cmd, params) = p.commit.unwrap();
        assert_eq!(cmd, "camera.update");
        assert!(params["elevation"].as_f64().is_some());
        assert!(params["distance"].as_f64().is_some());
    }

    #[test]
    fn height_drag_preserves_eye_target_z_difference() {
        let s = session(json!({ "save": "c", "kind": "full", "eye": [0.0, -5.0, 2.0], "target": [0.0, 0.0, 1.0] }));
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, -3.0), 1.0);
        assert!(p.refused.is_none());
        // Eye goes 2.0 -> -1.0, target goes 1.0 -> -2.0 (difference of 1.0 preserved).
        assert_eq!(p.values["eyeHeight"], json!(-1.0));
        assert_eq!(p.values["target"], json!([0.0, 0.0, -2.0]));
        let (cmd, params) = p.commit.unwrap();
        let mut s = s;
        s.execute(&cmd, &params).unwrap();
        let c = s.doc().unwrap().arch.camera_by_name("c").unwrap().clone();
        assert_eq!(c.eye_height.unwrap(), -1.0);
        assert_eq!(c.target, Some([0.0, 0.0, -2.0]));
    }

    #[test]
    fn height_drag_clamped_at_max_moves_target_with_clamped_value() {
        let s = full();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, 2000.0), 1.0);
        assert!(p.refused.is_none());
        assert_eq!(p.values["eyeHeight"], json!(MAX_EYE_HEIGHT));
        // Target z moves by the same clamped amount: 1.6 + (1000.0 - 1.6) = 1000.0.
        assert_eq!(p.values["target"], json!([0.0, 0.0, MAX_EYE_HEIGHT]));
    }

    #[test]
    fn height_drag_clamped_at_min_moves_target_with_clamped_value() {
        let s = full();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::new(0.0, -200.0), 1.0);
        assert!(p.refused.is_none());
        assert_eq!(p.values["eyeHeight"], json!(MIN_EYE_HEIGHT));
        // Target z moves by the same clamped amount: 1.6 + (-100.0 - 1.6) = -100.0.
        assert_eq!(p.values["target"], json!([0.0, 0.0, MIN_EYE_HEIGHT]));
    }

    #[test]
    fn height_drag_zero_delta_is_noop() {
        let s = full();
        let p = preview(s.doc().unwrap(), &tgt(DragPart::Height), Vec2::ZERO, Vec2::ZERO, 1.0);
        assert!(p.refused.is_none());
        assert_eq!(p.values["eyeHeight"], json!(1.6));
        assert_eq!(p.values["target"], json!([0.0, 0.0, 1.6]));
    }
}
