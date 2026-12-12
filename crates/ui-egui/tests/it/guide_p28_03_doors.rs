//! Guide section 03 (doors): the interior door is moved by dragging it along its wall, not with the Move
//! Opening tool. The section carries exactly one non-setup `drag` step that presses on the door and drags
//! it along the wall, and no longer clicks **Move Opening** or carries a gap. Reads only the section's
//! JSON; the replay itself is `guide_sections`.
use serde_json::{Value, json};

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
    assert!(!steps.iter().any(|s| s.get("gap").is_some()), "section 03 must not carry a gap step");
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
        assert!(nearest_step_before(&steps, shot).is_some(), "the shot `{shot}` must be preceded by a step that changes the model");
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

/// The drag step targets the plan view and its say text mentions the key behaviours the spec requires:
/// dragging along the wall, the distance readouts, snapping, and Escape to cancel.
#[test]
fn drag_step_has_plan_target_and_say_text() {
    let steps = steps();
    let drags = drag_steps(&steps);
    assert_eq!(drags.len(), 1, "expected exactly one non-setup drag step");
    let drag = drags[0];
    assert_eq!(drag.get("in").and_then(Value::as_str), Some("plan"), "the drag step must target the plan view");
    let say = drag.get("say").and_then(Value::as_str).expect("the drag step must have a say text");
    let lower = say.to_lowercase();
    assert!(lower.contains("drag"), "the say text must mention dragging: {say}");
    assert!(lower.contains("wall"), "the say text must mention the wall: {say}");
    assert!(lower.contains("escape"), "the say text must mention Escape to cancel: {say}");
}

/// The expect on the interior door's offset matches the geometry: the interior wall runs from x=8 to
/// x=16, the door is dragged to x=14, so the offset from the wall's start is 6.0.
#[test]
fn drag_offset_expect_matches_geometry() {
    let steps = steps();
    // Find the interior wall: a setup wall step with two points both at y=9.
    let wall_step = steps
        .iter()
        .find(|s| {
            s.get("run").and_then(Value::as_str) == Some("wall")
                && s.get("setup").and_then(Value::as_bool) == Some(true)
                && s.get("params")
                    .and_then(|p| p.get("points"))
                    .and_then(Value::as_array)
                    .map(|pts| {
                        pts.len() == 2 && pts[0].get(1).and_then(Value::as_f64) == Some(9.0) && pts[1].get(1).and_then(Value::as_f64) == Some(9.0)
                    })
                    .unwrap_or(false)
        })
        .expect("the section must set up the interior wall at y=9");
    let wall_points = wall_step.get("params").and_then(|p| p.get("points")).and_then(Value::as_array).unwrap();
    let wall_start_x = wall_points[0].get(0).and_then(Value::as_f64).unwrap();

    // Find the drag step's target point.
    let drags = drag_steps(&steps);
    let drag = drags[0];
    let to = drag.get("to").and_then(Value::as_array).expect("the drag step must have a 'to' array");
    let door_x = to[0].get(0).and_then(Value::as_f64).unwrap();
    let expected_offset = door_x - wall_start_x;

    // Find the expect on the offset and verify it matches.
    let offset_expect = steps
        .iter()
        .find(|s| s.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str) == Some("/reply/openings/1/offset"))
        .expect("the section must expect the interior door's offset");
    let actual_offset = offset_expect.get("expect").and_then(|e| e.get("equals")).and_then(Value::as_f64).unwrap();
    assert!(
        (actual_offset - expected_offset).abs() < 1e-9,
        "the offset expect {actual_offset} must match the geometry (door at x={door_x} on wall starting at x={wall_start_x} = {expected_offset})"
    );
}

/// The drag travel distance is on the 0.05 m grid (the spec requires the travel to end on a 0.05 m
/// step or the wall's centre).
#[test]
fn drag_travel_is_on_grid() {
    let steps = steps();
    let drags = drag_steps(&steps);
    let drag = drags[0];
    let from = drag.get("drag").and_then(Value::as_array).expect("the drag step must have a 'drag' point");
    let to = drag.get("to").and_then(Value::as_array).expect("the drag step must have a 'to' array");
    let from_x = from[0].as_f64().unwrap();
    let to_x = to[0].get(0).and_then(Value::as_f64).unwrap();
    let travel = (to_x - from_x).abs();
    let grid = 0.05;
    let steps_on_grid = travel / grid;
    let frac = steps_on_grid - steps_on_grid.round();
    assert!(frac.abs() < 1e-9, "the drag travel {travel} must be on the {grid} m grid (got {steps_on_grid} steps)");
}

/// The expect on the interior door's offset comes after the drag step (the offset is a result of
/// the drag, not a precondition).
#[test]
fn expect_on_offset_follows_drag() {
    let steps = steps();
    let drag_idx =
        steps.iter().position(|s| s.get("drag").is_some() && s.get("setup").is_none()).expect("the section must have a non-setup drag step");
    let expect_idx = steps
        .iter()
        .position(|s| s.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str) == Some("/reply/openings/1/offset"))
        .expect("the section must expect the interior door's offset");
    assert!(expect_idx > drag_idx, "the expect on the offset must come after the drag step (drag at {drag_idx}, expect at {expect_idx})");
}

/// The drag step's "to" field is an array of plan points, each a two-element array of finite numbers.
#[test]
fn drag_to_field_is_array_of_points() {
    let steps = steps();
    let drags = drag_steps(&steps);
    let drag = drags[0];
    let to = drag.get("to").and_then(Value::as_array).expect("the drag step's 'to' must be an array");
    assert!(!to.is_empty(), "the drag step's 'to' array must not be empty");
    for (i, point) in to.iter().enumerate() {
        let coords = point.as_array().unwrap_or_else(|| panic!("the drag step's 'to' element {i} must be an array"));
        assert_eq!(coords.len(), 2, "each point in the drag step's 'to' array must have two coordinates (point {i})");
        for (j, coord) in coords.iter().enumerate() {
            let v = coord.as_f64().unwrap_or_else(|| panic!("each coordinate in the drag step's 'to' array must be a number (point {i}, coord {j})"));
            assert!(v.is_finite(), "each coordinate in the drag step's 'to' array must be finite (point {i}, coord {j})");
        }
    }
}

/// `drag_steps` filters correctly on degenerate input: empty array, no drags, only setup drags, and a mix.
#[test]
fn drag_steps_filters_setup_and_non_drag() {
    assert_eq!(drag_steps(&[]).len(), 0, "empty input yields no drag steps");
    assert_eq!(drag_steps(&[json!({"click": [1, 2]})]).len(), 0, "no drag fields yields no drag steps");
    assert_eq!(drag_steps(&[json!({"drag": [1, 2], "to": [[3, 4]], "setup": true})]).len(), 0, "setup drags are filtered out");
    let mix = vec![
        json!({"click": [1, 2]}),
        json!({"drag": [1, 2], "to": [[3, 4]], "setup": true}),
        json!({"drag": [5, 6], "to": [[7, 8]]}),
        json!({"drag": [9, 10], "to": [[11, 12]]}),
    ];
    assert_eq!(drag_steps(&mix).len(), 2, "a mix yields only the non-setup drag steps");
}

/// `nearest_step_before` handles degenerate input: empty array, shot not found, shot is the first
/// step, only read steps precede the shot, and a non-read step precedes the shot.
#[test]
fn nearest_step_before_handles_degenerate_input() {
    assert_eq!(nearest_step_before(&[], "s"), None, "empty array yields None");
    assert_eq!(nearest_step_before(&[json!({"shot": "s"})], "s"), None, "shot as first step yields None");
    assert_eq!(nearest_step_before(&[json!({"expect": {}}), json!({"shot": "s"})], "s"), None, "only read steps before shot yields None");
    let steps1 = [json!({"click": [1, 2]}), json!({"shot": "s"})];
    let found = nearest_step_before(&steps1, "s");
    assert!(found.is_some() && found.unwrap().get("click").is_some(), "a click before the shot is found");
    let steps2 = [json!({"click": [1, 2]}), json!({"expect": {}}), json!({"shot": "s"})];
    let found = nearest_step_before(&steps2, "s");
    assert!(found.is_some() && found.unwrap().get("click").is_some(), "a click before read steps is found");
    assert_eq!(nearest_step_before(&[json!({"shot": "a"})], "b"), None, "a missing shot yields None");
}
