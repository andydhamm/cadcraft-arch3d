use std::fs;
use std::path::Path;

fn load_section() -> serde_json::Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).unwrap().join("docs/arch3d/guide/sections/07-foundations/section.json");
    let content = fs::read_to_string(&path).unwrap();
    serde_json::from_str(&content).unwrap()
}

#[test]
fn section_07_sets_the_camera_below_ground_by_dragging() {
    let section = load_section();
    let steps = section["steps"].as_array().unwrap();

    let has_height_drag = steps.iter().any(|s| s.get("drag").and_then(|d| d.get("handle")).and_then(|h| h.as_str()) == Some("height"));
    assert!(has_height_drag, "section must drag the camera height handle");

    let has_eyehight_expect =
        steps.iter().any(|s| s.get("expect").and_then(|e| e.get("at")).and_then(|a| a.as_str()).is_some_and(|a| a.contains("eyeHeight")));
    assert!(has_eyehight_expect, "section must expect eyeHeight below 0");

    let has_below_ground_drag = steps.iter().any(|s| {
        s.get("by")
            .and_then(|by| by.as_array())
            .and_then(|v| v.first())
            .and_then(|first| first.as_array())
            .and_then(|coords| coords.get(1))
            .and_then(|y| y.as_f64())
            .is_some_and(|y| y < 0.0)
            || s.get("drag")
                .and_then(|d| d.get("by"))
                .and_then(|by| by.as_array())
                .and_then(|v| v.first())
                .and_then(|first| first.as_array())
                .and_then(|coords| coords.get(1))
                .and_then(|y| y.as_f64())
                .is_some_and(|y| y < 0.0)
    });
    assert!(has_below_ground_drag, "section must drag the height handle below ground");
}

#[test]
fn section_07_has_no_gap() {
    let section = load_section();
    let steps = section["steps"].as_array().unwrap();

    for (i, step) in steps.iter().enumerate() {
        if step.get("gap").is_some() {
            panic!("step {} has a gap", i);
        }
    }
}

#[test]
fn section_07_replays_clean() {
    let section = load_section();
    let steps = section["steps"].as_array().unwrap();

    let mut saw_visible_action = false;
    for (i, step) in steps.iter().enumerate() {
        if let Some(run) = step.get("run").and_then(|r| r.as_str()) {
            let is_setup = step.get("setup").and_then(|s| s.as_bool()).unwrap_or(false);
            if run.split('.').next() == Some("camera") && !is_setup {
                panic!("step {} has a non-setup camera run", i);
            }
        }

        let has_action = step.get("run").is_some()
            || step.get("key").is_some()
            || step.get("click").is_some()
            || step.get("text").is_some()
            || step.get("label").is_some()
            || step.get("expect").is_some()
            || step.get("inspect").is_some()
            || step.get("see").is_some()
            || step.get("shot").is_some()
            || step.get("plan").is_some()
            || step.get("scroll").is_some()
            || step.get("drag").is_some();
        assert!(has_action, "step {} has no action", i);
        if has_action {
            saw_visible_action = true;
        }
    }
    assert!(saw_visible_action, "section should contain visible actions");
}

#[test]
fn section_07_activates_camera_before_drag() {
    let section = load_section();
    let steps = section["steps"].as_array().unwrap();

    let drag_idx = steps.iter().position(|s| s.get("drag").is_some()).expect("section must have a drag step");

    let has_camera_label = steps[..drag_idx]
        .iter()
        .any(|s| s.get("label").and_then(|l| l.as_str()) == Some("Camera") && s.get("in").and_then(|i| i.as_str()) == Some("3D View"));
    assert!(has_camera_label, "section must click Camera in 3D View before dragging");

    let has_under_label = steps[..drag_idx]
        .iter()
        .any(|s| s.get("label").and_then(|l| l.as_str()) == Some("under") && s.get("in").and_then(|i| i.as_str()) == Some("3D View"));
    assert!(has_under_label, "section must click 'under' in 3D View before dragging");
}

#[test]
fn section_07_drag_has_say() {
    let section = load_section();
    let steps = section["steps"].as_array().unwrap();

    let drag_step = steps.iter().find(|s| s.get("drag").is_some()).expect("section must have a drag step");
    let has_say = drag_step.get("say").and_then(|s| s.as_str()).is_some();
    assert!(has_say, "drag step must have a 'say' field");
}

#[test]
fn section_07_no_non_setup_camera_run() {
    let section = load_section();
    let steps = section["steps"].as_array().unwrap();

    for (i, step) in steps.iter().enumerate() {
        if let Some(run) = step.get("run").and_then(|r| r.as_str()) {
            if run.split('.').next() == Some("camera") {
                let is_setup = step.get("setup").and_then(|s| s.as_bool()).unwrap_or(false);
                assert!(is_setup, "step {} has a non-setup camera run", i);
            }
        }
    }
}
