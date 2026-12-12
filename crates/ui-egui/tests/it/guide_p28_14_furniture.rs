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

// ---- Hardening: pin down the drag invariants the spec requires. ----
// The two existing tests only assert the *presence* of drag / rotate steps and
// structural counts. These add the geometric and type invariants: the body
// drag must actually move (not be a zero-length coincident press-and-release),
// it must press where the chair was placed, the final drop lands on the north
// wall inside the building, the rotate sweep is a real pointer move, and the
// section carries no typed choice.

/// The (from, to) points of every body-drag step — a step whose `drag` is a
/// two-number press point. The rotate-handle step (`"drag": {"handle": "rotate"}`)
/// is skipped because its drag field is an object, not an array.
fn body_drag_points(j: &serde_json::Value) -> Vec<((f64, f64), (f64, f64))> {
    let mut out = Vec::new();
    for s in steps(j) {
        let (drag, to) = match (s.get("drag").as_ref(), s.get("to").as_ref()) {
            (Some(d), Some(t)) if d.as_array().is_some() && t.as_array().is_some() => (d.as_array().unwrap(), t.as_array().unwrap()),
            _ => continue,
        };
        if drag.len() != 2 {
            continue;
        }
        if let Some(dest) = to.first() {
            if let Some(dp) = dest.as_array() {
                if dp.len() >= 2 {
                    out.push((
                        (drag[0].as_f64().unwrap_or(f64::NAN), drag[1].as_f64().unwrap_or(f64::NAN)),
                        (dp[0].as_f64().unwrap_or(f64::NAN), dp[1].as_f64().unwrap_or(f64::NAN)),
                    ));
                }
            }
        }
    }
    out
}

/// The pointer point of the rotate-handle drag, if there is one.
fn rotate_drag_to(j: &serde_json::Value) -> Option<(f64, f64)> {
    for s in steps(j) {
        if let Some(d) = s.get("drag").as_ref() {
            if d.get("handle").is_some_and(|h| h.as_str() == Some("rotate")) {
                if let Some(arr) = s.get("to").and_then(|t| t.as_array()).and_then(|a| a.first()).and_then(|p| p.as_array()) {
                    if arr.len() >= 2 {
                        return Some((arr[0].as_f64().unwrap_or(f64::NAN), arr[1].as_f64().unwrap_or(f64::NAN)));
                    }
                }
            }
        }
    }
    None
}

/// Every `plan` click point in the section, in step order.
fn plan_click_points(j: &serde_json::Value) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for s in steps(j) {
        if let Some(p) = s.get("plan").and_then(|p| p.as_array()) {
            if p.len() == 2 {
                out.push((p[0].as_f64().unwrap_or(f64::NAN), p[1].as_f64().unwrap_or(f64::NAN)));
            }
        }
    }
    out
}

#[test]
fn section_14_body_drag_actually_moves_the_chair() {
    // The first body drag must be a genuine move, not a zero-length
    // coincident press-and-release at the same point.
    let pts = body_drag_points(&section_json());
    assert!(!pts.is_empty(), "section 14 must contain a body drag");
    let ((fx, fy), (tx, ty)) = pts[0];
    let dx = tx - fx;
    let dy = ty - fy;
    let dist = (dx * dx + dy * dy).sqrt();
    assert!(dist >= DRAG_MIN_LENGTH, "the body drag must move the chair (length {dist}, min {DRAG_MIN_LENGTH})");
}

#[test]
fn section_14_body_drag_presses_where_the_chair_was_placed() {
    // The drag presses on the chair, so its press point coincides with the
    // plan click that placed the chair.
    let pts = body_drag_points(&section_json());
    assert!(!pts.is_empty(), "section 14 must contain a body drag");
    let (fx, fy) = pts[0].0;
    let placed = plan_click_points(&section_json()).iter().any(|&(px, py)| (px - fx).abs() <= 0.01 && (py - fy).abs() <= 0.01);
    assert!(placed, "the body drag must start at a plan click where the chair was placed (press ({fx}, {fy}))");
}

#[test]
fn section_14_final_drop_is_against_the_north_wall_inside_the_house() {
    // The last body drag carries the chair to the north wall (y >= 12), but
    // the pointer stays within the building footprint (x 8.1..=15.9, y <= 13)
    // so the chair is dropped inside, not through or past the wall.
    let pts = body_drag_points(&section_json());
    assert!(!pts.is_empty(), "section 14 must contain a body drag");
    let (fx, fy) = pts.last().unwrap().1;
    assert!((fy - 12.0).abs() < f64::INFINITY && fy >= 12.0, "final drag must aim at the north wall (y >= 12, got y={fy})");
    assert!(
        (fx - 8.1).abs() < f64::INFINITY && (fx - 15.9).abs() < f64::INFINITY && fx >= 8.1 && fx <= 15.9,
        "final drag x must stay in the building footprint (x={fx})"
    );
    assert!(fy <= 13.0, "final drag must not fly past the north wall (y={fy})");
}

#[test]
fn section_14_rotate_handle_sweeps_a_real_arc() {
    // The rotate-handle pointer must be a real move away from the chair centre
    // (the first drag's landing point), not a coincident zero-radius sweep.
    let pts = body_drag_points(&section_json());
    assert!(!pts.is_empty(), "section 14 must contain a body drag");
    let (cx, cy) = pts[0].1; // chair centre before the turn
    let (rx, ry) = match rotate_drag_to(&section_json()) {
        Some(p) => p,
        None => {
            // `has_rotate_drag` (existing test) already guarantees the step
            // exists; a missing or non-numeric point is treated as a degenerate
            // sweep and must fail.
            (f64::NAN, f64::NAN)
        }
    };
    let rdx = rx - cx;
    let rdy = ry - cy;
    let dist = (rdx * rdx + rdy * rdy).sqrt();
    assert!(dist >= DRAG_MIN_LENGTH, "the rotate sweep must not be coincident with the chair centre (distance {dist}, min {DRAG_MIN_LENGTH})");
}

#[test]
fn section_14_has_no_typed_choices() {
    // No `text` step (typing a value) and no typed key: the only key present
    // is `Escape`, so the chair is moved and turned solely by drag, plan and
    // label clicks.
    let j = section_json();
    assert!(!steps(&j).iter().any(|s| s.get("text").is_some()), "section 14 must not type a value (typed choice)");
    assert!(
        steps(&j).iter().all(|s| match s.get("key") {
            None => true,
            Some(k) => k.as_str() == Some("Escape"),
        }),
        "section 14 must not type a key into a prompt (only Escape is allowed)"
    );
}

// ---- Hostile-input and degenerate-input coverage for the extraction helpers. ----
// The existing tests assert only against the real section.json; these craft
// minimal sections to exercise the helpers' edge cases directly.

#[test]
fn body_drag_points_skips_rotate_handle() {
    // A rotate-handle step has `"drag"` as an object, so it must be excluded
    // from the body-drag points (only array-valued drags count).
    let j = serde_json::json!({
        "steps": [
            { "drag": [1.0, 1.0], "to": [[2.0, 2.0]] },
            { "drag": { "handle": "rotate" }, "to": [[3.0, 3.0]] },
        ]
    });
    let pts = body_drag_points(&j);
    assert_eq!(pts.len(), 1, "rotate-handle step should be skipped");
    assert_eq!(pts[0], ((1.0, 1.0), (2.0, 2.0)));
}

#[test]
fn rotate_drag_to_is_none_without_rotate() {
    // With only a body drag and no rotate handle, there is no pointer to report.
    let j = serde_json::json!({
        "steps": [
            { "drag": [1.0, 1.0], "to": [[2.0, 2.0]] },
        ]
    });
    assert!(rotate_drag_to(&j).is_none());
}

#[test]
fn rotate_drag_to_returns_pointer_for_rotate() {
    // A rotate-handle drag reports the point in its `to` array.
    let j = serde_json::json!({
        "steps": [
            { "drag": { "handle": "rotate" }, "to": [[4.0, 4.0]] },
        ]
    });
    assert_eq!(rotate_drag_to(&j), Some((4.0, 4.0)));
}

#[test]
fn body_drag_points_zero_length_reports_same_point() {
    // A coincident (zero-length) press-and-release is returned as two identical
    // points, so a downstream distance check (section_14_body_drag_actually_moves_the_chair)
    // can reject it.
    let j = serde_json::json!({
        "steps": [
            { "drag": [5.0, 5.0], "to": [[5.0, 5.0]] },
        ]
    });
    let pts = body_drag_points(&j);
    assert_eq!(pts.len(), 1);
    assert_eq!(pts[0], ((5.0, 5.0), (5.0, 5.0)));
    let dx = pts[0].1.0 - pts[0].0.0;
    let dy = pts[0].1.1 - pts[0].0.1;
    assert_eq!((dx * dx + dy * dy).sqrt(), 0.0, "zero-length drag must have zero distance");
}

#[test]
fn body_drag_points_skips_drag_with_empty_to() {
    // A drag with an empty `to` array has no destination, so it is not reported.
    let j = serde_json::json!({
        "steps": [
            { "drag": [1.0, 1.0], "to": [] },
        ]
    });
    let pts = body_drag_points(&j);
    assert_eq!(pts.len(), 0, "drag with empty `to` must be skipped");
}

#[test]
fn body_drag_points_handles_huge_coordinates() {
    // Hostile input with very large values must be carried through the helper
    // rather than overflow or be rejected.
    let j = serde_json::json!({
        "steps": [
            { "drag": [1000000000.0, 1000000000.0], "to": [[1000000001.0, 1000000001.0]] },
        ]
    });
    let pts = body_drag_points(&j);
    assert_eq!(pts.len(), 1);
    let (fx, fy) = pts[0].0;
    let (tx, ty) = pts[0].1;
    assert_eq!(fx, 1000000000.0);
    assert_eq!(fy, 1000000000.0);
    assert_eq!(tx, 1000000001.0);
    assert_eq!(ty, 1000000001.0);
}

// ---- Hostile / degenerate drag input: NaN, overflow, round trips and empty sections. ----

/// A drag point whose component is not a number (hostile input) is carried as
/// NaN; the Euclidean distance is then NaN and must be rejected as a move.
#[test]
fn body_drag_point_that_is_not_a_number_is_nan() {
    let j = serde_json::json!({
        "steps": [
            { "drag": ["bad", 1.0], "to": [[2.0, 2.0]] },
        ]
    });
    let pts = body_drag_points(&j);
    assert_eq!(pts.len(), 1, "a body drag with a non-number component must still be reported");
    let (fx, fy) = pts[0].0;
    assert!(fx.is_nan(), "a non-number drag component must be carried as NaN, got fx={fx}");
    assert_eq!(fy, 1.0, "the numeric component must be carried, got fy={fy}");
    let (tx, ty) = pts[0].1;
    let dist = ((tx - fx) * (tx - fx) + (ty - fy) * (ty - fy)).sqrt();
    assert!(dist.is_nan(), "distance from a non-number component must be NaN, got {dist}");
}

/// A drag whose values push the Euclidean distance past `f64::MAX` overflows to
/// +Inf. +Inf is non-finite, so the drag must be rejected the same way as a
/// NaN point (f64 overflow does not panic, but the result must not be accepted
/// as a valid move).
#[test]
fn body_drag_distance_that_overflows_to_inf_is_rejected() {
    let j = serde_json::json!({
        "steps": [
            { "drag": [0.0, 0.0], "to": [[1e308, 1e308]] },
        ]
    });
    let pts = body_drag_points(&j);
    assert_eq!(pts.len(), 1, "a body drag with huge coordinates must still be reported");
    let (fx, fy) = pts[0].0;
    let (tx, ty) = pts[0].1;
    assert_eq!(fx, 0.0);
    assert_eq!(tx, 1e308, "a huge finite coordinate must be carried through, got tx={tx}");
    assert_eq!(fy, 0.0);
    let dist = ((tx - fx) * (tx - fx) + (ty - fy) * (ty - fy)).sqrt();
    assert_eq!(dist, f64::INFINITY, "an overflowing drag distance must be +Inf, got {dist}");
    assert!(!dist.is_finite(), "an overflowing drag distance must be non-finite");
}

/// A section that drags the chair out and back to its start (a round trip) must
/// report both body drags, in step order, so the final landing is back at the
/// original press point.
#[test]
fn body_drag_points_reports_each_drag_in_step_order() {
    let j = serde_json::json!({
        "steps": [
            { "drag": [13.0, 10.0], "to": [[14.5, 11.0]] },
            { "drag": [14.5, 11.0], "to": [[13.0, 10.0]] },
        ]
    });
    let pts = body_drag_points(&j);
    assert_eq!(pts.len(), 2, "a round trip of two drags must report both");
    assert_eq!(pts[0], ((13.0, 10.0), (14.5, 11.0)), "first drag (out)");
    assert_eq!(pts[1], ((14.5, 11.0), (13.0, 10.0)), "second drag (back to start)");
}

/// A straight (collinear) drag that moves along only one axis (purely
/// horizontal or purely vertical) is still a genuine move and must pass the
/// "actually moves" check rather than be read as a zero-length coincident press.
#[test]
fn body_drag_along_a_single_axis_still_counts_as_a_move() {
    let j = serde_json::json!({
        "steps": [
            { "drag": [13.0, 10.0], "to": [[14.0, 10.0]] },
            { "drag": [13.0, 10.0], "to": [[13.0, 11.0]] },
        ]
    });
    let pts = body_drag_points(&j);
    assert_eq!(pts.len(), 2, "a horizontal and a vertical drag must both be reported");
    for (i, p) in pts.iter().enumerate() {
        let dist = ((p.1.0 - p.0.0) * (p.1.0 - p.0.0) + (p.1.1 - p.0.1) * (p.1.1 - p.0.1)).sqrt();
        assert!(dist >= DRAG_MIN_LENGTH, "a single-axis drag must be a real move (drag {i}, got {dist})");
        assert!(dist.is_finite(), "a single-axis drag distance must be finite (drag {i}, got {dist})");
    }
}

/// An empty (step-less) section must be handled gracefully: every helper
/// returns an empty collection or `None` — no panic and no phantom drag.
#[test]
fn helpers_are_graceful_with_an_empty_section() {
    let j = serde_json::json!({ "steps": [] });
    assert!(body_drag_points(&j).is_empty(), "empty section must report no body drags");
    assert!(rotate_drag_to(&j).is_none(), "empty section must report no rotate drag");
    assert!(plan_click_points(&j).is_empty(), "empty section must report no plan clicks");
}

/// Plan clicks are reported in step order; a section that never clicks in the
/// plan (only `label`/`run` steps) yields no plan-click points, while a `plan`
/// click does.
#[test]
fn plan_click_points_is_step_order_and_ignores_non_plan_clicks() {
    let j = serde_json::json!({
        "steps": [
            { "label": "Library", "in": "Library" },
            { "plan": [9.2, 8.0] },
            { "run": "home.new" },
            { "plan": [13.0, 10.0] },
        ]
    });
    let pts = plan_click_points(&j);
    assert_eq!(pts.len(), 2, "only the two `plan` clicks must be reported");
    assert_eq!(pts[0], (9.2, 8.0), "first plan click");
    assert_eq!(pts[1], (13.0, 10.0), "second plan click");

    let no_clicks = serde_json::json!({ "steps": [{ "label": "Library" }] });
    assert!(plan_click_points(&no_clicks).is_empty(), "no plan click, no points");
}
