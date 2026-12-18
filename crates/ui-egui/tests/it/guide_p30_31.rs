//! Guide section 31 (door and cabinet hardware): the section exists and holds the picture, expect and
//! rule counts the guide asks for. The step-by-step replay itself is `guide_sections`, which replays
//! every section folder against the real interface.
use serde_json::Value;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/31-door-and-cabinet-hardware/section.json");

/// The section's JSON; panics when the file is missing or is not JSON (so the test fails when the
/// section is missing).
fn section() -> Value {
    let text = std::fs::read_to_string(SECTION).unwrap_or_else(|e| panic!("cannot read {SECTION}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{SECTION} is not JSON: {e}"))
}

/// The section's steps.
fn steps(section: &Value) -> Vec<Value> {
    section.get("steps").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The section exists and meets the guide's counts: rules 29, at least 4 shots, 3 expects, no gap
/// and no text step that types a choice.
#[test]
fn guide_p30_31_door_and_cabinet_hardware_replays_clean() {
    let section = section();
    assert_eq!(section.get("rules").and_then(Value::as_u64), Some(29), "the section follows rules 29");
    let steps = steps(&section);
    let count = |key: &str| steps.iter().filter(|s| s.get(key).is_some()).count();
    assert!(count("shot") >= 4, "at least 4 shots, got {}", count("shot"));
    assert!(count("expect") >= 3, "at least 3 expects, got {}", count("expect"));
    assert!(!steps.iter().any(|s| s.get("gap").is_some()), "the section holds no gap");
    assert!(!steps.iter().any(|s| s.get("text").is_some()), "the section types no choice");
    for s in steps.iter().filter(|s| s.get("setup").is_none() && s.get("shot").is_none() && s.get("expect").is_none()) {
        let interface = ["label", "keyword", "plan", "drag", "click", "text"].iter().any(|k| s.get(*k).is_some());
        if interface {
            let say = s.get("say").and_then(Value::as_str).unwrap_or("");
            assert!(say.len() >= 12, "an interface step needs a say: {s}");
        }
    }
}

/// The door-schedule shot's caption names the Hardware column and the section expects it once.
#[test]
fn guide_p30_31_door_schedule_shot_names_the_hardware_column() {
    let section = section();
    let steps = steps(&section);
    let on_columns: Vec<&Value> =
        steps.iter().filter(|s| s.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str) == Some("/reply/schedules/0/columns")).collect();
    assert_eq!(on_columns.len(), 1, "exactly one expect on the door schedule's columns");

    let caption = steps.iter().rev().find(|s| s.get("shot").is_some()).and_then(|s| s.get("caption")).and_then(Value::as_str).unwrap_or("");
    assert!(caption.contains("Hardware"), "the last shot's caption names the Hardware column: {caption}");
}

/// The section expects the door schedule to have the hardware column and has no notes key.
#[test]
fn guide_p30_31_expects_the_hardware_column() {
    let section = section();
    assert!(section.get("notes").is_none(), "the notes key should be removed");
    let steps = steps(&section);
    let hw_expect = steps.iter().find(|s| {
        s.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str) == Some("/reply/schedules/0/columns")
            && s.get("expect").and_then(|e| e.get("contains")).and_then(Value::as_str) == Some("hardware")
    });
    assert!(hw_expect.is_some(), "the section must expect the hardware column in the door schedule");
}

/// The section's door schedule is judged in order: its kind, then its columns, then the shot of the
/// table beside the house that proves the Hardware column is drawn.
#[test]
fn guide_p30_31_the_hardware_expect_sits_between_the_kind_and_the_shot() {
    let section = section();
    let steps = steps(&section);
    let expect_at = |s: &Value| s.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str).unwrap_or("").to_string();

    let kind = steps.iter().position(|s| expect_at(s) == "/reply/schedules/0/kind").unwrap_or(usize::MAX);
    let columns = steps.iter().position(|s| expect_at(s) == "/reply/schedules/0/columns").unwrap_or(usize::MAX);
    let shot = steps.iter().rposition(|s| s.get("shot").is_some()).unwrap_or(usize::MAX);

    assert_ne!(kind, usize::MAX, "the section expects the schedule's kind");
    assert_ne!(columns, usize::MAX, "the section expects the schedule's columns");
    assert_ne!(shot, usize::MAX, "the section holds a shot");
    assert!(kind < columns && columns < shot, "the kind expect, the columns expect and the shot must run in that order: {kind}, {columns}, {shot}");

    // The shot's caption says what the picture proves.
    let caption = steps.iter().find(|s| s.get("shot").is_some()).and_then(|s| s.get("caption")).and_then(Value::as_str).unwrap_or("");
    assert!(!caption.is_empty(), "the section's shot has a caption");
}

/// Every shot step has a non-empty caption: a shot without a caption cannot be judged.
#[test]
fn guide_p30_31_every_shot_has_a_caption() {
    let section = section();
    let steps = steps(&section);
    for (i, s) in steps.iter().enumerate() {
        if s.get("shot").is_some() {
            let caption = s.get("caption").and_then(Value::as_str).unwrap_or("");
            assert!(!caption.is_empty(), "shot at step {i} has no caption: {s}");
        }
    }
}

/// Every expect step has an "at" path and one of "equals", "contains" or "len".
#[test]
fn guide_p30_31_every_expect_has_a_path_and_comparison() {
    let section = section();
    let steps = steps(&section);
    for (i, s) in steps.iter().enumerate() {
        if let Some(e) = s.get("expect") {
            assert!(e.get("at").is_some(), "expect at step {i} has no path: {s}");
            let has_cmp = e.get("equals").is_some() || e.get("contains").is_some() || e.get("len").is_some();
            assert!(has_cmp, "expect at step {i} has no comparison: {s}");
        }
    }
}

/// Setup steps use only "run" or "key": no interface steps in setup.
#[test]
fn guide_p30_31_setup_steps_are_non_interface() {
    let section = section();
    let steps = steps(&section);
    let interface_keys = ["label", "keyword", "plan", "drag", "click", "text", "see", "shot", "expect", "inspect", "scroll"];
    for (i, s) in steps.iter().enumerate() {
        if s.get("setup").is_some() {
            for k in &interface_keys {
                assert!(!s.get(*k).is_some(), "setup step {i} uses interface key {k}: {s}");
            }
            assert!(s.get("run").is_some() || s.get("key").is_some(), "setup step {i} uses neither run nor key: {s}");
        }
    }
}

/// No step has multiple primary action keys (e.g. both "label" and "plan").
#[test]
fn guide_p30_31_no_step_has_duplicate_action_keys() {
    let section = section();
    let steps = steps(&section);
    let action_keys = ["run", "label", "keyword", "plan", "drag", "click", "text", "see", "shot", "expect", "inspect", "scroll", "key"];
    for (i, s) in steps.iter().enumerate() {
        let mut found = 0;
        for k in &action_keys {
            if s.get(*k).is_some() {
                found += 1;
            }
        }
        assert!(found <= 1, "step {i} has {found} action keys: {s}");
    }
}

/// All "see" steps target objects created in setup (o0, o1, cb0).
#[test]
fn guide_p30_31_see_targets_are_created_objects() {
    let section = section();
    let steps = steps(&section);
    let valid_targets = ["o0", "o1", "cb0"];
    for (i, s) in steps.iter().enumerate() {
        if let Some(target) = s.get("see").and_then(Value::as_str) {
            assert!(valid_targets.contains(&target), "see at step {i} targets unknown object {target}: {s}");
        }
    }
}
