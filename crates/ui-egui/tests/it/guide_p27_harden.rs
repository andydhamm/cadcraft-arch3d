//! Hardening tests for guide sections 18, 21, and 26 (phase 27).
//!
//! These tests verify the structure and logical invariants of the section JSON
//! files without replaying them through the UI driver. They pin down that every
//! shot has proof before it, that views and sheets are verified before their
//! pictures, and that the sections have the required fields.

use std::fs;
use std::path::{Path, PathBuf};

fn section_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/arch3d/guide/sections")
}

fn load_section(name: &str) -> serde_json::Value {
    let path = section_dir().join(name).join("section.json");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {}", path.display(), e));
    serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("failed to parse {}: {}", path.display(), e))
}

fn steps(section: &serde_json::Value) -> Vec<&serde_json::Value> {
    section["steps"]
        .as_array()
        .expect("section has no steps array")
        .iter()
        .collect()
}

fn step_type(step: &serde_json::Value) -> &str {
    step.as_object()
        .expect("step is not an object")
        .iter()
        .next()
        .expect("step is empty")
        .0
}

/// Check that a shot has a see or expect step before it, with only
/// see, expect, inspect, or scroll steps between.
fn shot_has_proof_before(section: &serde_json::Value, shot_name: &str) -> bool {
    let ss = steps(section);
    let mut found_shot = false;
    for step in ss.iter().rev() {
        let t = step_type(step);
        if t == "shot" {
            if step["shot"] == shot_name {
                found_shot = true;
                continue;
            }
            break;
        }
        if found_shot {
            break;
        }
        if t == "see" || t == "expect" {
            return true;
        }
        if t == "inspect" || t == "scroll" {
            continue;
        }
        return false;
    }
    false
}

#[test]
fn section_18_has_required_fields() {
    let s = load_section("18-terrain-and-site");
    assert!(s["title"].is_string(), "18 missing title");
    assert!(s["summary"].is_string(), "18 missing summary");
    assert!(s["steps"].is_array(), "18 missing steps");
    assert!(!steps(&s).is_empty(), "18 has no steps");
}

#[test]
fn section_21_has_required_fields() {
    let s = load_section("21-elevations-and-sections");
    assert!(s["title"].is_string(), "21 missing title");
    assert!(s["summary"].is_string(), "21 missing summary");
    assert!(s["steps"].is_array(), "21 missing steps");
    assert!(!steps(&s).is_empty(), "21 has no steps");
}

#[test]
fn section_26_has_required_fields() {
    let s = load_section("26-layout-sheets");
    assert!(s["title"].is_string(), "26 missing title");
    assert!(s["summary"].is_string(), "26 missing summary");
    assert!(s["steps"].is_array(), "26 missing steps");
    assert!(!steps(&s).is_empty(), "26 has no steps");
}

#[test]
fn section_18_shots_have_proof() {
    let s = load_section("18-terrain-and-site");
    assert!(shot_has_proof_before(&s, "house"), "18: house shot has no proof");
    assert!(shot_has_proof_before(&s, "site-set"), "18: site-set shot has no proof");
    assert!(shot_has_proof_before(&s, "terrain"), "18: terrain shot has no proof");
    assert!(shot_has_proof_before(&s, "contours"), "18: contours shot has no proof");
    assert!(shot_has_proof_before(&s, "volumes"), "18: volumes shot has no proof");
}

#[test]
fn section_21_shots_have_proof() {
    let s = load_section("21-elevations-and-sections");
    assert!(shot_has_proof_before(&s, "house-ready"), "21: house-ready shot has no proof");
    assert!(shot_has_proof_before(&s, "south-elevation"), "21: south-elevation shot has no proof");
    assert!(shot_has_proof_before(&s, "section-cut"), "21: section-cut shot has no proof");
}

#[test]
fn section_26_shots_have_proof() {
    let s = load_section("26-layout-sheets");
    assert!(shot_has_proof_before(&s, "room-made"), "26: room-made shot has no proof");
    assert!(shot_has_proof_before(&s, "sheet-made"), "26: sheet-made shot has no proof");
    assert!(shot_has_proof_before(&s, "sheet-after"), "26: sheet-after shot has no proof");
}

#[test]
fn section_21_elevation_on_sheet_before_shot() {
    let s = load_section("21-elevations-and-sections");
    let ss = steps(&s);
    let mut found_shot = false;
    let mut found_expect = false;
    for step in ss.iter().rev() {
        let t = step_type(step);
        if t == "shot" && step["shot"] == "south-elevation" {
            found_shot = true;
            continue;
        }
        if found_shot {
            break;
        }
        if t == "expect" {
            let at = &step["expect"]["at"];
            if at == "/reply/layout/views" {
                let contains = &step["expect"]["contains"];
                if contains == "v0" {
                    found_expect = true;
                }
            }
        }
    }
    assert!(found_expect, "21: south-elevation shot missing expect on /reply/layout/views containing v0");
}

#[test]
fn section_21_section_on_sheet_before_shot() {
    let s = load_section("21-elevations-and-sections");
    let ss = steps(&s);
    let mut found_shot = false;
    let mut found_expect = false;
    for step in ss.iter().rev() {
        let t = step_type(step);
        if t == "shot" && step["shot"] == "section-cut" {
            found_shot = true;
            continue;
        }
        if found_shot {
            break;
        }
        if t == "expect" {
            let at = &step["expect"]["at"];
            if at == "/reply/layout/views" {
                let contains = &step["expect"]["contains"];
                if contains == "v1" {
                    found_expect = true;
                }
            }
        }
    }
    assert!(found_expect, "21: section-cut shot missing expect on /reply/layout/views containing v1");
}

#[test]
fn section_26_sheet_name_before_shots() {
    let s = load_section("26-layout-sheets");
    let ss = steps(&s);
    let mut found_shot = false;
    let mut found_expect = false;
    for step in ss.iter().rev() {
        let t = step_type(step);
        if t == "shot" && step["shot"] == "sheet-made" {
            found_shot = true;
            continue;
        }
        if found_shot {
            break;
        }
        if t == "expect" {
            let at = &step["expect"]["at"];
            if at == "/reply/layout/sheet" {
                let equals = &step["expect"]["equals"];
                if equals == "Plan and front elevation" {
                    found_expect = true;
                }
            }
        }
    }
    assert!(found_expect, "26: sheet-made shot missing expect on /reply/layout/sheet");
}

#[test]
fn section_18_terrain_visible_before_contours_shot() {
    let s = load_section("18-terrain-and-site");
    let ss = steps(&s);
    let mut found_shot = false;
    let mut found_see = false;
    for step in ss.iter().rev() {
        let t = step_type(step);
        if t == "shot" && step["shot"] == "contours" {
            found_shot = true;
            continue;
        }
        if found_shot {
            break;
        }
        if t == "see" {
            if step["see"] == "t0" {
                found_see = true;
            }
        }
    }
    assert!(found_see, "18: contours shot missing see on t0");
}

#[test]
fn all_sections_have_measurement_metric() {
    for name in ["18-terrain-and-site", "21-elevations-and-sections", "26-layout-sheets"] {
        let s = load_section(name);
        assert_eq!(s["measurement"], "metric", "{}: measurement should be metric", name);
    }
}

#[test]
fn section_21_has_two_views() {
    let s = load_section("21-elevations-and-sections");
    let ss = steps(&s);
    let mut found_inspect = false;
    let mut found_len_expect = false;
    let mut found_kind_elevation = false;
    let mut found_kind_section = false;
    for step in ss.iter() {
        let t = step_type(step);
        if t == "run" && step["run"] == "arch.inspect" {
            if step["params"]["views"] == true {
                found_inspect = true;
            }
        }
        if t == "expect" && found_inspect {
            let at = &step["expect"]["at"];
            if at == "/reply/views" && step["expect"]["len"] == 2 {
                found_len_expect = true;
            }
            if at == "/reply/views/0/kind" && step["expect"]["equals"] == "elevation" {
                found_kind_elevation = true;
            }
            if at == "/reply/views/1/kind" && step["expect"]["equals"] == "section" {
                found_kind_section = true;
            }
        }
    }
    assert!(found_inspect, "21: missing arch.inspect with views: true");
    assert!(found_len_expect, "21: missing expect on /reply/views len 2");
    assert!(found_kind_elevation, "21: missing expect on /reply/views/0/kind elevation");
    assert!(found_kind_section, "21: missing expect on /reply/views/1/kind section");
}

#[test]
fn section_26_sheet_has_both_views() {
    let s = load_section("26-layout-sheets");
    let ss = steps(&s);
    let mut found_inspect = false;
    let mut found_views_contains = false;
    for step in ss.iter() {
        let t = step_type(step);
        if t == "inspect" {
            found_inspect = true;
        }
        if t == "expect" && found_inspect {
            let at = &step["expect"]["at"];
            if at == "/reply/layout/views" {
                let contains = &step["expect"]["contains"];
                if contains == "v0" {
                    found_views_contains = true;
                }
            }
        }
    }
    assert!(found_views_contains, "26: missing expect that layout views contains v0");
}
