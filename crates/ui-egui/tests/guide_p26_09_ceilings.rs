//! Guide section 09 (ceilings): the `tray` picture is taken from a view that shows the tray. The gable roof hides
//! the tray from the default 3D view, so the section proves the view with a `see` step on the tray (a pick at its
//! projected centre strikes it) directly before the shot. Reads only the section's JSON; the replay itself is
//! `guide_sections`.
use serde_json::Value;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/09-ceilings/section.json");

/// The section's steps; panics when the file is missing or is not a section.
fn steps() -> Vec<Value> {
    let text = std::fs::read_to_string(SECTION).unwrap_or_else(|e| panic!("cannot read {SECTION}: {e}"));
    let section: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{SECTION} is not JSON: {e}"));
    section.get("steps").and_then(Value::as_array).cloned().unwrap_or_else(|| panic!("{SECTION} has no `steps` list"))
}

/// Steps that only read state and so do not change what the shot shows.
fn only_reads(step: &Value) -> bool {
    step.get("expect").is_some() || step.get("inspect").is_some() || step.get("run").and_then(Value::as_str) == Some("arch.inspect")
}

/// The nearest step before the shot named `shot` that does more than read state.
fn step_before_shot(steps: &[Value], shot: &str) -> Value {
    let at = steps
        .iter()
        .position(|s| s.get("shot").and_then(Value::as_str) == Some(shot))
        .unwrap_or_else(|| panic!("section 09 has no shot named `{shot}`"));
    steps[..at].iter().rev().find(|s| !only_reads(s)).cloned().unwrap_or_else(|| panic!("nothing comes before the `{shot}` shot"))
}

#[test]
fn section_09_sees_the_tray_before_its_picture() {
    let step = step_before_shot(&steps(), "tray");
    let target = step.get("see").and_then(Value::as_str);
    assert!(target.is_some_and(|t| t.starts_with("tr")), "the step before the `tray` shot must be a `see` step on the tray (`tr…`), not {step}");
}
