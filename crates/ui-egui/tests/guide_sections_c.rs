//! Hardening tests for guide sections 07 (foundations) and 17 (framing).
//!
//! These tests validate the invariants stated in the p29 spec:
//! - The camera stays level (eye height equals target height) after dragging the height handle.
//! - The foundation type changes correctly from stem to slab.
//! - The deck framing has the expected number of joists, beams, and posts.
//! - The foundation has the expected number of walls.
//! - The rules field is 29 for both sections.

use std::fs;
use std::path::{Path, PathBuf};

fn section_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join("docs/arch3d/guide/sections").join(name).join("section.json")
}

fn load_section(name: &str) -> serde_json::Value {
    let path = section_path(name);
    let content = fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("failed to read {}: {}", path.display(), e);
    });
    serde_json::from_str(&content).unwrap_or_else(|e| {
        panic!("failed to parse {}: {}", path.display(), e);
    })
}

fn find_expect<'a>(steps: &'a [serde_json::Value], at: &str) -> Option<&'a serde_json::Value> {
    for step in steps {
        if let Some(expect) = step.get("expect") {
            if expect.get("at").and_then(|v| v.as_str()) == Some(at) {
                return Some(expect);
            }
        }
    }
    None
}

#[test]
fn section_07_camera_eye_height_is_negative_point_six() {
    let section = load_section("07-foundations");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let expect = find_expect(steps, "/reply/cameras/0/eyeHeight").expect("section 07 must expect camera eyeHeight");
    assert_eq!(expect.get("equals").and_then(|v| v.as_f64()), Some(-0.6), "camera eyeHeight must be -0.6");
}

#[test]
fn section_07_camera_target_height_equals_eye_height() {
    let section = load_section("07-foundations");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let expect = find_expect(steps, "/reply/cameras/0/target/2").expect("section 07 must expect camera target height");
    assert_eq!(expect.get("equals").and_then(|v| v.as_f64()), Some(-0.6), "camera target height must equal eye height (-0.6)");
}

#[test]
fn section_07_foundation_type_changes_from_stem_to_slab() {
    let section = load_section("07-foundations");
    let steps = section["steps"].as_array().expect("steps must be an array");

    let mut found_stem = false;
    let mut found_slab = false;
    for step in steps {
        if let Some(expect) = step.get("expect") {
            if expect.get("at").and_then(|v| v.as_str()) == Some("/reply/foundations/0/type") {
                let equals = expect.get("equals").and_then(|v| v.as_str());
                if equals == Some("stem") {
                    found_stem = true;
                } else if equals == Some("slab") {
                    found_slab = true;
                }
            }
        }
    }
    assert!(found_stem, "section 07 must expect stem foundation type");
    assert!(found_slab, "section 07 must expect slab foundation type");
}

#[test]
fn section_07_foundation_has_four_walls() {
    let section = load_section("07-foundations");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let expect = find_expect(steps, "/reply/foundations/0/walls").expect("section 07 must expect foundation walls");
    assert_eq!(expect.get("len").and_then(|v| v.as_u64()), Some(4), "foundation must have 4 walls");
}

#[test]
fn section_17_deck_has_at_least_five_joists() {
    let section = load_section("17-framing");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let expect = find_expect(steps, "/reply/decks/0/joists").expect("section 17 must expect deck joists");
    let min_len = expect.get("minLen").and_then(|v| v.as_u64());
    assert!(min_len.is_some() && min_len.unwrap() >= 5, "deck must have at least 5 joists");
}

#[test]
fn section_17_deck_has_at_least_one_beam() {
    let section = load_section("17-framing");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let expect = find_expect(steps, "/reply/decks/0/beams").expect("section 17 must expect deck beams");
    let min_len = expect.get("minLen").and_then(|v| v.as_u64());
    assert!(min_len.is_some() && min_len.unwrap() >= 1, "deck must have at least 1 beam");
}

#[test]
fn section_17_deck_has_at_least_two_posts() {
    let section = load_section("17-framing");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let expect = find_expect(steps, "/reply/decks/0/posts").expect("section 17 must expect deck posts");
    let min_len = expect.get("minLen").and_then(|v| v.as_u64());
    assert!(min_len.is_some() && min_len.unwrap() >= 2, "deck must have at least 2 posts");
}

#[test]
fn section_17_camera_eye_height_is_negative_point_six() {
    let section = load_section("17-framing");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let expect = find_expect(steps, "/reply/cameras/0/eyeHeight").expect("section 17 must expect camera eyeHeight");
    assert_eq!(expect.get("equals").and_then(|v| v.as_f64()), Some(-0.6), "camera eyeHeight must be -0.6");
}

#[test]
fn section_17_camera_target_height_equals_eye_height() {
    let section = load_section("17-framing");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let expect = find_expect(steps, "/reply/cameras/0/target/2").expect("section 17 must expect camera target height");
    assert_eq!(expect.get("equals").and_then(|v| v.as_f64()), Some(-0.6), "camera target height must equal eye height (-0.6)");
}

#[test]
fn section_17_foundation_is_stem_with_four_walls() {
    let section = load_section("17-framing");
    let steps = section["steps"].as_array().expect("steps must be an array");

    let type_expect = find_expect(steps, "/reply/foundations/0/type").expect("section 17 must expect foundation type");
    assert_eq!(type_expect.get("equals").and_then(|v| v.as_str()), Some("stem"), "foundation must be stem type");

    let walls_expect = find_expect(steps, "/reply/foundations/0/walls").expect("section 17 must expect foundation walls");
    assert_eq!(walls_expect.get("len").and_then(|v| v.as_u64()), Some(4), "foundation must have 4 walls");
}

#[test]
fn section_07_rules_field_is_29() {
    let section = load_section("07-foundations");
    assert_eq!(section["rules"].as_u64(), Some(29), "section 07 rules field must be 29");
}

#[test]
fn section_17_rules_field_is_29() {
    let section = load_section("17-framing");
    assert_eq!(section["rules"].as_u64(), Some(29), "section 17 rules field must be 29");
}

#[test]
fn section_07_and_17_have_required_top_level_fields() {
    for name in ["07-foundations", "17-framing"] {
        let section = load_section(name);
        assert!(section.get("title").is_some(), "section {} must have a title", name);
        assert!(section.get("summary").is_some(), "section {} must have a summary", name);
        assert!(section.get("reference").is_some(), "section {} must have a reference", name);
        assert!(section.get("start").is_some(), "section {} must have a start", name);
        assert!(section.get("measurement").is_some(), "section {} must have a measurement", name);
        assert!(section.get("notes").is_some(), "section {} must have notes", name);
        assert!(section.get("steps").is_some(), "section {} must have steps", name);
        assert!(section.get("rules").is_some(), "section {} must have rules", name);
    }
}

#[test]
fn section_07_has_at_least_40_steps() {
    let section = load_section("07-foundations");
    let steps = section["steps"].as_array().expect("steps must be an array");
    assert!(steps.len() >= 40, "section 07 must have at least 40 steps, found {}", steps.len());
}

#[test]
fn section_17_has_at_least_35_steps() {
    let section = load_section("17-framing");
    let steps = section["steps"].as_array().expect("steps must be an array");
    assert!(steps.len() >= 35, "section 17 must have at least 35 steps, found {}", steps.len());
}

#[test]
fn section_07_and_17_use_metric_measurement() {
    for name in ["07-foundations", "17-framing"] {
        let section = load_section(name);
        assert_eq!(section["measurement"].as_str(), Some("metric"), "section {} must use metric measurement", name);
    }
}
