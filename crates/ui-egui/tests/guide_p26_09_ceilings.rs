//! Guide section 09 (ceilings): the `tray` picture is taken from a view that shows the tray. The gable roof hides
//! the tray from the default 3D view, so the section proves the view with a `see` step on the tray (a pick at its
//! projected centre strikes it) directly before the shot. Reads only the section's JSON; the replay itself is
//! `guide_sections`.
use serde_json::{Value, json};

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/09-ceilings/section.json");

/// The section's steps; panics when the file is missing or is not a section.
fn steps() -> Vec<Value> {
    steps_at(SECTION)
}

/// Reads `path` and returns its section's `steps` list. Panics when the file cannot be read, is not JSON, or
/// lacks a `steps` array (the documented "fails when the file is missing / is not a section" contract).
fn steps_at(path: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
    steps_from_json(text).unwrap_or_else(|| panic!("{path} is not a section (not JSON, or no `steps` list)"))
}

/// Parses `json` into the section's `steps` list without panicking: None when `json` is not valid JSON, is not a
/// JSON object, or carries no `steps` array. The hostile-input cases `steps_at` must survive, made pure so they
/// are testable.
fn steps_from_json(json: &str) -> Option<Vec<Value>> {
    let section: Value = serde_json::from_str(json).ok()?;
    section.get("steps").and_then(Value::as_array).cloned()
}

/// Whether the step only reads state (so it does not change what the shot shows): an `expect` step, an `inspect`
/// step, or an `arch.inspect` run.
fn only_reads(step: &Value) -> bool {
    step.get("expect").is_some() || step.get("inspect").is_some() || step.get("run").and_then(Value::as_str) == Some("arch.inspect")
}

/// The nearest step before the shot named `shot` that does *not* merely read state; None when `shot` is absent,
/// is the first step, or only read steps precede it. Pure (no panic) so its degenerate-input behaviour is testable.
fn nearest_step_before(steps: &[Value], shot: &str) -> Option<&Value> {
    steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some(shot)).and_then(|at| steps[..at].iter().rev().find(|s| !only_reads(s)))
}

/// The nearest non-read step before the shot named `shot`, panicking when there is no shot or no preceding
/// non-read step. Thin wrapper over `nearest_step_before`, kept for the green section test.
fn step_before_shot(steps: &[Value], shot: &str) -> Value {
    match nearest_step_before(steps, shot) {
        Some(v) => v.clone(),
        None => panic!("section 09 has no shot named `{shot}`, or nothing before it"),
    }
}

/// Steps that only read state and so do not change what the shot shows.
fn only_reads(step: &Value) -> bool {
    step.get("expect").is_some() || step.get("inspect").is_some() || step.get("run").and_then(Value::as_str) == Some("arch.inspect")
}

#[test]
fn section_09_sees_the_tray_before_its_picture() {
    let step = step_before_shot(&steps(), "tray");
    let target = step.get("see").and_then(Value::as_str);
    assert!(target.is_some_and(|t| t.starts_with("tr")), "the step before the `tray` shot must be a `see` step on the tray (`tr…`), not {step}");
}
