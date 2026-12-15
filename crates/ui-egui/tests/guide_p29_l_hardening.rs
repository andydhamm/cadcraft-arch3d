//! Hardening tests for the phase-29 picture rules in guide sections 09, 16, 25 and 27.
//!
//! They stay at the section-data level, beside `guide_p29_l_sections.rs`, and hold the invariants
//! the phase-29 rule states: a section opts in to the rules and says what it is about, every
//! picture is named once and captioned with its opt-out explained in words, and a picture is never
//! part of a section's set-up.

use std::{fs, path::PathBuf};

use serde_json::Value;

const FOLDERS: [&str; 4] = ["09-ceilings", "16-electrical", "25-plan-views", "27-detect-walls-from-linework"];

fn section_path(folder: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/guide/sections").join(folder).join("section.json")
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

fn bool_field(step: &Value, field: &str) -> Option<bool> {
    step.get(field).and_then(Value::as_bool)
}

/// Every number in a parsed value, checked for finiteness. A section file carries coordinates and
/// sizes only, so a non-finite number is a defect no picture can explain.
fn assert_finite(value: &Value, folder: &str, path: &str) {
    match value {
        Value::Number(n) => {
            match n.as_f64() {
                Some(v) => assert!(v.is_finite(), "{folder}: {path} carries a non-finite number"),
                // An integer too large for f64 still parses; it is finite by construction.
                None => assert!(n.as_i64().is_some() || n.as_u64().is_some(), "{folder}: {path} carries an unusable number"),
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                assert_finite(item, folder, &format!("{path}[{i}]"));
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                assert_finite(item, folder, &format!("{path}.{key}"));
            }
        }
        _ => {}
    }
}

#[test]
fn p29_l_sections_hold_the_p29_metadata_and_finite_numbers() {
    for folder in FOLDERS {
        let raw = fs::read_to_string(section_path(folder));
        assert!(raw.is_ok(), "{folder}/section.json must be readable");
        let value: Value = serde_json::from_str(&raw.unwrap_or_default()).unwrap_or(Value::Null);
        assert!(value.is_object(), "{folder}/section.json must be a JSON object");
        assert_finite(&value, folder, "$");
        assert_eq!(value.get("rules").and_then(Value::as_i64), Some(29), "{folder} must opt in to the phase-29 picture rules");
        for key in ["title", "summary", "start", "measurement"] {
            let text = value.get(key).and_then(Value::as_str).unwrap_or_default();
            assert!(!text.trim().is_empty(), "{folder} must say what it is about ({key})");
        }
        assert_eq!(value.get("measurement").and_then(Value::as_str), Some("metric"), "{folder} is a metric section");
        assert!(!steps(&value).is_empty(), "{folder} must have steps");
    }
}

#[test]
fn p29_l_shot_steps_are_well_formed_and_uniquely_named() {
    for folder in FOLDERS {
        let raw = fs::read_to_string(section_path(folder)).unwrap_or_default();
        let value: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        let mut seen: Vec<String> = Vec::new();
        for step in steps(&value) {
            let Some(name) = shot_name(step) else {
                continue;
            };
            assert!(!name.trim().is_empty(), "{folder}: a shot step needs a name");
            assert!(!seen.iter().any(|s| s == name), "{folder}: the shot name {name} is used twice");
            seen.push(name.to_string());
            assert!(!caption(step).trim().is_empty(), "{folder}: shot {name} needs a caption");
            // The two opt-out flags are the only booleans a shot step may carry, and a picture is
            // either the same as the one before it or about the prompt, never both.
            let same = bool_field(step, "same");
            let prompt = bool_field(step, "prompt");
            assert!(same != Some(true) || prompt != Some(true), "{folder}: shot {name} marks itself same and prompt at once");
            if let Some(map) = step.as_object() {
                for (key, val) in map {
                    if key == "shot" || key == "caption" || matches!(key.as_str(), "same" | "prompt" | "menu") {
                        continue;
                    }
                    assert!(!val.is_boolean(), "{folder}: shot {name} carries the flag {key}, which no picture rule reads");
                }
            }
        }
    }
}

#[test]
fn p29_l_setup_steps_take_no_picture() {
    for folder in FOLDERS {
        let raw = fs::read_to_string(section_path(folder)).unwrap_or_default();
        let value: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        let all = steps(&value);
        for step in &all {
            if shot_name(step).is_some() {
                assert_eq!(bool_field(step, "setup"), None, "{folder}: shot {:?} is part of the set-up", shot_name(step));
            }
        }
        // A set-up is what happens before the reader is watching. Several set-up commands may precede
        // the first picture, so the rule is that the set-up never steals a picture for itself.
        let setups = all.iter().filter(|step| bool_field(step, "setup") == Some(true)).count();
        let shots = all.iter().filter(|step| shot_name(step).is_some()).count();
        assert!(shots >= 3, "{folder} must show at least three pictures");
        if setups > 0 {
            let first_shot = all.iter().position(|step| shot_name(step).is_some());
            let last_setup = all.iter().rposition(|step| bool_field(step, "setup") == Some(true));
            assert!(first_shot.is_some(), "{folder} must show at least one picture after its set-up");
            if let (Some(first_shot), Some(last_setup)) = (first_shot, last_setup) {
                assert!(last_setup < first_shot, "{folder}: a set-up step follows the first picture");
            }
        }
    }
}
