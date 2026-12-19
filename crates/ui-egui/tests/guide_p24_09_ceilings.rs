//! Hardening tests for guide section 09 (Ceilings: trays and soffits).
//! Validates the section JSON structure, required steps, and parameters.

use std::fs;
use std::path::{Path, PathBuf};

fn section_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("repo root").join("docs/arch3d/guide/sections/09-ceilings/section.json")
}

fn load_section() -> serde_json::Value {
    let text = fs::read_to_string(section_path()).expect("section.json exists");
    serde_json::from_str(&text).expect("section.json is valid JSON")
}

fn steps(section: &serde_json::Value) -> &[serde_json::Value] {
    section["steps"].as_array().expect("steps is an array")
}

fn step_kinds(section: &serde_json::Value) -> Vec<String> {
    steps(section).iter().map(|s| s.as_object().unwrap().keys().next().cloned().unwrap_or_default()).collect()
}

#[test]
fn section_09_json_is_valid() {
    let s = load_section();
    assert_eq!(s["title"], "Ceilings: trays and soffits");
    assert!(s["summary"].as_str().map(|t| t.len() >= 40).unwrap_or(false));
    assert!(s["reference"].as_str().map(|t| t.contains("Ceilings")).unwrap_or(false));
    assert!(s["steps"].is_array());
}

#[test]
fn section_09_has_required_interface_steps() {
    let s = load_section();
    let kinds = step_kinds(&s);

    // Must use the Tray Ceiling and Soffit tools
    assert!(kinds.contains(&"label".to_string()));
    let labels: Vec<&str> = steps(&s).iter().filter_map(|st| st.get("label").and_then(|v| v.as_str())).collect();
    assert!(labels.contains(&"Tray Ceiling"), "must click Tray Ceiling tool");
    assert!(labels.contains(&"Soffit"), "must click Soffit tool");

    // Must prove the tools started
    let has_inspect = kinds.contains(&"inspect".to_string());
    assert!(has_inspect, "must inspect session state");

    // Must prove objects were created
    let has_run = kinds.contains(&"run".to_string());
    assert!(has_run, "must run arch.inspect");

    // Must take shots
    let shots: Vec<&str> = steps(&s).iter().filter_map(|st| st.get("shot").and_then(|v| v.as_str())).collect();
    assert!(shots.len() >= 3, "must have at least 3 shots");
}

#[test]
fn section_09_tray_and_soffit_parameters() {
    let s = load_section();
    let step_strs: Vec<String> = steps(&s).iter().map(|st| st.to_string()).collect();
    let all: String = step_strs.join("\n");

    // Tray: inset 0.5, drop 0.3
    assert!(all.contains("0.5"), "tray inset 0.5 must appear");
    assert!(all.contains("0.3"), "tray drop 0.3 must appear");

    // Must check tray was created
    assert!(all.contains("trays") && all.contains("len"), "must expect tray in arch.inspect");

    // Must check soffit was created
    assert!(all.contains("soffits") && all.contains("len"), "must expect soffit in arch.inspect");
}
