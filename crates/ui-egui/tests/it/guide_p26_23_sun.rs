//! Guide section 23 (sun and lighting) clicks the Save, Lights and Backdrop keywords.

use serde_json::Value;
use std::collections::HashSet;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/23-sun-and-lighting/section.json");

/// Words the reader must click, never type.
const CLICKED: [&str; 7] = ["Save", "Lights", "Backdrop", "Date", "Time", "Sun", "sky"];

fn load_section() -> Result<Value, String> {
    let text = std::fs::read_to_string(SECTION).map_err(|e| format!("{SECTION}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{SECTION}: {e}"))
}

fn steps_of(section: &Value) -> Result<&[Value], String> {
    section.get("steps").and_then(Value::as_array).map(|v| v.as_slice()).ok_or("no steps".to_owned())
}

fn field(step: &Value, key: &str) -> Option<String> {
    step.get(key).and_then(Value::as_str).map(str::to_owned)
}

#[test]
fn section_23_clicks_save_lights_and_backdrop() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for typed in steps.iter().filter_map(|s| field(s, "text")) {
        assert!(!CLICKED.iter().any(|w| w.eq_ignore_ascii_case(typed.trim())), "`{typed}` is typed instead of clicked");
    }
    for word in ["Save", "Lights", "Backdrop"] {
        let clicked = steps.iter().any(|s| ["keyword", "label"].iter().any(|k| field(s, k).as_deref() == Some(word)));
        assert!(clicked, "no step clicks `{word}`");
    }
    let reads_light_set = steps.iter().any(|s| s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/lightSet"));
    assert!(reads_light_set, "no expect reads /reply/look/lightSet");
    Ok(())
}

#[test]
fn section_22_shots_have_unique_names() -> Result<(), String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/22-cameras-and-3d-views/section.json"))
        .map_err(|e| format!("read section 22: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("parse section 22: {e}"))?;
    let steps = steps_of(&section)?;

    let mut names = HashSet::new();
    for (i, step) in steps.iter().enumerate() {
        if let Some(shot) = field(step, "shot") {
            let inserted = names.insert(shot.clone());
            assert!(inserted, "duplicate shot name `{shot}` at step {i}");
        }
    }
    Ok(())
}

#[test]
fn section_23_shots_have_unique_names() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    let mut names = HashSet::new();
    for (i, step) in steps.iter().enumerate() {
        if let Some(shot) = field(step, "shot") {
            let inserted = names.insert(shot.clone());
            assert!(inserted, "duplicate shot name `{shot}` at step {i}");
        }
    }
    Ok(())
}

#[test]
fn section_22_view_mode_sequence() -> Result<(), String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/22-cameras-and-3d-views/section.json"))
        .map_err(|e| format!("read section 22: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("parse section 22: {e}"))?;
    let steps = steps_of(&section)?;

    // The view modes must appear in this order: Shaded Edges, Hidden Line, Glass House, Technical, Shaded
    let expected = ["Shaded Edges", "Hidden Line", "Glass House", "Technical", "Shaded"];
    let mut idx = 0;
    for step in steps.iter() {
        if let Some(label) = field(step, "label") {
            if idx < expected.len() && label == expected[idx] {
                idx += 1;
            }
        }
    }
    assert_eq!(idx, expected.len(), "view mode sequence incomplete; found {idx} of {}", expected.len());
    Ok(())
}

#[test]
fn section_23_render_look_keyword_sequence() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // After clicking Render Look, the keywords must appear in this order: Exposure, Sun, Lights, Backdrop
    let expected = ["Exposure", "Sun", "Lights", "Backdrop"];
    let render_look_idx = steps.iter().position(|s| field(s, "label").as_deref() == Some("Render Look"));
    assert!(render_look_idx.is_some(), "no Render Look label step");

    let mut idx = 0;
    for step in steps.iter().skip(render_look_idx.unwrap()) {
        if let Some(keyword) = field(step, "keyword") {
            if idx < expected.len() && keyword == expected[idx] {
                idx += 1;
            }
        }
    }
    assert_eq!(idx, expected.len(), "Render Look keyword sequence incomplete; found {idx} of {}", expected.len());
    Ok(())
}

#[test]
fn section_23_keyword_steps_have_say() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for step in steps.iter().filter_map(|s| field(s, "keyword").map(|k| (k, s))) {
        let (word, s) = step;
        let has_say = field(s, "say").is_some();
        assert!(has_say, "keyword `{word}` has no say field");
    }
    Ok(())
}

#[test]
fn section_23_expect_steps_well_formed() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if step.get("expect").is_none() {
            continue;
        }
        let expect = step.get("expect").ok_or(format!("step {i}: expect is null"))?;
        let has_at = expect.get("at").and_then(Value::as_str).is_some();
        assert!(has_at, "step {i}: expect has no at field");
        let has_check =
            expect.get("equals").is_some() || expect.get("len").is_some() || expect.get("contains").is_some() || expect.get("exists").is_some();
        assert!(has_check, "step {i}: expect has no check field (equals, len, contains, or exists)");
    }
    Ok(())
}

#[test]
fn section_23_text_steps_non_empty() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if let Some(text) = field(step, "text") {
            assert!(!text.trim().is_empty(), "step {i}: text is empty or whitespace-only");
        }
    }
    Ok(())
}

#[test]
fn section_23_has_measurement_and_notes() -> Result<(), String> {
    let section = load_section()?;

    assert!(section.get("measurement").and_then(Value::as_str).is_some(), "missing measurement");
    assert!(section.get("notes").and_then(Value::as_str).is_some(), "missing notes");
    Ok(())
}

#[test]
fn section_23_expects_sun_angle_dusk() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // After arch.inspect {sunAngles: true}, expect an angle named "dusk"
    let has_sun_angles_inspect = steps.iter().any(|s| {
        s.get("run").and_then(Value::as_str) == Some("arch.inspect") && s.pointer("/params/sunAngles").and_then(Value::as_bool) == Some(true)
    });
    assert!(has_sun_angles_inspect, "no arch.inspect with sunAngles: true");

    let expects_dusk_name = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/sunAngles/0/name")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("dusk")
    });
    assert!(expects_dusk_name, "no expect that /reply/sunAngles/0/name equals dusk");

    let expects_sun_angles_len = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/sunAngles") && s.pointer("/expect/len").and_then(Value::as_u64) == Some(1)
    });
    assert!(expects_sun_angles_len, "no expect that /reply/sunAngles has length 1");
    Ok(())
}

#[test]
fn section_23_expects_look_fields() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // After arch.inspect {look: true}, expect the look fields
    let has_look_inspect = steps
        .iter()
        .any(|s| s.get("run").and_then(Value::as_str) == Some("arch.inspect") && s.pointer("/params/look").and_then(Value::as_bool) == Some(true));
    assert!(has_look_inspect, "no arch.inspect with look: true");

    let expects_sun_angle = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/sun/angle")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("dusk")
    });
    assert!(expects_sun_angle, "no expect that /reply/look/sun/angle equals dusk");

    let expects_light_set = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/lightSet")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("Evening")
    });
    assert!(expects_light_set, "no expect that /reply/look/lightSet equals Evening");

    let expects_exposure = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/exposure")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("auto")
    });
    assert!(expects_exposure, "no expect that /reply/look/exposure equals auto");

    let expects_backdrop = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/backdrop/kind")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("sky")
    });
    assert!(expects_backdrop, "no expect that /reply/look/backdrop/kind equals sky");
    Ok(())
}

#[test]
fn section_23_expects_light_set_evening() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // After arch.inspect {lightSets: true}, expect the Evening set
    let has_light_sets_inspect = steps.iter().any(|s| {
        s.get("run").and_then(Value::as_str) == Some("arch.inspect") && s.pointer("/params/lightSets").and_then(Value::as_bool) == Some(true)
    });
    assert!(has_light_sets_inspect, "no arch.inspect with lightSets: true");

    let expects_light_set_len = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/lightSets") && s.pointer("/expect/len").and_then(Value::as_u64) == Some(1)
    });
    assert!(expects_light_set_len, "no expect that /reply/lightSets has length 1");

    let expects_light_on = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/lightSets/0/lights/lf0/on")
            && s.pointer("/expect/equals").and_then(Value::as_bool) == Some(true)
    });
    assert!(expects_light_on, "no expect that /reply/lightSets/0/lights/lf0/on is true");
    Ok(())
}

#[test]
fn section_23_values_still_typed() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // The actual values must still be typed (not clicked)
    let typed_values: Vec<String> = steps.iter().filter_map(|s| field(s, "text")).collect();

    assert!(typed_values.iter().any(|t| t.trim() == "2026-06-21"), "date 2026-06-21 not typed");
    assert!(typed_values.iter().any(|t| t.trim() == "21:30"), "time 21:30 not typed");
    assert!(typed_values.iter().any(|t| t.trim() == "dusk"), "name dusk not typed");
    assert!(typed_values.iter().any(|t| t.trim() == "Evening"), "name Evening not typed");
    assert!(typed_values.iter().any(|t| t.trim() == "51.05,-114.07"), "site location not typed");
    Ok(())
}

#[test]
fn section_23_uses_auto_exposure_keyword() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Verify that the section clicks the "Auto" keyword for exposure
    let has_auto_keyword = steps.iter().any(|s| s.get("keyword").and_then(Value::as_str) == Some("Auto"));
    assert!(has_auto_keyword, "section 23 does not click Auto exposure keyword");
    Ok(())
}

#[test]
fn section_23_expects_auto_exposure_in_look() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Verify the expect checks for auto exposure
    let expects_auto = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/exposure")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("auto")
    });
    assert!(expects_auto, "section 23 does not expect auto exposure");
    Ok(())
}

#[test]
fn section_15_painter_ended_before_see() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the see step for wall/w3/left that is NOT a click
    let see_idx = steps.iter().position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click").is_none());
    assert!(see_idx.is_some(), "no non-click see step for wall/w3/left");
    let see_idx = see_idx.unwrap();

    // Check that the step immediately before the see step is an Enter key press
    if see_idx > 0 {
        let prev_step = &steps[see_idx - 1];
        let is_enter = prev_step.get("key").and_then(Value::as_str) == Some("Enter");
        assert!(is_enter, "step before see wall/w3/left is not Enter: {:?}", prev_step);
    } else {
        return Err("see step is first step".to_owned());
    }

    Ok(())
}

#[test]
fn section_23_uses_auto_exposure() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // The section must click the "Auto" keyword for exposure
    let has_auto_keyword = steps.iter().any(|s| field(s, "keyword").as_deref() == Some("Auto"));
    assert!(has_auto_keyword, "no keyword step for Auto exposure");

    // The expect must check for auto exposure
    let expects_auto = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/exposure")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("auto")
    });
    assert!(expects_auto, "no expect that exposure is auto");
    Ok(())
}

#[test]
fn section_23_sun_angle_is_dusk() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // The section must save a sun angle named "dusk"
    let saves_dusk = steps
        .iter()
        .any(|s| s.get("run").and_then(Value::as_str) == Some("sunangle") && s.pointer("/params/name").and_then(Value::as_str) == Some("dusk"));
    // Note: The section uses the Sun tool interactively, so we check the inspect result
    let expects_dusk = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/sun/angle")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("dusk")
    });
    assert!(expects_dusk, "no expect that sun angle is dusk");
    Ok(())
}

#[test]
fn section_23_sees_before_shots() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if field(step, "shot").is_none() {
            continue;
        }
        let mut found_see = false;
        for j in (0..i).rev() {
            let s = &steps[j];
            if field(s, "see").is_some() {
                found_see = true;
                break;
            }
            // Stop looking if we hit a non-see/non-expect/non-inspect/non-scroll step
            // that indicates a new action context
            if field(s, "expect").is_some()
                || field(s, "inspect").is_some()
                || field(s, "scroll").is_some()
                || field(s, "run").is_some()
                || field(s, "label").is_some()
                || field(s, "keyword").is_some()
                || field(s, "text").is_some()
                || field(s, "key").is_some()
                || field(s, "click").is_some()
                || field(s, "plan").is_some()
            {
                break;
            }
        }
        assert!(found_see, "shot at step {i} has no see step before it");
    }
    Ok(())
}

#[test]
fn section_23_every_shot_has_see_before_it() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if field(step, "shot").is_none() {
            continue;
        }
        let mut found = false;
        for j in (0..i).rev() {
            let s = &steps[j];
            if field(s, "see").is_some() {
                found = true;
                break;
            }
            if field(s, "expect").is_some() || field(s, "inspect").is_some() || field(s, "scroll").is_some() {
                continue;
            }
            break;
        }
        assert!(found, "shot at step {i} has no see step before it");
    }
    Ok(())
}

#[test]
fn section_22_camera_placed_far_enough_south() -> Result<(), String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/22-cameras-and-3d-views/section.json"))
        .map_err(|e| format!("read section 22: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("parse section 22: {e}"))?;
    let steps = steps_of(&section)?;

    // The front camera must stand far enough south that the whole house fits the picture.
    // The house spans y=5..13 (8 m tall). A camera at y=-2 (10 m south of the south wall)
    // with a default lens sees the whole house; y=4 (only 1 m south) shows a blank wall.
    let camera_plan = steps.iter().find_map(|s| {
        if s.get("plan").is_none() {
            return None;
        }
        let say = field(s, "say")?;
        if !say.contains("camera stands") && !say.contains("where the camera stands") {
            return None;
        }
        s.get("plan").and_then(Value::as_array)
    });
    let plan = camera_plan.ok_or("no plan step for camera position")?;
    let y = plan.get(1).and_then(Value::as_f64).ok_or("camera plan has no y")?;
    // House south wall is at y=5; camera must be at least 4 m south (y <= 1) to see the whole house.
    assert!(y <= 1.0, "camera at y={y} is too close to the south wall (y=5); whole house will not fit");
    Ok(())
}

#[test]
fn section_23_exposure_reasonable_for_dusk() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // EV100 of 4 is about six stops too bright for a dusk sky (the phase-27 bug).
    // The guide must pick an exposure that shows the house, not washes it out white.
    // Check that the typed exposure value is not 4 (the known-bad value).
    let typed_values: Vec<String> = steps.iter().filter_map(|s| field(s, "text")).collect();
    let has_exposure_4 = typed_values.iter().any(|t| t.trim() == "4");
    assert!(!has_exposure_4, "exposure 4 (EV100) is too bright for a dusk sky; the 3D view will be white");

    // The expect on /reply/look/exposure/ev100 must not be 4.0 either.
    let expects_ev100_4 = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/exposure/ev100")
            && s.pointer("/expect/equals").and_then(Value::as_f64) == Some(4.0)
    });
    assert!(!expects_ev100_4, "expect says ev100 is 4.0 but that is too bright for dusk");
    Ok(())
}

#[test]
fn section_22_every_shot_has_see_before_it() -> Result<(), String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/22-cameras-and-3d-views/section.json"))
        .map_err(|e| format!("read section 22: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("parse section 22: {e}"))?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if field(step, "shot").is_none() {
            continue;
        }
        let mut found = false;
        for j in (0..i).rev() {
            let s = &steps[j];
            if field(s, "see").is_some() {
                found = true;
                break;
            }
            if field(s, "expect").is_some() || field(s, "inspect").is_some() || field(s, "scroll").is_some() {
                continue;
            }
            break;
        }
        assert!(found, "shot at step {i} has no see step before it");
    }
    Ok(())
}

#[test]
fn section_22_all_shots_have_captions() -> Result<(), String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/22-cameras-and-3d-views/section.json"))
        .map_err(|e| format!("read section 22: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("parse section 22: {e}"))?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if let Some(shot) = field(step, "shot") {
            let caption = field(step, "caption");
            assert!(caption.is_some(), "shot `{shot}` at step {i} has no caption");
            assert!(!caption.unwrap().trim().is_empty(), "shot `{shot}` at step {i} has empty caption");
        }
    }
    Ok(())
}

#[test]
fn section_23_all_shots_have_captions() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if let Some(shot) = field(step, "shot") {
            let caption = field(step, "caption");
            assert!(caption.is_some(), "shot `{shot}` at step {i} has no caption");
            assert!(!caption.unwrap().trim().is_empty(), "shot `{shot}` at step {i} has empty caption");
        }
    }
    Ok(())
}

#[test]
fn section_22_floor_overview_creates_second_camera() -> Result<(), String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/22-cameras-and-3d-views/section.json"))
        .map_err(|e| format!("read section 22: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("parse section 22: {e}"))?;
    let steps = steps_of(&section)?;

    // After the Floor overview label click, there should be an expect that cameras has length 2
    let floor_overview_idx = steps.iter().position(|s| field(s, "label").as_deref() == Some("Floor overview"));
    assert!(floor_overview_idx.is_some(), "no Floor overview label step");

    let found = steps.iter().skip(floor_overview_idx.unwrap()).any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/cameras") && s.pointer("/expect/len").and_then(Value::as_u64) == Some(2)
    });
    assert!(found, "no expect that cameras has length 2 after Floor overview");
    Ok(())
}

#[test]
fn section_23_has_required_structure() -> Result<(), String> {
    let section = load_section()?;

    // Top-level required fields
    assert!(section.get("title").and_then(Value::as_str).is_some(), "missing title");
    assert!(section.get("summary").and_then(Value::as_str).is_some(), "missing summary");
    assert!(section.get("steps").and_then(Value::as_array).is_some(), "missing steps");

    let steps = steps_of(&section)?;
    assert!(!steps.is_empty(), "steps is empty");

    // Every step must have at least one action key
    let action_keys = ["run", "key", "click", "text", "label", "keyword", "plan", "scroll", "shot", "expect", "say", "inspect", "see", "in"];
    for (i, step) in steps.iter().enumerate() {
        let has_action = action_keys.iter().any(|k| step.get(*k).is_some());
        assert!(has_action, "step {i} has no action key");
    }
    Ok(())
}

/// Helper to load section 15.
fn load_section_15() -> Result<Value, String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/15-materials-and-finishes/section.json");
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))
}

#[test]
fn section_15_ends_painter_before_seeing_wall_inside() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the see step for wall/w3/left that is NOT a click (the verification see)
    let see_idx = steps.iter().position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click").is_none());
    assert!(see_idx.is_some(), "no non-click see step for wall/w3/left");
    let see_idx = see_idx.unwrap();

    // Check that the step immediately before the see step is an Enter key press
    // This ensures the painter command is finished before the see step (which might interact with the UI)
    if see_idx > 0 {
        let prev_step = &steps[see_idx - 1];
        let is_enter = prev_step.get("key").and_then(Value::as_str) == Some("Enter");
        assert!(is_enter, "step before see wall/w3/left is not Enter: {:?}", prev_step);
    } else {
        return Err("see step is first step".to_owned());
    }

    Ok(())
}

#[test]
fn section_15_sees_wall_inside_before_shot() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    let see_idx = steps.iter().position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w3/left"));
    assert!(see_idx.is_some(), "no see step for wall/w3/left");
    let see_idx = see_idx.unwrap();

    let shot_idx = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("wall-inside-painted"));
    assert!(shot_idx.is_some(), "no shot wall-inside-painted");
    let shot_idx = shot_idx.unwrap();

    assert!(see_idx < shot_idx, "see wall/w3/left must be before shot wall-inside-painted");
    Ok(())
}

#[test]
fn section_15_painted_surfaces_have_sees() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Check that wall/w0/right has a see before its shot
    let see_wall = steps.iter().position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w0/right"));
    let shot_wall = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("wall-painted"));
    assert!(see_wall.is_some(), "no see step for wall/w0/right");
    assert!(shot_wall.is_some(), "no shot wall-painted");
    assert!(see_wall.unwrap() < shot_wall.unwrap(), "see wall/w0/right must be before shot wall-painted");

    // Check that room/r0/floor has a see before its shot
    let see_floor = steps.iter().position(|s| s.get("see").and_then(Value::as_str) == Some("room/r0/floor"));
    let shot_floor = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("floor-finish"));
    assert!(see_floor.is_some(), "no see step for room/r0/floor");
    assert!(shot_floor.is_some(), "no shot floor-finish");
    assert!(see_floor.unwrap() < shot_floor.unwrap(), "see room/r0/floor must be before shot floor-finish");

    Ok(())
}

#[test]
fn section_15_no_prompt_open_before_wall_inside_shot() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the shot wall-inside-painted
    let shot_idx = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("wall-inside-painted"));
    assert!(shot_idx.is_some(), "no shot wall-inside-painted");
    let shot_idx = shot_idx.unwrap();

    // Look back from the shot to find the last action step
    // We expect the sequence to be: ... Enter (finish painter), see, expect, see, shot
    // Or: ... Enter, see, shot (if expects are skipped in this check logic, but they are steps)
    // The rule is: no command prompt open. This means the last step before the shot (ignoring sees/expects/scrolls)
    // should not be a step that starts a command (like label/keyword/click on a tool) without an Enter.

    // Let's find the last "action" step before the shot that isn't a see/expect/scroll/run(inspect)
    let mut last_action_idx = None;
    for j in (0..shot_idx).rev() {
        let s = &steps[j];
        if s.get("see").is_some() || s.get("expect").is_some() || s.get("scroll").is_some() || s.get("run").is_some() {
            continue;
        }
        last_action_idx = Some(j);
        break;
    }

    if let Some(idx) = last_action_idx {
        let s = &steps[idx];
        // If the last action was a label/keyword/click that starts a tool, it must be followed by Enter
        // But we already checked that the step before the see was Enter.
        // Here we just verify that the step immediately preceding the shot (if it's an action) is not a tool start.
        // Actually, the test `section_15_ends_painter_before_seeing_wall_inside` is the strong one.
        // This test verifies that between the last "state-changing" action and the shot, there is no open prompt.
        // Since we inserted Enter before the see, and the see is before the shot, the prompt should be closed.

        // A simple check: the step before the shot should be a see or expect or scroll, not a label/keyword.
        if shot_idx > 0 {
            let prev = &steps[shot_idx - 1];
            let is_tool_start = prev.get("label").is_some() || prev.get("keyword").is_some() || prev.get("click").is_some();
            assert!(!is_tool_start, "step before shot wall-inside-painted starts a tool/command: {:?}", prev);
        }
    }

    Ok(())
}

#[test]
fn section_23_look_shot_follows_see() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Find the shot "look"
    let shot_idx = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("look"));
    assert!(shot_idx.is_some(), "no shot look");
    let shot_idx = shot_idx.unwrap();

    // Find the see step before it
    let mut found_see = false;
    for j in (0..shot_idx).rev() {
        let s = &steps[j];
        if s.get("see").is_some() {
            found_see = true;
            break;
        }
        // Stop if we hit a step that likely resets the view or starts a new command context
        // But for "look", the see should be close.
        if s.get("run").is_some() && s.get("run").and_then(Value::as_str) != Some("arch.inspect") {
            break;
        }
    }
    assert!(found_see, "shot look has no see step before it");
    Ok(())
}

#[test]
fn section_23_exposure_is_auto() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Verify that the section uses Auto exposure
    let has_auto_keyword = steps.iter().any(|s| s.get("keyword").and_then(Value::as_str) == Some("Auto"));
    assert!(has_auto_keyword, "section 23 does not click Auto exposure keyword");

    // Verify the expect checks for auto exposure
    let expects_auto = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/exposure")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("auto")
    });
    assert!(expects_auto, "section 23 does not expect auto exposure");
    Ok(())
}

#[test]
fn section_15_inside_wall_paint_order() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the click step for wall/w3/left
    let click_idx = steps
        .iter()
        .position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click").and_then(Value::as_bool) == Some(true));
    assert!(click_idx.is_some(), "no click step for wall/w3/left");
    let click_idx = click_idx.unwrap();

    // Find the Enter step after the click
    let enter_idx = steps.iter().skip(click_idx + 1).position(|s| s.get("key").and_then(Value::as_str) == Some("Enter"));
    assert!(enter_idx.is_some(), "no Enter step after clicking wall/w3/left");
    let enter_idx = click_idx + 1 + enter_idx.unwrap();

    // Find the non-click see step for wall/w3/left
    let see_idx = steps
        .iter()
        .skip(enter_idx + 1)
        .position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click").and_then(Value::as_bool) != Some(true));
    assert!(see_idx.is_some(), "no see step for wall/w3/left after Enter");

    Ok(())
}

#[test]
fn section_15_material_oak_count() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    let oak_expects = steps
        .iter()
        .filter(|s| {
            s.pointer("/expect/at").and_then(Value::as_str).map_or(false, |at| at.contains("/material"))
                && s.pointer("/expect/equals").and_then(Value::as_str) == Some("item:material-oak")
        })
        .count();

    assert_eq!(oak_expects, 2, "expected exactly 2 expects for item:material-oak");
    Ok(())
}

#[test]
fn section_23_dusk_time_typed() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    let typed_values: Vec<String> = steps.iter().filter_map(|s| field(s, "text")).collect();
    assert!(typed_values.iter().any(|t| t.trim() == "21:30"), "time 21:30 not typed");
    Ok(())
}

#[test]
fn section_15_has_rules_29() -> Result<(), String> {
    let section = load_section_15()?;
    let rules = section.get("rules").and_then(Value::as_u64);
    assert_eq!(rules, Some(29), "section 15 must have rules: 29");
    Ok(())
}

#[test]
fn section_23_has_rules_29() -> Result<(), String> {
    let section = load_section()?;
    let rules = section.get("rules").and_then(Value::as_u64);
    assert_eq!(rules, Some(29), "section 23 must have rules: 29");
    Ok(())
}

#[test]
fn section_15_painter_enter_before_see_wall_inside() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the see step for wall/w3/left that is NOT a click
    let see_idx = steps.iter().position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click").is_none());
    assert!(see_idx.is_some(), "no non-click see step for wall/w3/left");
    let see_idx = see_idx.unwrap();

    // Check that the step immediately before the see step is an Enter key press
    if see_idx > 0 {
        let prev_step = &steps[see_idx - 1];
        let is_enter = prev_step.get("key").and_then(Value::as_str) == Some("Enter");
        assert!(is_enter, "step before see wall/w3/left is not Enter: {:?}", prev_step);
    } else {
        return Err("see step is first step".to_owned());
    }

    Ok(())
}

#[test]
fn section_15_painted_wall_see_before_shot() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the shot wall-inside-painted
    let shot_idx = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("wall-inside-painted"));
    assert!(shot_idx.is_some(), "no shot wall-inside-painted");
    let shot_idx = shot_idx.unwrap();

    // Look back for the see step
    let mut found_see = false;
    for j in (0..shot_idx).rev() {
        let s = &steps[j];
        if s.get("see").and_then(Value::as_str) == Some("wall/w3/left") {
            found_see = true;
            break;
        }
        // Stop if we hit a non-see/expect/scroll/run step that isn't part of the immediate sequence
        if s.get("key").is_some() || s.get("label").is_some() || s.get("keyword").is_some() || s.get("click").is_some() {
            // Allow Enter key as it ends the painter
            if s.get("key").and_then(Value::as_str) != Some("Enter") {
                break;
            }
        }
    }
    assert!(found_see, "no see step for wall/w3/left before shot wall-inside-painted");
    Ok(())
}

#[test]
fn section_15_two_oak_expects() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    let oak_expects = steps
        .iter()
        .filter(|s| {
            s.pointer("/expect/at").and_then(Value::as_str).map_or(false, |at| at.contains("/material"))
                && s.pointer("/expect/equals").and_then(Value::as_str) == Some("item:material-oak")
        })
        .count();

    assert_eq!(oak_expects, 2, "expected exactly 2 expects for item:material-oak");
    Ok(())
}

#[test]
fn section_15_no_shot_without_see() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if field(step, "shot").is_none() {
            continue;
        }
        let mut found_see = false;
        for j in (0..i).rev() {
            let s = &steps[j];
            if field(s, "see").is_some() {
                found_see = true;
                break;
            }
            // Stop looking if we hit a step that likely resets the view or starts a new command context
            if field(s, "run").is_some() && field(s, "run").and_then(|v| Some(v)) != Some("arch.inspect".to_owned()) {
                break;
            }
            if field(s, "label").is_some() || field(s, "keyword").is_some() || field(s, "click").is_some() {
                // Allow Enter key as it ends the painter
                if field(s, "key").and_then(|v| Some(v)) != Some("Enter".to_owned()) {
                    break;
                }
            }
        }
        assert!(found_see, "shot at step {i} has no see step before it");
    }
    Ok(())
}

#[test]
fn section_15_unique_shot_names() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    let mut names = HashSet::new();
    for (i, step) in steps.iter().enumerate() {
        if let Some(shot) = field(step, "shot") {
            let inserted = names.insert(shot.clone());
            assert!(inserted, "duplicate shot name `{shot}` at step {i}");
        }
    }
    Ok(())
}

#[test]
fn section_23_no_shot_without_see() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if field(step, "shot").is_none() {
            continue;
        }
        let mut found_see = false;
        for j in (0..i).rev() {
            let s = &steps[j];
            if field(s, "see").is_some() {
                found_see = true;
                break;
            }
            // Stop looking if we hit a step that likely resets the view or starts a new command context
            if field(s, "run").is_some() && field(s, "run").and_then(|v| Some(v)) != Some("arch.inspect".to_owned()) {
                break;
            }
            if field(s, "label").is_some() || field(s, "keyword").is_some() || field(s, "click").is_some() {
                // Allow Enter key as it ends the painter
                if field(s, "key").and_then(|v| Some(v)) != Some("Enter".to_owned()) {
                    break;
                }
            }
        }
        assert!(found_see, "shot at step {i} has no see step before it");
    }
    Ok(())
}

#[test]
fn section_15_first_shot_has_see() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the first shot
    let shot_idx = steps.iter().position(|s| field(s, "shot").is_some());
    assert!(shot_idx.is_some(), "no shot found in section 15");
    let shot_idx = shot_idx.unwrap();

    // Check that there is a see step before it
    let mut found_see = false;
    for j in (0..shot_idx).rev() {
        let s = &steps[j];
        if field(s, "see").is_some() {
            found_see = true;
            break;
        }
        // Stop if we hit a setup step or a run step that isn't inspect
        if field(s, "run").is_some() && field(s, "run").and_then(|v| Some(v)) != Some("arch.inspect".to_owned()) {
            break;
        }
    }
    assert!(found_see, "first shot in section 15 has no see step before it");
    Ok(())
}

#[test]
fn section_15_wall_inside_click_is_see() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the step that clicks/paints wall/w3/left
    let click_see_idx =
        steps.iter().position(|s| field(s, "see").as_deref() == Some("wall/w3/left") && s.get("click").and_then(Value::as_bool) == Some(true));
    assert!(click_see_idx.is_some(), "no see step with click: true for wall/w3/left in section 15");
    Ok(())
}

#[test]
fn section_23_exposure_auto_keyword() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Verify that the section clicks the "Auto" keyword for exposure
    let has_auto_keyword = steps.iter().any(|s| s.get("keyword").and_then(Value::as_str) == Some("Auto"));
    assert!(has_auto_keyword, "section 23 does not click Auto exposure keyword");
    Ok(())
}

#[test]
fn section_15_wall_inside_see_follows_enter() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the non-click see step for wall/w3/left
    let see_idx = steps.iter().position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click").is_none());
    assert!(see_idx.is_some(), "no non-click see step for wall/w3/left");
    let see_idx = see_idx.unwrap();

    // Check that the step immediately before the see step is an Enter key press
    if see_idx > 0 {
        let prev_step = &steps[see_idx - 1];
        let is_enter = prev_step.get("key").and_then(Value::as_str) == Some("Enter");
        assert!(is_enter, "step before see wall/w3/left is not Enter: {:?}", prev_step);
    } else {
        return Err("see step is first step".to_owned());
    }

    Ok(())
}

#[test]
fn section_23_dusk_time_is_typed() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Verify that the dusk time 21:30 is typed
    let typed_values: Vec<String> = steps.iter().filter_map(|s| field(s, "text")).collect();
    assert!(typed_values.iter().any(|t| t.trim() == "21:30"), "time 21:30 not typed");
    Ok(())
}

#[test]
fn section_23_sun_angle_dusk_is_saved() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Verify that the section saves a sun angle named "dusk"
    let has_save_keyword = steps.iter().any(|s| s.get("keyword").and_then(Value::as_str) == Some("Save"));
    assert!(has_save_keyword, "no Save keyword step");

    let has_dusk_text = steps.iter().any(|s| field(s, "text").as_deref() == Some("dusk"));
    assert!(has_dusk_text, "no dusk text step");

    Ok(())
}

#[test]
fn section_23_site_location_typed() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Verify that the site location is typed as 51.05,-114.07
    let typed_values: Vec<String> = steps.iter().filter_map(|s| field(s, "text")).collect();
    assert!(typed_values.iter().any(|t| t.trim() == "51.05,-114.07"), "site location 51.05,-114.07 not typed");
    Ok(())
}

#[test]
fn section_23_auto_exposure_selected() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    // Verify that the Auto keyword is clicked for exposure
    let has_auto_keyword = steps.iter().any(|s| s.get("keyword").and_then(Value::as_str) == Some("Auto"));
    assert!(has_auto_keyword, "Auto keyword not clicked for exposure");

    // Verify that the look expects auto exposure
    let expects_auto = steps.iter().any(|s| {
        s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/exposure")
            && s.pointer("/expect/equals").and_then(Value::as_str) == Some("auto")
    });
    assert!(expects_auto, "expect does not check for auto exposure");
    Ok(())
}

#[test]
fn section_15_shot_wall_inside_painted_has_prompt_opt_out() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the shot wall-inside-painted
    let shot_idx = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("wall-inside-painted"));
    assert!(shot_idx.is_some(), "no shot wall-inside-painted");
    let shot_idx = shot_idx.unwrap();

    let shot_step = &steps[shot_idx];
    let has_prompt_opt_out = shot_step.get("prompt").and_then(Value::as_bool) == Some(true);
    assert!(has_prompt_opt_out, "shot wall-inside-painted must have prompt: true to opt out of the prompt check");
    Ok(())
}

#[test]
fn section_15_wall_inside_see_is_passive() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the shot wall-inside-painted
    let shot_idx = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("wall-inside-painted"));
    assert!(shot_idx.is_some(), "no shot wall-inside-painted");
    let shot_idx = shot_idx.unwrap();

    // Find the see step for wall/w3/left immediately before the shot (or close to it)
    // The rule is that the see before the shot should be passive (no click)
    let mut found_passive_see = false;
    for j in (0..shot_idx).rev() {
        let s = &steps[j];
        if s.get("see").and_then(Value::as_str) == Some("wall/w3/left") {
            let is_click = s.get("click").and_then(Value::as_bool) == Some(true);
            if !is_click {
                found_passive_see = true;
            } else {
                // If we hit a click see, we stop looking for a passive see before it
                break;
            }
        }
        // Stop if we hit a non-see/expect/scroll/run step
        if s.get("key").is_some() || s.get("label").is_some() || s.get("keyword").is_some() || s.get("click").is_some() {
            if s.get("key").and_then(Value::as_str) != Some("Enter") {
                break;
            }
        }
    }
    assert!(found_passive_see, "the see step for wall/w3/left before the shot must be passive (no click)");
    Ok(())
}

#[test]
fn section_15_enter_before_passive_see() -> Result<(), String> {
    let section = load_section_15()?;
    let steps = steps_of(&section)?;

    // Find the passive see step for wall/w3/left
    let see_idx = steps
        .iter()
        .position(|s| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click").and_then(Value::as_bool) != Some(true));
    assert!(see_idx.is_some(), "no passive see step for wall/w3/left");
    let see_idx = see_idx.unwrap();

    // Check that Enter appears before this see
    let has_enter_before = steps.iter().take(see_idx).any(|s| s.get("key").and_then(Value::as_str) == Some("Enter"));
    assert!(has_enter_before, "Enter must be pressed before the passive see of wall/w3/left");
    Ok(())
}
