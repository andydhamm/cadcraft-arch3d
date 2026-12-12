use serde_json::Value;
use std::fs;
use std::path::Path;

const SECTION_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/02-walls/section.json");

fn read_section(path: &str) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    match section.get("steps") {
        Some(v) if v.is_array() => Ok(section),
        _ => Err(format!("{path}: missing steps array")),
    }
}

#[test]
fn section_02_moves_a_partition_with_a_drag_step() {
    let section = read_section(SECTION_PATH).expect("guide section 02 must exist and parse");
    let steps = section["steps"].as_array().expect("section steps must be an array");

    let mut saw_drag = false;
    let mut saw_drag_say = false;
    let mut saw_post_drag_inspect = false;
    let mut saw_expected_end = false;
    let mut saw_see_after_move = false;
    let mut saw_shot_after_move = false;

    for (idx, step) in steps.iter().enumerate() {
        if let Some(drag) = step.get("drag") {
            if !step.get("setup").is_some() {
                saw_drag = true;
                assert!(step.get("say").and_then(Value::as_str).is_some_and(|s| s.len() >= 12), "drag step at {idx} must have a reader sentence");
                assert!(drag.is_array() || drag.is_object(), "drag step must be a point or handle object");
                saw_drag_say = true;
            }
        }
        if step.get("run").and_then(Value::as_str) == Some("arch.inspect")
            && step.get("params").and_then(Value::as_object).and_then(|p| p.get("walls")).is_some()
        {
            let next = steps.iter().skip(idx + 1).find(|s| !s.get("expect").is_none() || s.get("see").is_some() || s.get("shot").is_some());
            if next.is_some() {
                saw_post_drag_inspect = true;
            }
        }
        if let Some(expect) = step.get("expect").and_then(Value::as_object) {
            let at = expect.get("at").and_then(Value::as_str).unwrap_or("");
            if at.ends_with("/start/0") && expect.get("min").and_then(Value::as_f64).is_some() {
                saw_expected_end = true;
            }
        }
        if step.get("see").is_some() && step.get("in").and_then(Value::as_str) == Some("plan") {
            if steps.iter().take(idx + 1).any(|s| s.get("drag").is_some()) {
                saw_see_after_move = true;
            }
        }
        if step.get("shot").and_then(Value::as_str).is_some() {
            if steps.iter().take(idx + 1).any(|s| s.get("drag").is_some()) {
                saw_shot_after_move = true;
            }
        }
    }

    assert!(saw_drag, "section 02 must contain a non-setup drag step");
    assert!(saw_drag_say, "drag step must include a talk-to-reader `say` message");
    assert!(saw_post_drag_inspect, "section 02 must inspect walls after moving the partition");
    assert!(saw_expected_end, "section 02 must expect the moved wall's new start coordinate");
    assert!(saw_see_after_move, "section 02 must include a `see` on the moved partition before its shot");
    assert!(saw_shot_after_move, "section 02 must include a captioned shot after the move");
}

#[test]
fn section_02_replays_clean() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/guide/sections");
    let section = root.join("02-walls").join("section.json");
    assert!(section.is_file(), "missing guide section: {}", section.display());

    let text = fs::read_to_string(&section).unwrap_or_else(|e| panic!("cannot read {}: {e}", section.display()));
    let section_json: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("cannot parse {}: {e}", section.display()));
    let steps = section_json["steps"].as_array().expect("section steps array");

    let mut actual_drag_steps = 0;
    for step in steps {
        if step.get("drag").is_some() && !step.get("setup").is_some() {
            actual_drag_steps += 1;
            assert!(step.get("say").and_then(Value::as_str).is_some_and(|s| s.len() >= 12), "non-setup drag step needs a say sentence");
        }
        if step.get("gap").is_some() {
            panic!("section 02 must have no gap step: {step:?}");
        }
    }

    assert!(actual_drag_steps >= 1, "section 02 must contain at least one non-setup drag step");
    let mut saw_shots = 0;
    let mut saw_expects = 0;
    for step in steps {
        if step.get("shot").is_some() {
            saw_shots += 1;
        }
        if step.get("expect").is_some() {
            saw_expects += 1;
        }
    }
    assert!(saw_shots >= 3, "section 02 must have at least 3 shots");
    assert!(saw_expects >= 3, "section 02 must have at least 3 expects");
    assert!(steps.iter().any(|step| step.get("drag").is_some() && !step.get("setup").is_some()), "section 02 must move by drag");
}
