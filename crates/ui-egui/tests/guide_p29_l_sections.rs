//! Regression tests for the phase-29 picture-rule hardening of guide sections 09, 16, 25 and 27.
//!
//! These tests stay at the section-data level: they check the JSON files that the guide replay
//! consumes, so a missing `rules` marker, a lost proof step or a caption that no longer explains
//! an opt-out fails before the interface has to be rendered.

use std::{fs, path::PathBuf};

use serde_json::{Value, json};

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

fn shot_names(value: &Value) -> Vec<String> {
    let mut names = Vec::new();
    for step in steps(value) {
        if let Some(name) = shot_name(step) {
            names.push(name.to_owned());
        }
    }
    names
}

fn has_setup_shot(value: &Value) -> bool {
    steps(value).iter().any(|step| shot_name(step).is_some() && step.get("setup").and_then(Value::as_bool).unwrap_or(false))
}

fn is_action_key(key: &str) -> bool {
    matches!(
        key,
        "run"
            | "control"
            | "inspect"
            | "see"
            | "drag"
            | "release"
            | "click"
            | "key"
            | "label"
            | "keyword"
            | "plan"
            | "scroll"
            | "text"
            | "shot"
            | "restart"
    )
}

fn action_key_count(step: &Value) -> usize {
    let Some(obj) = step.as_object() else {
        return 0;
    };
    let mut count = 0;
    for key in obj.keys() {
        if is_action_key(key) {
            count += 1;
        }
    }
    count
}

/// The kinds `plan.see` is documented to walk. Rooms are proved by a wall and a `roomdetect` step,
/// because a plan see cannot name a room id.
fn supported_plan_target(target: &str) -> bool {
    matches!(target.chars().next(), Some('w' | 'o' | 'c' | 'f' | 'l' | 's'))
}

fn assert_room_detected_by_walls(value: &Value, folder: &str, shot: &str) {
    let steps = steps(value);
    let shot_pos = steps.iter().position(|step| shot_name(step) == Some(shot));
    assert!(shot_pos.is_some(), "{folder} must keep the shot {shot}");
    let Some(pos) = shot_pos else {
        return;
    };
    let detected = steps[..pos].iter().any(|step| step.get("run").and_then(Value::as_str) == Some("roomdetect"));
    assert!(detected, "{folder}: shot {shot} must follow a roomdetect step");
    assert_proof(value, folder, shot, "w0", Some("plan"));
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
    assert_room_detected_by_walls(&load("09-ceilings"), "09-ceilings", "square-house");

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

#[test]
fn p29_l_plan_see_targets_are_supported_by_plan_see() {
    for folder in FOLDERS {
        let value = load(folder);
        for step in steps(&value) {
            if see_target(step).is_some() && in_panel(step) == Some("plan") {
                let target = see_target(step).unwrap_or_default();
                assert!(supported_plan_target(target), "{folder}: plan.see cannot prove {target:?}; use a kind it walks");
            }
        }
    }
}

#[test]
fn p29_l_shot_names_are_unique_and_never_setup() {
    for folder in FOLDERS {
        let value = load(folder);
        let names = shot_names(&value);
        let mut seen = Vec::new();
        for name in &names {
            assert!(!name.trim().is_empty(), "{folder} has an empty shot name");
            assert!(!seen.contains(name), "{folder} repeats the shot name {name:?}");
            seen.push(name.clone());
        }
        assert!(!has_setup_shot(&value), "{folder}: a setup step must not take the picture");
    }
}

#[test]
fn p29_l_steps_have_exactly_one_action_key() {
    for folder in FOLDERS {
        let value = load(folder);
        for (i, step) in steps(&value).into_iter().enumerate() {
            assert_eq!(action_key_count(step), 1, "{folder}: step {i} must have exactly one action key, got {step}");
        }
    }
}

#[test]
fn p29_l_rule_helpers_handle_degenerate_json() {
    let empty = json!({"steps": []});
    assert!(shot_names(&empty).is_empty());
    assert!(!has_setup_shot(&empty));

    let degenerate = json!({"steps": [null, 3, [], {"see": {"not": "text"}, "in": "plan"}, {"shot": "", "caption": ""}]});
    assert!(steps(&degenerate).iter().all(|step| action_key_count(step) <= 1));
    assert!(!supported_plan_target(""));
    assert!(!supported_plan_target("r0"));
    assert!(supported_plan_target("wall/w0/right"));

    let coincident = json!({"steps": [
        {"run": "roomdetect", "setup": true},
        {"see": "w0", "in": "plan"},
        {"shot": "x", "caption": "first"},
        {"see": "w0", "in": "plan"},
        {"shot": "y", "caption": "second"}
    ]});
    assert_room_detected_by_walls(&coincident, "degenerate", "x");
}
