//! Regression tests for the phase-29 picture-rule hardening of guide sections 09, 16, 25 and 27.
//!
//! These tests stay at the section-data level: they check the JSON files that the guide replay
//! consumes, so a missing `rules` marker, a lost proof step or a caption that no longer explains
//! an opt-out fails before the interface has to be rendered.

use std::{fs, path::PathBuf};

use serde_json::Value;

const FOLDERS: [&str; 4] = ["09-ceilings", "16-electrical", "25-plan-views", "27-detect-walls-from-linework"];

fn section_path(folder: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/guide/sections").join(folder).join("section.json")
}

fn load(folder: &str) -> Value {
    let raw = fs::read_to_string(section_path(folder)).unwrap_or_default();
    let parsed = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
    assert!(parsed.is_object(), "{folder}/section.json must be a JSON object");
    parsed
}

fn steps(value: &Value) -> Vec<&Value> {
    value.get("steps").and_then(Value::as_array).map(|steps| steps.iter().collect()).unwrap_or_default()
}

fn shot_name(step: &Value) -> Option<&str> {
    step.get("shot").and_then(Value::as_str)
}

fn caption(step: &Value) -> &str {
    step.get("caption").and_then(Value::as_str).unwrap_or_default()
}

fn see_target(step: &Value) -> Option<&str> {
    step.get("see").and_then(Value::as_str)
}

fn in_panel(step: &Value) -> Option<&str> {
    step.get("in").and_then(Value::as_str)
}

fn bool_field(step: &Value, field: &str) -> Option<bool> {
    step.get(field).and_then(Value::as_bool)
}

fn assert_proof(value: &Value, folder: &str, shot: &str, target: &str, panel: Option<&str>) {
    let steps = steps(value);
    let shot_pos = steps.iter().position(|step| shot_name(step) == Some(shot));
    assert!(shot_pos.is_some(), "{folder} must keep the shot {shot}");
    let Some(pos) = shot_pos else {
        return;
    };
    let proven = steps[..pos].iter().rev().any(|step| see_target(step) == Some(target) && (panel.is_none() || in_panel(step) == panel));
    assert!(proven, "{folder}: shot {shot} must be preceded by a plan see of {target}");
}

#[test]
fn p29_l_sections_parse_and_declare_rule_29() {
    for folder in FOLDERS {
        let value = load(folder);
        assert_eq!(value.get("rules").and_then(Value::as_i64), Some(29), "{folder} must opt in to the phase-29 picture rules");
        assert!(!steps(&value).is_empty(), "{folder} must have steps");
    }
}

#[test]
fn p29_l_required_see_proofs_are_present() {
    assert_proof(&load("09-ceilings"), "09-ceilings", "square-house", "w0", Some("plan"));
    assert_proof(&load("09-ceilings"), "09-ceilings", "square-house", "r0", Some("plan"));

    let electrical = load("16-electrical");
    assert_proof(&electrical, "16-electrical", "electrical-start", "r0", Some("plan"));
    assert_proof(&electrical, "16-electrical", "devices-placed", "lf0", Some("plan"));
    assert_proof(&electrical, "16-electrical", "auto-outlets-done", "w2", Some("plan"));

    let plan_views = load("25-plan-views");
    assert_proof(&plan_views, "25-plan-views", "one-view", "w0", Some("plan"));
    assert_proof(&plan_views, "25-plan-views", "first-view-again", "w0", Some("plan"));

    assert_proof(&load("27-detect-walls-from-linework"), "27-detect-walls-from-linework", "linework", "w0", Some("plan"));
}

#[test]
fn p29_l_picture_opt_outs_are_worded() {
    for folder in FOLDERS {
        for step in steps(&load(folder)) {
            if shot_name(step).is_none() {
                continue;
            }
            let same = bool_field(step, "same") == Some(true);
            let prompt = bool_field(step, "prompt") == Some(true);
            if same || prompt {
                let text = caption(step).to_ascii_lowercase();
                assert!(
                    (!same || text.contains("same")) && (!prompt || text.contains("prompt")),
                    "{folder}: shot {:?} uses an opt-out but its caption does not explain it",
                    shot_name(step)
                );
            }
        }
    }
}

#[test]
fn p29_l_captions_have_no_stale_name_prefix() {
    for folder in FOLDERS {
        let value = load(folder);
        let title = value.get("title").and_then(Value::as_str).unwrap_or_default();
        let summary = value.get("summary").and_then(Value::as_str).unwrap_or_default();
        assert!(!title.trim().is_empty(), "{folder} needs a title");
        assert!(!summary.trim().is_empty(), "{folder} needs a summary");
        for step in steps(&value) {
            if shot_name(step).is_none() {
                continue;
            }
            let text = caption(step);
            assert!(!text.trim().is_empty(), "{folder}: shot {:?} needs a caption", shot_name(step));
            assert!(!text.to_ascii_lowercase().starts_with("name:"), "{folder}: shot {:?} keeps a stale name prefix", shot_name(step));
        }
    }
}
