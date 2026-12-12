//! Guide section 22 (cameras) has a see step before every shot and the front camera is far enough south.

use serde_json::Value;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/22-cameras-and-3d-views/section.json");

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
fn section_22_every_shot_has_proof_before_it() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if field(step, "shot").is_none() {
            continue;
        }
        let mut found = false;
        for j in (0..i).rev() {
            let s = &steps[j];
            if field(s, "see").is_some() || field(s, "expect").is_some() || field(s, "inspect").is_some() || field(s, "scroll").is_some() {
                found = true;
                break;
            }
            break;
        }
        assert!(found, "shot at step {i} has no proof (see/expect/inspect/scroll) immediately before it");
    }
    Ok(())
}

#[test]
fn section_22_front_camera_is_far_enough_south() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    let mut camera_clicked = false;
    for step in steps.iter() {
        if field(step, "label").as_deref() == Some("Camera") && field(step, "in").as_deref() == Some("Tool Sets") {
            camera_clicked = true;
            continue;
        }
        if camera_clicked {
            if let Some(plan) = step.get("plan").and_then(Value::as_array) {
                if let Some(y) = plan.get(1).and_then(Value::as_f64) {
                    assert!(y < 5.0, "front camera at y={y} is not far enough south (south wall is at y=5)");
                    return Ok(());
                }
            }
        }
    }
    Err("no plan step found after Camera tool click".to_owned())
}

#[test]
fn section_22_floor_overview_has_see_before_shot() -> Result<(), String> {
    let section = load_section()?;
    let steps = steps_of(&section)?;

    for (i, step) in steps.iter().enumerate() {
        if field(step, "shot").as_deref() != Some("floor-overview") {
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
        assert!(found, "floor-overview shot at step {i} has no see step before it");
        return Ok(());
    }
    Err("no floor-overview shot found".to_owned())
}
