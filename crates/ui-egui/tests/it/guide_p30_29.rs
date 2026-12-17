//! Guide section 29 (materials from the library and the material editor) exists and replays clean
//! through the UI driver: every step is accepted and every `expect` holds.

#[path = "../support/ui_runner.rs"]
mod ui_runner;

use serde_json::{Value, json};

/// The section file this test guards.
const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/29-material-library/section.json");

/// The section, or the reason it cannot be read.
fn section() -> Result<Value, String> {
    let text = std::fs::read_to_string(SECTION).map_err(|e| format!("{SECTION} cannot be read: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("section 29 is not JSON: {e}"))
}

/// Why `expect` does not hold for the step result `res`, if it does not.
fn expect_break(expect: &Value, res: &Value) -> Option<String> {
    let at = expect.get("at").and_then(Value::as_str)?;
    let got = res.pointer(at).cloned().unwrap_or(Value::Null);
    if let Some(want) = expect.get("equals") {
        if &got != want {
            return Some(format!("{at} is {got}, not {want}"));
        }
    }
    if let Some(want) = expect.get("contains").and_then(Value::as_str) {
        if !got.as_str().is_some_and(|s| s.contains(want)) {
            return Some(format!("{at} is {got}, which does not contain {want:?}"));
        }
    }
    if let Some(want) = expect.get("len").and_then(Value::as_u64) {
        if got.as_array().map(Vec::len) != usize::try_from(want).ok() {
            return Some(format!("{at} is {got}, not {want} long"));
        }
    }
    if let Some(want) = expect.get("minLen").and_then(Value::as_u64) {
        if got.as_array().is_none_or(|a| (a.len() as u64) < want) {
            return Some(format!("{at} is {got}, shorter than {want}"));
        }
    }
    None
}

#[test]
fn guide_p30_29_material_library_replays_clean() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;
    // What the driver replays: every step but the expects and the shots, each with the place in the
    // replay of the step an expect checks.
    let mut sent: Vec<Value> = Vec::new();
    let mut checks: Vec<(usize, &Value)> = Vec::new();
    for step in steps {
        if let Some(expect) = step.get("expect") {
            if let Some(last) = sent.len().checked_sub(1) {
                checks.push((last, expect));
            }
        } else if step.get("shot").is_none() {
            sent.push(step.clone());
        }
    }
    assert!(checks.len() >= 3, "section 29 needs at least 3 expects, found {}", checks.len());
    let mut script = json!({"size": [1600, 900], "render": false, "steps": sent});
    for key in ["launch", "measurement"] {
        if let Some(v) = section.get(key) {
            script[key] = v.clone();
        }
    }
    let result = ui_runner::run_script(&script, None)?;
    let results = result["steps"].as_array().cloned().ok_or("no steps in the result")?;
    let mut breaks = Vec::new();
    for (i, r) in results.iter().enumerate() {
        if r["ok"] != true {
            breaks.push(format!("step {} {} was refused: {}", i, sent.get(i).unwrap_or(&Value::Null), r["error"]));
        }
    }
    for (at, expect) in checks {
        if let Some(why) = results.get(at).and_then(|r| expect_break(expect, r)) {
            breaks.push(format!("expect after step {at}: {why}"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The section has the required top-level structure: title, summary, start, measurement, rules,
/// and a non-empty steps array.
#[test]
fn guide_p30_29_section_structure() -> Result<(), String> {
    let section = section()?;
    let mut breaks = Vec::new();
    for key in ["title", "summary", "start", "measurement", "reference", "steps"] {
        if section.get(key).is_none() {
            breaks.push(format!("missing required key {key:?}"));
        }
    }
    if section.get("rules").and_then(Value::as_u64) != Some(29) {
        breaks.push("rules is not 29".to_string());
    }
    if section.get("steps").and_then(Value::as_array).is_none_or(Vec::is_empty) {
        breaks.push("steps is missing or empty".to_string());
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The west wall (wall/w3/left) is painted twice: first with Blue glass, then with Mosaic.
/// This is the core invariant of the fix: the floor keeps the built-in tile, the wall
/// gets two user materials in turn.
#[test]
fn guide_p30_29_west_wall_painted_twice() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    // Count see+click steps targeting wall/w3/left.
    let wall_paints: Vec<usize> = steps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click") == Some(&Value::Bool(true)))
        .map(|(i, _)| i)
        .collect();

    // Count plan clicks (floor paints).
    let plan_clicks: Vec<usize> = steps.iter().enumerate().filter(|(_, s)| s.get("plan").is_some()).map(|(i, _)| i).collect();

    let mut breaks = Vec::new();
    if wall_paints.len() != 2 {
        breaks.push(format!("wall/w3/left is painted {} times, not 2 (steps: {:?})", wall_paints.len(), wall_paints));
    }
    if plan_clicks.len() != 1 {
        breaks.push(format!("the floor is painted {} times, not 1 (steps: {:?})", plan_clicks.len(), plan_clicks));
    }
    // The floor paint (plan click) must come before the first wall paint.
    if let (Some(&floor_step), Some(&first_wall)) = (plan_clicks.first(), wall_paints.first()) {
        if floor_step >= first_wall {
            breaks.push(format!("floor paint at step {floor_step} must come before first wall paint at step {first_wall}"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// Every label step has an "in" field naming the panel (guide rule from phase 27: a twin label
/// needs "in").
#[test]
fn guide_p30_29_all_labels_have_panel() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;
    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        if step.get("label").is_some() && step.get("in").is_none() {
            breaks.push(format!("step {i}: label step has no 'in' field: {step}"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The section meets the guide minimums: at least 3 interface steps, 3 shots, 3 expects.
#[test]
fn guide_p30_29_minimum_steps_and_shots() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let shots = steps.iter().filter(|s| s.get("shot").is_some()).count();
    let expects = steps.iter().filter(|s| s.get("expect").is_some()).count();
    // Interface steps: anything that is not setup and not expect/shot.
    let interface =
        steps.iter().filter(|s| s.get("setup") != Some(&Value::Bool(true)) && s.get("expect").is_none() && s.get("shot").is_none()).count();

    let mut breaks = Vec::new();
    if shots < 3 {
        breaks.push(format!("only {shots} shots, need at least 3"));
    }
    if expects < 3 {
        breaks.push(format!("only {expects} expects, need at least 3"));
    }
    if interface < 3 {
        breaks.push(format!("only {interface} interface steps, need at least 3"));
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// No step references the north wall (wall/w2/left), which is not visible from this section's
/// 3D camera (operator note from the fix).
#[test]
fn guide_p30_29_no_north_wall_reference() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;
    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let step_str = step.to_string();
        if step_str.contains("wall/w2/") {
            breaks.push(format!("step {i} references wall/w2/: {step}"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The section ends with the built-in tile still on the floor and a user material on a wall:
/// after the last `arch.inspect {surfaces}` there is an expect containing 'item:material:' and one
/// containing 'item:user:', no expect on surfaces/8 has 'item:user:', and no plan click or 3D click
/// paints the floor again after the Hex grey tile's one.
#[test]
fn guide_p30_29_ends_with_a_built_in_and_a_user_material() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    // Find the last arch.inspect with surfaces: true.
    let mut last_inspect = None;
    for (i, step) in steps.iter().enumerate() {
        if step.get("run").and_then(Value::as_str) == Some("arch.inspect") && step.get("params").and_then(|p| p.get("surfaces")).is_some() {
            last_inspect = Some(i);
        }
    }
    let last_inspect = last_inspect.ok_or("no arch.inspect {surfaces} step found")?;

    // Collect expects after the last inspect.
    let mut has_built_in = false;
    let mut has_user = false;
    let mut floor_repainted = false;
    for step in &steps[last_inspect + 1..] {
        if let Some(expect) = step.get("expect") {
            let at = expect.get("at").and_then(Value::as_str).unwrap_or("");
            if let Some(contains) = expect.get("contains").and_then(Value::as_str) {
                if contains == "item:material:" {
                    has_built_in = true;
                }
                if contains == "item:user:" {
                    has_user = true;
                    if at == "/reply/surfaces/8/material" {
                        floor_repainted = true;
                    }
                }
            }
        }
    }

    // The plan click that follows the Hex grey tile paints the floor; nothing later may.
    let tile = steps.iter().position(|s| s.get("label").and_then(Value::as_str) == Some("Hex grey tile")).ok_or("no step takes the Hex grey tile")?;
    let after = &steps[tile + 1..];
    let plan_clicks = after.iter().filter(|s| s.get("plan").is_some()).count();
    let floor_clicks = after.iter().filter(|s| s.get("click").is_some() && s.get("see").and_then(Value::as_str) == Some("room/r0/floor")).count();

    let mut breaks = Vec::new();
    if plan_clicks != 1 || floor_clicks != 0 {
        breaks.push(format!("the floor is painted again: {plan_clicks} plan clicks and {floor_clicks} 3D floor clicks after the tile"));
    }
    if !has_built_in {
        breaks.push("no expect containing 'item:material:' after the last inspect".to_string());
    }
    if !has_user {
        breaks.push("no expect containing 'item:user:' after the last inspect".to_string());
    }
    if floor_repainted {
        breaks.push("floor (surfaces/8) was repainted with a user material; it should keep the built-in tile".to_string());
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}
