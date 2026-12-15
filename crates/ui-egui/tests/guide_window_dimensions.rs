//! Hardening tests for the p29 guide sections 01 and 04.
//! Validates the JSON content of the section files against the spec invariants.

use std::fs;
use std::path::Path;

fn load_section(folder: &str) -> serde_json::Value {
    let path = Path::new("../../docs/arch3d/guide/sections").join(folder).join("section.json");
    let content = fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {}", path.display(), e));
    serde_json::from_str(&content).unwrap_or_else(|e| panic!("failed to parse {}: {}", path.display(), e))
}

fn steps_of(section: &serde_json::Value) -> &[serde_json::Value] {
    section["steps"].as_array().expect("section must have a steps array")
}

fn step_label<'a>(s: &'a serde_json::Value) -> Option<&'a str> {
    s.get("label").and_then(|v| v.as_str())
}

fn step_shot<'a>(s: &'a serde_json::Value) -> Option<&'a str> {
    s.get("shot").and_then(|v| v.as_str())
}

fn step_key<'a>(s: &'a serde_json::Value) -> Option<&'a str> {
    s.get("key").and_then(|v| v.as_str())
}

fn step_text<'a>(s: &'a serde_json::Value) -> Option<&'a str> {
    s.get("text").and_then(|v| v.as_str())
}

fn step_plan(s: &serde_json::Value) -> Option<(f64, f64)> {
    s.get("plan").and_then(|v| v.as_array()).filter(|a| a.len() == 2).map(|a| (a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0)))
}

/// Section 01: the window must be placed on the south wall near (14.5, 5).
#[test]
fn guide_01_window_on_south_wall() {
    let section = load_section("01-first-floor-plan");
    let steps = steps_of(&section);

    let window_plan = steps.iter().find(|s| step_plan(s).map(|(x, y)| (x - 14.5).abs() < 0.1 && (y - 5.0).abs() < 0.1).unwrap_or(false));
    assert!(window_plan.is_some(), "section 01 must place the window on the south wall near (14.5, 5)");
}

/// Section 01: before the finished-house shot, the 3D view must be hidden and the plan zoomed.
#[test]
fn guide_01_dimensions_visible_before_final_shot() {
    let section = load_section("01-first-floor-plan");
    let steps = steps_of(&section);

    let shot_idx = steps.iter().position(|s| step_shot(s) == Some("finished-house")).expect("section 01 must have a finished-house shot");

    let before = &steps[..shot_idx];

    let three_d_hidden = before.iter().any(|s| step_label(s) == Some("3D View") && s.get("in").and_then(|v| v.as_str()) == Some("status bar"));
    assert!(three_d_hidden, "section 01 must hide the 3D view before the finished-house shot");

    let zoomed = before.iter().any(|s| s.get("scroll").is_some() || s.get("run").and_then(|v| v.as_str()) == Some("zoom"));
    assert!(zoomed, "section 01 must zoom before the finished-house shot so dimensions are readable");
}

/// Section 04: the window width must be edited to 1.8 (not the default 1.2).
#[test]
fn guide_04_window_width_edited_to_1_8() {
    let section = load_section("04-windows");
    let steps = steps_of(&section);

    let width_idx = steps.iter().position(|s| step_label(s) == Some("Width")).expect("section 04 must have a Width edit step");

    let width_value = steps[width_idx..].iter().find(|s| step_text(s) == Some("1.8"));
    assert!(width_value.is_some(), "section 04 must edit the window width to 1.8");
}

/// Section 04: a camera must be saved (Enter) after being placed.
#[test]
fn guide_04_camera_saved_before_edit() {
    let section = load_section("04-windows");
    let steps = steps_of(&section);

    let camera_idx = steps.iter().position(|s| step_label(s) == Some("Camera")).expect("section 04 must use the Camera tool");

    let enter_after = steps[camera_idx..].iter().find(|s| step_key(s) == Some("Enter"));
    assert!(enter_after.is_some(), "section 04 must save the camera with Enter before editing the window");
}

/// Section 04: the Edit Opening tool must be ended (Escape) before the final shot.
#[test]
fn guide_04_edit_tool_ended_before_shot() {
    let section = load_section("04-windows");
    let steps = steps_of(&section);

    let shot_idx = steps.iter().position(|s| step_shot(s) == Some("edited-window")).expect("section 04 must have an edited-window shot");

    let escape_before = steps[..shot_idx].iter().rev().find(|s| step_key(s) == Some("Escape"));
    assert!(escape_before.is_some(), "section 04 must press Escape to end Edit Opening before the edited-window shot");
}
