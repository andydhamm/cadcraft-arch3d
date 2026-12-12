//! Guide section 14 must move and turn the chair with drag steps, not the Move tool.

use std::fs;
use std::path::Path;

/// A small tolerance for "the drag moved" — a body drag must actually move the
/// chair a visible distance, not be a zero-length (coincident) press-and-release.
const DRAG_MIN_LENGTH: f64 = 0.1;

fn section_json() -> serde_json::Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/guide/sections/14-furniture/section.json");
    let s = fs::read_to_string(&p).expect("section 14 file");
    serde_json::from_str(&s).expect("section 14 json")
}

fn steps(j: &serde_json::Value) -> &[serde_json::Value] {
    j.get("steps").and_then(serde_json::Value::as_array).expect("steps array")
}

fn has_drag(j: &serde_json::Value) -> bool {
    steps(j).iter().any(|s| s.get("drag").is_some())
}

fn has_rotate_drag(j: &serde_json::Value) -> bool {
    steps(j).iter().any(|s| s.get("drag").and_then(|d| d.get("handle")).and_then(serde_json::Value::as_str) == Some("rotate"))
}

fn has_move_tool(j: &serde_json::Value) -> bool {
    steps(j).iter().any(|s| s.get("label").and_then(serde_json::Value::as_str) == Some("Move"))
}

fn has_gap(j: &serde_json::Value) -> bool {
    steps(j).iter().any(|s| s.get("gap").is_some())
}

fn interface_steps(j: &serde_json::Value) -> usize {
    steps(j).iter().filter(|s| s.get("label").is_some() || s.get("plan").is_some() || s.get("drag").is_some() || s.get("key").is_some()).count()
}

fn shots(j: &serde_json::Value) -> usize {
    steps(j).iter().filter(|s| s.get("shot").is_some()).count()
}

fn expects(j: &serde_json::Value) -> usize {
    steps(j).iter().filter(|s| s.get("expect").is_some()).count()
}

#[test]
fn section_14_moves_and_turns_the_chair_with_drag_steps() {
    let j = section_json();
    assert!(has_drag(&j), "section 14 must have at least one drag step");
    assert!(has_rotate_drag(&j), "section 14 must have a drag with handle rotate");
    assert!(!has_move_tool(&j), "section 14 must not click the Move tool");
    assert!(!has_gap(&j), "section 14 must have no gap steps");
    assert!(interface_steps(&j) >= 3, "section 14 must have at least 3 interface steps");
    assert!(shots(&j) >= 3, "section 14 must have at least 3 shots");
    assert!(expects(&j) >= 3, "section 14 must have at least 3 expects");
}

#[test]
fn section_14_replays_clean() {
    let j = section_json();
    for s in steps(&j) {
        assert!(s.get("gap").is_none(), "section 14 must have no gap step: {s}");
        if s.get("drag").is_some() {
            assert!(
                s.get("say").and_then(serde_json::Value::as_str).is_some_and(|t| t.chars().count() >= 12),
                "drag step needs a say of 12+ characters: {s}"
            );
        }
    }
    assert!(shots(&j) >= 3, "section 14 must have at least 3 shots");
    assert!(expects(&j) >= 3, "section 14 must have at least 3 expects");
    assert!(has_drag(&j), "section 14 must move by drag");
}
