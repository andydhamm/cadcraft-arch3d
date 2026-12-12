//! Guide section 03 (doors): the interior door is moved by dragging it along its wall, not with the Move
//! Opening tool. The section carries exactly one non-setup `drag` step that presses on the door and drags
//! it along the wall, and no longer clicks **Move Opening** or carries a gap. Reads only the section's
//! JSON; the replay itself is `guide_sections`.
use serde_json::{json, Value};

mod guide_p28_03_doors;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/03-doors/section.json");

/// The section's steps; panics when the file is missing or is not a section.
fn steps() -> Vec<Value> {
    steps_at(SECTION)
}

/// Reads `path` and returns its section's `steps` list. Panics when the file cannot be read, is not JSON, or
/// lacks a `steps` array (the documented "fails when the file is missing / is not a section" contract).
fn steps_at(path: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
    steps_from_json(&text).unwrap_or_else(|| panic!("{path} is not a section (not JSON, or no `steps` list)"))
}

/// Parses `json` into the section's `steps` list without panicking: None when `json` is not valid JSON, is not a
/// JSON object, or carries no `steps` array.
fn steps_from_json(json: &str) -> Option<Vec<Value>> {
    let section: Value = serde_json::from_str(json).ok()?;
    section.get("steps").and_then(Value::as_array).cloned()
}

/// The non-setup `drag` steps of the section.
fn drag_steps(steps: &[Value]) -> Vec<&Value> {
    steps.iter().filter(|s| s.get("drag").is_some() && s.get("setup").is_none()).collect()
}

/// Whether the step touches the interface (a label, plan, click, scroll, key, text, run, drag, keyword, see,
/// control, inspect or restart step); `expect` and `shot` steps are counted separately by the guide rules.
fn is_interface_step(s: &Value) -> bool {
    matches!(
        s.get("label").is_some()
            || s.get("plan").is_some()
            || s.get("click").is_some()
            || s.get("scroll").is_some()
            || s.get("key").is_some()
            || s.get("text").is_some()
            || s.get("run").is_some()
            || s.get("drag").is_some()
            || s.get("keyword").is_some()
            || s.get("see").is_some()
            || s.get("control").is_some()
            || s.get("inspect").is_some()
            || s.get("restart").is_some(),
        true
    )
}

/// Whether the step only reads state (so it does not change what the shot shows): an `expect` step, an
/// `inspect` step, or an `arch.inspect` run.
fn only_reads(step: &Value) -> bool {
    step.get("expect").is_some() || step.get("inspect").is_some() || step.get("run").and_then(Value::as_str) == Some("arch.inspect")
}

/// The nearest step before the shot named `shot` that does *not* merely read state; None when `shot` is
/// absent, is the first step, or only read steps precede it. Pure (no panic) so its degenerate-input
/// behaviour is testable.
fn nearest_step_before<'a>(steps: &'a [Value], shot: &'a str) -> Option<&'a Value> {
    steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some(shot)).and_then(|at| steps[..at].iter().rev().find(|s| !only_reads(s)))
}

/// The section moves the interior door with a drag: exactly one non-setup `drag` step that presses on the
/// door and drags it to a plan point. Fails when the section file is missing, when it has no non-setup drag
/// step, or when it still clicks **Move Opening**.
#[test]
fn section_03_moves_the_door_with_a_drag_step() {
    // The section file must exist (steps() panics otherwise).
    let steps = steps();

    let drags = drag_steps(&steps);
    assert_eq!(drags.len(), 1, "section 03 must move the interior door with exactly one non-setup drag step, got {drags:?}");
    let drag = drags[0];
    assert!(drag.get("drag").is_some(), "the drag step must press at a plan point: {drag:?}");
    assert!(drag.get("to").is_some(), "the drag step must drag to a plan point: {drag:?}");

    assert!(
        !steps.iter().any(|s| s.get("label").and_then(Value::as_str) == Some("Move Opening")),
        "section 03 must not click **Move Opening** any more"
    );
    assert!(
        !steps.iter().any(|s| s.get("gap").is_some()),
        "section 03 must not carry a gap step"
    );
}

/// The section replays clean against the guide rules: at least 3 shots, 3 expects and 3 interface steps; no
/// gap steps; every text step types a value, not a keyword or JSON; every shot is preceded by a step that
/// changes the model (the see-before-shot rule).
#[test]
fn section_03_replays_clean() {
    let steps = steps();

    let shots = steps.iter().filter(|s| s.get("shot").is_some()).count();
    assert!(shots >= 3, "section 03 needs at least 3 shots, got {shots}");
    let expects = steps.iter().filter(|s| s.get("expect").is_some()).count();
    assert!(expects >= 3, "section 03 needs at least 3 expects, got {expects}");
    let interface = steps.iter().filter(|s| is_interface_step(s) && s.get("setup").is_none()).count();
    assert!(interface >= 3, "section 03 needs at least 3 interface steps, got {interface}");

    assert!(!steps.iter().any(|s| s.get("gap").is_some()), "section 03 must not carry a gap step");
    for s in steps.iter().filter(|s| s.get("text").is_some()) {
        assert!(
            s.get("text").and_then(Value::as_str).is_some_and(|t| t.parse::<f64>().is_ok()),
            "the text step {s:?} must type a value, not a keyword or JSON"
        );
    }

    for s in steps.iter().filter(|s| s.get("shot").is_some()) {
        let shot = s.get("shot").and_then(Value::as_str).expect("shot step names its shot");
        assert!(
            nearest_step_before(&steps, shot).is_some(),
            "the shot `{shot}` must be preceded by a step that changes the model"
        );
    }
}

/// `steps_at` (and therefore `steps`) panics when the section file cannot be read: this is what makes the
/// file "fail when the file is missing". The path is guaranteed non-existent on this host.
#[test]
fn steps_at_panics_on_a_missing_section_file() {
    let missing = "/nonexistent/cadcraft-guide-03-section-does-not-exist.json";
    assert!(std::panic::catch_unwind(|| steps_at(&missing)).is_err());
}

/// Hostile input to `steps_from_json`: empty, malformed, non-object, and missing or non-array `steps`
/// all return `None`; a valid empty `steps` array returns `Some(vec![])`.
#[test]
fn steps_from_json_none_for_empty_malformed_and_incomplete() {
    assert_eq!(steps_from_json(""), None);
    assert_eq!(steps_from_json("not json"), None);
    assert_eq!(steps_from_json("[1, 2, 3]"), None);
    assert_eq!(steps_from_json("42"), None);
    assert_eq!(steps_from_json("{}"), None);
    assert_eq!(steps_from_json(r#"{"steps": 42}"#), None);
    assert_eq!(steps_from_json(r#"{"steps": null}"#), None);
    assert_eq!(steps_from_json(r#"{"steps": []}"#), Some(vec![]));
    assert_eq!(steps_from_json(r#"{"steps": [{"a": 1}, {"b": 2}]}"#), Some(vec![json!({"a": 1}), json!({"b": 2})]));
}
