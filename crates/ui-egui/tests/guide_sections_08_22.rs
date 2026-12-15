//! Hardening tests for guide sections 08 (Roofs) and 22 (Cameras and the 3D view).
//!
//! These tests verify the JSON structure and content of the two sections
//! hardened in p29-guide-sections-d: the roof plane is drawn outside the house
//! where it can be seen, and the cameras frame the house properly.

use std::fs;
use std::path::Path;

fn load_section(name: &str) -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("CARGO_MANIFEST_DIR has no parent")
        .parent()
        .expect("workspace root has no parent")
        .join("docs")
        .join("arch3d")
        .join("guide")
        .join("sections")
        .join(name)
        .join("section.json");
    let content = fs::read_to_string(&path).expect("failed to read section.json");
    serde_json::from_str(&content).expect("section.json is not valid JSON")
}

#[test]
fn section_08_roof_plane_is_outside_house() {
    let section = load_section("08-roofs");
    let steps = section["steps"].as_array().expect("section 08 has no steps");

    // Find the Roof Plane tool steps and collect the plan clicks.
    let mut found_roof_plane = false;
    let mut plan_clicks = Vec::new();

    for step in steps {
        if step.get("label").and_then(|l| l.as_str()) == Some("Roof Plane") {
            found_roof_plane = true;
        }
        if found_roof_plane {
            if let Some(plan) = step.get("plan") {
                plan_clicks.push(plan.clone());
            }
            if step.get("key").and_then(|k| k.as_str()) == Some("Enter") && plan_clicks.len() == 3 {
                break;
            }
        }
    }

    assert!(found_roof_plane, "Roof Plane step not found in section 08");
    assert_eq!(plan_clicks.len(), 3, "Expected 3 plan clicks for the roof plane, got {}", plan_clicks.len());

    // The house is at (8,5) to (16,13). The roof plane must be outside the
    // house on the south side (y < 5) so it is visible in the default 3D view.
    let eave_start = plan_clicks[0].as_array().expect("plan click is not an array");
    let eave_end = plan_clicks[1].as_array().expect("plan click is not an array");
    let wall_point = plan_clicks[2].as_array().expect("plan click is not an array");

    assert_eq!(eave_start[0].as_f64().expect("x is not a number"), 10.0);
    assert_eq!(eave_start[1].as_f64().expect("y is not a number"), 3.0);
    assert_eq!(eave_end[0].as_f64().expect("x is not a number"), 14.0);
    assert_eq!(eave_end[1].as_f64().expect("y is not a number"), 3.0);
    assert_eq!(wall_point[0].as_f64().expect("x is not a number"), 12.0);
    assert_eq!(wall_point[1].as_f64().expect("y is not a number"), 5.0);
}

#[test]
fn section_22_camera_frames_house() {
    let section = load_section("22-cameras-and-3d-views");
    let steps = section["steps"].as_array().expect("section 22 has no steps");

    // Find the Camera tool steps and collect the plan clicks.
    let mut found_camera = false;
    let mut plan_clicks = Vec::new();

    for step in steps {
        if step.get("label").and_then(|l| l.as_str()) == Some("Camera") {
            found_camera = true;
        }
        if found_camera {
            if let Some(plan) = step.get("plan") {
                plan_clicks.push(plan.clone());
            }
            if step.get("key").and_then(|k| k.as_str()) == Some("Enter") && plan_clicks.len() == 2 {
                break;
            }
        }
    }

    assert!(found_camera, "Camera step not found in section 22");
    assert_eq!(plan_clicks.len(), 2, "Expected 2 plan clicks for the camera, got {}", plan_clicks.len());

    // The camera must stand far enough away to frame the whole house.
    // The house is at (8,5) to (16,13); the eye is at (12,-7) and the target
    // at (12,9), giving a 14 m view distance.
    let eye = plan_clicks[0].as_array().expect("plan click is not an array");
    let target = plan_clicks[1].as_array().expect("plan click is not an array");

    assert_eq!(eye[0].as_f64().expect("x is not a number"), 12.0);
    assert_eq!(eye[1].as_f64().expect("y is not a number"), -7.0);
    assert_eq!(target[0].as_f64().expect("x is not a number"), 12.0);
    assert_eq!(target[1].as_f64().expect("y is not a number"), 9.0);
}

#[test]
fn section_22_zoom_includes_camera_position() {
    let section = load_section("22-cameras-and-3d-views");
    let steps = section["steps"].as_array().expect("section 22 has no steps");

    // The zoom must be wide enough to include the camera position at y=-7,
    // so the user can click there. With center (12,6) and height 28, the view
    // extends from y=-8 to y=20.
    let mut found_zoom = false;
    for step in steps {
        if step.get("run").and_then(|r| r.as_str()) == Some("zoom") {
            found_zoom = true;
            let params = step["params"].as_object().expect("zoom params is not an object");
            let height = params["height"].as_f64().expect("height is not a number");
            let center = params["center"].as_array().expect("center is not an array");
            let cy = center[1].as_f64().expect("center y is not a number");

            // The camera at y=-7 must be inside the zoomed view.
            let view_min_y = cy - height / 2.0;
            let view_max_y = cy + height / 2.0;
            assert!(-7.0 >= view_min_y && -7.0 <= view_max_y, "Camera position y=-7 is outside the zoom view [{}..{}]", view_min_y, view_max_y);
            break;
        }
    }
    assert!(found_zoom, "zoom step not found in section 22");
}

#[test]
fn sections_have_rules_29() {
    let section_08 = load_section("08-roofs");
    let section_22 = load_section("22-cameras-and-3d-views");

    assert_eq!(section_08["rules"].as_u64().expect("rules is not a number"), 29, "section 08 must have rules: 29");
    assert_eq!(section_22["rules"].as_u64().expect("rules is not a number"), 29, "section 22 must have rules: 29");
}

#[test]
fn sections_are_valid_json_with_required_fields() {
    for name in ["08-roofs", "22-cameras-and-3d-views"] {
        let section = load_section(name);

        assert!(section.get("title").is_some(), "Missing title in {}", name);
        assert!(section.get("summary").is_some(), "Missing summary in {}", name);
        assert!(section.get("steps").is_some(), "Missing steps in {}", name);
        assert!(section.get("rules").is_some(), "Missing rules in {}", name);

        let steps = section["steps"].as_array().expect("steps is not an array");
        assert!(!steps.is_empty(), "No steps in {}", name);
    }
}
