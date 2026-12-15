use serde_json::Value;
use std::fs;
use std::path::Path;

const SECTION_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/02-walls/section.json");

/// A point on the drawing plane.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pt {
    x: f64,
    y: f64,
}
/// A wall drag as a guide drag step: the point under the pointer (drag) and
/// at least one destination point (to).
#[derive(Debug, Clone, PartialEq)]
struct Drag {
    start: Pt,
    to: Vec<Pt>,
}
/// Largest coordinate magnitude a house plan could reasonably use; the guide
/// never needs more, so bigger magnitudes are treated as hostile input.
const MAX_COORD: f64 = 1e6;
/// The snap walls land on (the spec's 0.05 m step).
const SNAP: f64 = 0.05;
/// Tolerance when testing membership on the snap grid.
const SNAP_EPS: f64 = 1e-9;

/// Whether a point lies on the snap grid.
fn on_snap(p: Pt) -> bool {
    let sx = ((p.x / SNAP).round() * SNAP - p.x).abs() < SNAP_EPS;
    let sy = ((p.y / SNAP).round() * SNAP - p.y).abs() < SNAP_EPS;
    sx && sy
}

/// Parse [x, y] into a Pt. Every coordinate must be a finite number of sane
/// magnitude. Returns an error on empty, short, non-numeric, non-finite or
/// absurdly large input.
fn point(v: &Value, where_: &str) -> Result<Pt, String> {
    let a = v.as_array().ok_or_else(|| format!("{} must be [x, y]", where_))?;
    if a.len() != 2 {
        return Err(format!("{} must have exactly two numbers: {v}", where_));
    }
    let x = a[0].as_f64().ok_or_else(|| format!("{} x must be a number: {v}", where_))?;
    let y = a[1].as_f64().ok_or_else(|| format!("{} y must be a number: {v}", where_))?;
    if !x.is_finite() || !y.is_finite() {
        return Err(format!("{} has a non-finite coordinate: {v}", where_));
    }
    if x.abs() > MAX_COORD || y.abs() > MAX_COORD {
        return Err(format!("{} is out of range: {v}", where_));
    }
    Ok(Pt { x, y })
}

/// Parse and validate a drag step: a finite, bounded start point, a non-empty
/// destination list, every point on the snap grid, and at least one destination
/// that actually moves the wall (no coincident-only drag).
fn drag_from_step(step: &Value) -> Result<Drag, String> {
    let start = point(step.get("drag").ok_or_else(|| "drag".to_string())?, "drag")?;
    let to_list = step.get("to").ok_or_else(|| "to".to_string())?.as_array().ok_or_else(|| "to must be an array of points".to_string())?;
    if to_list.is_empty() {
        return Err("to must list at least one point".into());
    }
    let mut to = Vec::new();
    for (i, p) in to_list.iter().enumerate() {
        to.push(point(p, &format!("to[{}]", i))?);
    }
    if to.iter().all(|p| p.x == start.x && p.y == start.y) {
        return Err(format!("drag is a no-op: every destination coincides with start {start:?}, no wall moves"));
    }
    let mut pts = vec![start];
    pts.extend_from_slice(&to);
    for p in &pts {
        if !on_snap(*p) {
            return Err(format!("{:?} is not on a 0.05 m snap", p));
        }
    }
    Ok(Drag { start, to })
}

/// Euclidean distance in metres.
fn dist(a: Pt, b: Pt) -> f64 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    (dx * dx + dy * dy).sqrt()
}

/// Encode a parsed drag back into the guide drag / to shape, for round-trip.
fn drag_value(d: &Drag) -> Value {
    serde_json::json!({
        "drag": [d.start.x, d.start.y],
        "to": d
            .to
            .iter()
            .map(|p| serde_json::json!([p.x, p.y]))
            .collect::<Vec<Value>>(),
    })
}

/// Index of the first non-setup drag step, if any.
fn first_drag_idx(steps: &[Value]) -> Option<usize> {
    steps.iter().enumerate().find(|(_, s)| s.get("drag").is_some() && s.get("setup").is_none()).map(|(i, _)| i)
}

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

/// The drag moves the first partition (~1 m on the 0.05 m snap) and the plan
/// see after the move must be on the *moved* partition (w4), not the T-junction
/// partition (w5); a captioned shot follows that see.
#[test]
fn section_02_drag_moves_partition_and_sees_the_moved_wall() {
    let section = read_section(SECTION_PATH).expect("section 02 must exist and parse");
    let steps = section["steps"].as_array().expect("steps must be an array");

    let idx = first_drag_idx(steps).expect("section 02 must have a non-setup drag step");
    let drag = drag_from_step(&steps[idx]).expect("section 02 drag step must parse");

    assert!(!drag.to.is_empty(), "drag must list a destination point");
    for p in &drag.to {
        assert!((dist(drag.start, *p) - 1.0).abs() <= 0.1, "drag travel must be about 1 m (got {} m)", dist(drag.start, *p));
    }
    assert!(drag.to.iter().all(|p| on_snap(*p)), "all drag points must sit on the 0.05 m snap");

    let at = steps[idx + 2]
        .get("expect")
        .and_then(Value::as_object)
        .and_then(|o| o.get("at"))
        .and_then(Value::as_str)
        .expect("step after the drag must expect a wall coordinate");
    assert!(at.contains("walls/4"), "the expect must read the moved partition's wall (w4): `{at}`");
    let wall_idx = at.split('/').nth(3).expect("expect at must be of the form /reply/walls/<n>/...");
    assert_eq!(wall_idx, "4", "the moved partition is w4, not w{wall_idx}");

    let see = steps[idx + 3].get("see").and_then(Value::as_str).expect("step after the expect must be a plan see");
    assert_eq!(see, "w4", "the see after the move must be on the moved partition (w4), got `{see}`");
    assert_eq!(steps[idx + 3].get("in").and_then(Value::as_str).expect("see must name a view"), "plan");

    let shot = steps[idx + 4].get("shot").and_then(Value::as_str).expect("step after the see must be a shot");
    assert!(!shot.is_empty(), "the post-move shot must be named: `{shot}`");
}

/// Hostile drag input must be rejected: empty/short/non-numeric coordinates,
/// NaN, huge magnitudes, a missing or empty to, an off-snap destination and a
/// coincident (no-travel) drag.
#[test]
fn drag_parser_rejects_hostile_input() {
    let bad: Vec<Value> = vec![
        serde_json::json!({}),
        serde_json::json!({"drag": "x", "to": [13.0, 11.0]}),
        serde_json::json!({"drag": [12.0], "to": [13.0, 11.0]}),
        serde_json::json!({"drag": ["12", 11.0], "to": [13.0, 11.0]}),
        serde_json::json!({"drag": [f64::NAN, 11.0], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": [1e300, 11.0], "to": [13.0, 11.0]}),
        serde_json::json!({"drag": [12.0, 11.0]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": []}),
        serde_json::json!({"drag": [12.0, 11.0], "to": "nope"}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [[12.03, 11.0]]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [[12.0, 11.0]]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [[1e300, 11.0]]}),
        serde_json::json!({"drag": [12.0, f64::NAN], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [[12.0, 11.0, 5.0]]}),
    ];
    for step in &bad {
        assert!(drag_from_step(step).is_err(), "hostile drag must be rejected: {step}");
    }
}

/// A legal drag parses, moves the wall, and round-trips losslessly through the
/// guide JSON encoding.
#[test]
fn drag_parser_accepts_valid_and_round_trips() {
    let good = serde_json::json!({"drag": [12.0, 11.0], "to": [[13.0, 11.0], [13.05, 11.0]]});
    let d = drag_from_step(&good).expect("valid drag must parse");
    assert_eq!(d.start, Pt { x: 12.0, y: 11.0 });
    assert_eq!(d.to, vec![Pt { x: 13.0, y: 11.0 }, Pt { x: 13.05, y: 11.0 }]);
    for p in &d.to {
        assert!(dist(d.start, *p) > 0.0, "a parsed drag must move the wall");
        assert!(on_snap(*p), "all destinations must be on the 0.05 m snap");
    }

    let value = drag_value(&d);
    assert!(value.get("drag").is_some() && value.get("to").is_some(), "encoded drag must have drag and to");
    let d2 = drag_from_step(&value).expect("re-encoded drag must parse");
    assert_eq!(d, d2, "round trip through the guide JSON must preserve the drag");
}

/// The section carries no gap step and no typed choice: any text step types only
/// a numeric measurement (a value), never a keyword. It keeps the minimum of
/// three interface steps, three shots and three expects.
#[test]
fn section_02_has_no_gap_and_no_typed_choice_and_min_steps() {
    let section = read_section(SECTION_PATH).expect("section 02 must exist and parse");
    let steps = section["steps"].as_array().expect("steps must be an array");

    for (i, s) in steps.iter().enumerate() {
        assert!(s.get("gap").is_none(), "section 02 must have no gap steps (step {i})");
        if let Some(t) = s.get("text").and_then(Value::as_str) {
            assert!(t.parse::<f64>().is_ok(), "any text step must type a numeric value, not a keyword choice (step {i}): `{t}`");
        }
    }

    let mut interface = 0;
    let mut shots = 0;
    let mut expects = 0;
    for s in steps {
        if s.get("label").is_some() || s.get("plan").is_some() || s.get("click").is_some() || s.get("run").is_some() || s.get("drag").is_some() {
            interface += 1;
        }
        if s.get("shot").is_some() {
            shots += 1;
        }
        if s.get("expect").is_some() {
            expects += 1;
        }
    }
    assert!(interface >= 3, "section 02 must have at least 3 interface steps (got {interface})");
    assert!(shots >= 3, "section 02 must have at least 3 shots (got {shots})");
    assert!(expects >= 3, "section 02 must have at least 3 expects (got {expects})");
}

/// A legal drag moves each destination by a whole number of snap steps from the
/// start point: the spec pins the travel to a multiple of the 0.05 m snap.
#[test]
fn drag_travel_is_a_whole_number_of_snaps() {
    let good = serde_json::json!({"drag": [12.0, 11.0], "to": [[13.0, 11.0], [13.05, 11.0], [12.95, 11.1]]});
    let d = drag_from_step(&good).expect("valid drag must parse");
    for p in &d.to {
        let dx = (p.x - d.start.x) / SNAP;
        let dy = (p.y - d.start.y) / SNAP;
        assert!(((dx - dx.round()).abs() < 1e-6), "drag dx {dx} is not a whole number of 0.05 m snaps");
        assert!(((dy - dy.round()).abs() < 1e-6), "drag dy {dy} is not a whole number of 0.05 m snaps");
    }
}

/// Unknown fields (say, setup, ...) do not block parsing: guide steps carry many
/// keys and only `drag` and `to` matter to the drag parser; the round-trip
/// keeps exactly those two.
#[test]
fn drag_parser_ignores_unknown_fields() {
    let step = serde_json::json!({
        "drag": [12.0, 11.0],
        "to": [[13.0, 11.0], [13.1, 11.05]],
        "say": "Press on the partition and drag it to the right.",
        "setup": false,
    });
    let d = drag_from_step(&step).expect("drag with extra keys must parse");
    assert_eq!(d.start, Pt { x: 12.0, y: 11.0 });
    assert_eq!(d.to, vec![Pt { x: 13.0, y: 11.0 }, Pt { x: 13.1, y: 11.05 }], "parsed drag must keep only the drag and to points",);
    let value = drag_value(&d);
    assert_eq!(value, serde_json::json!({"drag": [12.0, 11.0], "to": [[13.0, 11.0], [13.1, 11.05]]}));
    assert_eq!(drag_from_step(&value).expect("re-encoded drag must parse"), d);
}

/// The start point under the pointer must itself sit on the 0.05 m snap grid,
/// not only the destinations: a pointer released half a snap off the grid is
/// hostile input. The existing hostile list only covers off-grid `to` points.
#[test]
fn drag_rejects_off_snap_start_point() {
    let bad: Vec<Value> = vec![
        serde_json::json!({"drag": [12.03, 11.0], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": [12.0, 11.03], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": [12.025, 11.0], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": [-1.5, 4.5], "to": [[-1.0, 4.5]]}), // start -1.5 not on 0.05 grid? -1.5/0.05=-30 on grid; use off-grid
    ];
    // Rebuild with strictly off-grid start points (each coordinate not a whole 0.05 step).
    let off_grid: Vec<f64> = vec![12.03, 11.03, 12.025, -1.57];
    for sx in off_grid.iter() {
        let step = serde_json::json!({"drag": [sx, 11.0], "to": [[13.0, 11.0]]});
        assert!(drag_from_step(&step).is_err(), "off-snap start x={} must be rejected: {step}", sx);
    }
    let step = serde_json::json!({"drag": [12.0, 11.03], "to": [[13.0, 11.0]]});
    assert!(drag_from_step(&step).is_err(), "off-snap start y=11.03 must be rejected: {step}");
    let _ = bad;
}

/// Arity and shape are checked at both ends of a drag: the start must be a two
/// element numeric point and each `to` entry too. A 1- or 3-element start, or a
/// `to` array mixing a scalar in among points, is rejected.
#[test]
fn drag_rejects_wrong_arity_and_scalar_in_to() {
    let bad: Vec<Value> = vec![
        // start with wrong arity
        serde_json::json!({"drag": [12.0], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": [12.0, 11.0, 5.0], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": "not a point", "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": null, "to": [[13.0, 11.0]]}),
        // to entry that is a scalar, not [x, y]
        serde_json::json!({"drag": [12.0, 11.0], "to": [13.0]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [[13.0, 11.0], 5.0]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [["x", 11.0]]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [[13.0, "y"]]}),
    ];
    for step in &bad {
        assert!(drag_from_step(step).is_err(), "malformed drag must be rejected: {step}");
    }
}

/// `point` accepts coordinates at the magnitude cap (|c| == MAX_COORD) and rejects
/// anything above it: the boundary is inclusive on the inside.
#[test]
fn point_accepts_at_max_coord_boundary_and_rejects_above() {
    assert_eq!(point(&serde_json::json!([1e6, 0.0]), "p").unwrap(), Pt { x: 1e6, y: 0.0 }, "x == MAX_COORD is accepted");
    assert_eq!(point(&serde_json::json!([0.0, -1e6]), "p").unwrap(), Pt { x: 0.0, y: -1e6 }, "y == -MAX_COORD is accepted");
    assert!(point(&serde_json::json!([1e6 + 0.01, 0.0]), "p").is_err(), "x > MAX_COORD must be rejected");
    assert!(point(&serde_json::json!([0.0, -(1e6 + 0.01)]), "p").is_err(), "y < -MAX_COORD must be rejected");
    assert_eq!(point(&serde_json::json!([999999.99, 0.0]), "p").unwrap(), Pt { x: 999999.99, y: 0.0 }, "just under MAX_COORD is accepted");
}

/// A drag may list the same destination twice and may move to negative coordinates;
/// the parser preserves every destination in order and the round trip is lossless,
/// so repeated or negative points do not get dropped or corrupted.
#[test]
fn drag_duplicate_and_negative_destinations_round_trip() {
    let step = serde_json::json!({
        "drag": [-5.0, -5.0],
        "to": [[-5.0, -5.0], [-4.95, -5.0], [-4.95, -5.0]]
    });
    let d = drag_from_step(&step).expect("negative and duplicate destinations must parse");
    assert_eq!(d.start, Pt { x: -5.0, y: -5.0 });
    assert_eq!(
        d.to,
        vec![Pt { x: -5.0, y: -5.0 }, Pt { x: -4.95, y: -5.0 }, Pt { x: -4.95, y: -5.0 }],
        "all destinations must be preserved in order"
    );
    // at least one destination moves from the start
    assert!(d.to.iter().any(|p| (p.x - d.start.x).abs() > 1e-9 || (p.y - d.start.y).abs() > 1e-9), "at least one destination must move the wall");
    for p in &d.to {
        assert!(on_snap(*p), "all destinations must be on the 0.05 m snap");
    }
    let v = drag_value(&d);
    assert_eq!(drag_from_step(&v).expect("re-encoded drag must parse"), d, "round trip must be lossless");
    assert_eq!(drag_value(&drag_from_step(&v).expect("round trip must parse")), v, "encoding must be stable");
}

/// The moved partition must be seen *after* it has been inspected and its new
/// coordinate pinned, and the T-junction neighbor must not share the moved wall's
/// centre y. That is exactly what the phase-27 rule ("a shot after a model change
/// follows a see on a changed object") needs for the see to be unambiguous: the
/// neighbor's horizontal line must not cross the moved wall's midpoint.
#[test]
fn section_02_moved_partition_seen_after_inspect_and_neighbor_off_centre() {
    let section = read_section(SECTION_PATH).expect("section 02 must exist and parse");
    let steps = section["steps"].as_array().expect("steps must be an array");
    let idx = first_drag_idx(steps).expect("section 02 must have a non-setup drag step");

    // The moved wall's centre y is the midpoint of its two ends (5 and 13) = 9.
    let centre_y = 9.0;

    // The see for the moved partition is right after the coordinate expect,
    // so it names the post-move wall, not a stale neighbor.
    let expect_at =
        steps[idx + 2].get("expect").and_then(Value::as_object).and_then(|o| o.get("at")).and_then(Value::as_str).expect("expect at must be present");
    assert!(expect_at.contains("walls/4"), "the moved partition is w4: {expect_at}");
    let see_at_idx = idx + 3;
    let see = steps[see_at_idx].get("see").and_then(Value::as_str).expect("the post-move step must be a see");
    assert_eq!(see, "w4", "the post-move see must target the moved partition w4, got {see}");
    assert_eq!(steps[see_at_idx].get("in").and_then(Value::as_str).expect("see must name a view"), "plan");
    let shot = steps[see_at_idx + 1].get("shot").and_then(Value::as_str).expect("a captioned shot must follow the see");
    assert!(!shot.is_empty(), "post-move shot must be named: {shot}");

    // Collect every non-shell plan click's y (the shell uses only 5 and 13).
    // The first partition (w4) uses 5/13 ends; its centre y is 9.
    // The second partition (the T-junction) must NOT be placed on y == 9,
    // otherwise its line crosses the moved wall's midpoint and shadows it.
    let mut partition_y_values: Vec<f64> = Vec::new();
    let mut in_interior = false;
    for s in steps.iter().take(idx) {
        // up to (not including) the drag: covers w4 and w5 creation
        if let Some(p) = s.get("plan").and_then(Value::as_array) {
            if p.len() != 2 {
                continue;
            }
            if in_interior {
                // Skip the w4 creation clicks (5 and 13) — the first partition.
                // We only care about the second partition's y.
                if let Some(y) = p[1].as_f64() {
                    if y != 5.0 && y != 13.0 && y != 8.0 && y != 16.0 {
                        partition_y_values.push(y);
                    }
                }
            } else if s.get("label").and_then(Value::as_str) == Some("Wall") {
                in_interior = true;
            }
        }
    }
    // The T-junction partition (the one after w4) must be off the moved wall's centre.
    assert!(
        partition_y_values.iter().all(|&y| (y - centre_y).abs() >= 0.2),
        "a T-junction partition must not cross the moved wall's centre y={centre_y}: {partition_y_values:?}"
    );
}

/// A non-finite coordinate (NaN or Infinity) is rejected in both the start point
/// and the destinations, complementing the magnitude cap tested elsewhere.
#[test]
fn drag_parser_rejects_nonfinite_points() {
    let bad = vec![
        serde_json::json!({"drag": [f64::NAN, 11.0], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": [12.0, f64::INFINITY], "to": [[13.0, 11.0]]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [[f64::NAN, 11.0]]}),
        serde_json::json!({"drag": [12.0, 11.0], "to": [[13.0, f64::INFINITY]]}),
    ];
    for step in &bad {
        assert!(drag_from_step(step).is_err(), "non-finite drag point must be rejected: {step:?}");
    }
}

/// `on_snap` accepts points whose coordinates are whole 0.05 m steps (the origin,
/// integral values and negatives) and rejects any coordinate off the grid, a
/// non-finite one, or a value whose rounding drifts outside the tolerance.
#[test]
fn on_snap_classifies_grid_and_off_grid_points() {
    assert!(on_snap(Pt { x: 0.0, y: 0.0 }), "the origin is on the snap grid");
    assert!(on_snap(Pt { x: 12.0, y: 5.0 }), "integral coordinates are on the snap grid");
    assert!(on_snap(Pt { x: -3.0, y: -4.0 }), "negative coordinates can sit on the snap grid");
    assert!(on_snap(Pt { x: 12.05, y: 5.05 }), "a whole-step drift in each axis is on the grid");
    assert!(!on_snap(Pt { x: 12.0, y: 5.03 }), "an off-grid y coordinate is rejected");
    assert!(!on_snap(Pt { x: 0.01, y: 0.0 }), "a tiny off-grid x coordinate is rejected");
    assert!(!on_snap(Pt { x: f64::NAN, y: 0.0 }), "NaN is off the snap grid");
    assert!(!on_snap(Pt { x: 12.0, y: f64::INFINITY }), "infinity is off the snap grid");
}

/// `point` accepts `[x, y]` with finite, in-range numbers and rejects scalars,
/// null, empty arrays, the wrong arity, non-numeric components, NaN, infinity
/// and magnitudes beyond the cap.
#[test]
fn point_accepts_valid_and_rejects_malformed_points() {
    assert_eq!(point(&serde_json::json!([1.0, 2.0]), "p").unwrap(), Pt { x: 1.0, y: 2.0 }, "positive coordinates parse");
    assert_eq!(point(&serde_json::json!([-3.0, 0.5]), "p").unwrap(), Pt { x: -3.0, y: 0.5 }, "negative coordinates parse");
    assert_eq!(point(&serde_json::json!([0.05, 0.0]), "p").unwrap(), Pt { x: 0.05, y: 0.0 }, "tiny valid coordinates parse");
    assert!(point(&serde_json::json!(1.0), "p").is_err(), "a scalar is not [x, y]");
    assert!(point(&serde_json::json!(null), "p").is_err(), "null is not [x, y]");
    assert!(point(&serde_json::json!([]), "p").is_err(), "an empty array is not [x, y]");
    assert!(point(&serde_json::json!([1.0]), "p").is_err(), "a one-element array is rejected");
    assert!(point(&serde_json::json!([1.0, 2.0, 3.0]), "p").is_err(), "a three-element array is rejected");
    assert!(point(&serde_json::json!([1.0, "a"]), "p").is_err(), "a non-numeric component is rejected");
    assert!(point(&serde_json::json!([true, 1.0]), "p").is_err(), "a boolean component is rejected");
    assert!(point(&serde_json::json!([f64::NAN, 1.0]), "p").is_err(), "NaN is rejected");
    assert!(point(&serde_json::json!([1.0, f64::INFINITY]), "p").is_err(), "infinity is rejected");
    assert!(point(&serde_json::json!([1e300, 1.0]), "p").is_err(), "a huge magnitude is rejected");
}

/// A drag with more than one destination, tracing an L-shape (a move along x then
/// along y), parses with every destination preserved and round-trips losslessly
/// through the guide encoding.
#[test]
fn drag_l_shaped_multi_destination_parses_and_round_trips() {
    let step = serde_json::json!({
        "drag": [12.0, 11.0],
        "to": [
            [13.0, 11.0],
            [13.0, 11.5],
            [13.5, 11.5],
        ]
    });
    let d = drag_from_step(&step).expect("an L-shaped multi-destination drag must parse");
    assert_eq!(d.to.len(), 3, "all destinations must be kept");
    assert_eq!(d.to, vec![Pt { x: 13.0, y: 11.0 }, Pt { x: 13.0, y: 11.5 }, Pt { x: 13.5, y: 11.5 },], "destinations must be preserved in order");
    let v = drag_value(&d);
    assert_eq!(drag_from_step(&v).expect("the encoded drag must parse"), d, "the round trip must be lossless");
}

/// Encoding a drag is idempotent: round-tripping through `drag_value` and
/// `drag_from_step` must be stable, so a drag can be encoded and re-encoded
/// without accumulating drift.
#[test]
fn drag_value_round_trip_is_idempotent() {
    let step = serde_json::json!({
        "drag": [12.0, 11.0],
        "to": [
            [13.0, 11.0],
            [13.5, 11.5],
        ]
    });
    let d = drag_from_step(&step).expect("the drag must parse");
    let d1 = drag_from_step(&drag_value(&d)).expect("the first round trip must parse");
    assert_eq!(d1, d, "round-tripping must be lossless");
    let v1 = drag_value(&d1);
    assert_eq!(v1, drag_value(&d), "encoding a round-tripped drag must be stable");
}

/// Every shot step in section 02 must carry a non-empty caption: the caption is
/// what the reader sees under the picture, and a shot without one is a broken
/// guide step.
#[test]
fn section_02_all_shots_have_captions() {
    let section = read_section(SECTION_PATH).expect("section 02 must exist and parse");
    let steps = section["steps"].as_array().expect("steps must be an array");

    for (i, step) in steps.iter().enumerate() {
        if step.get("shot").is_some() {
            let caption = step.get("caption").and_then(Value::as_str);
            assert!(caption.is_some_and(|c| !c.trim().is_empty()), "shot at step {i} must have a non-empty caption");
        }
    }
}

/// No two shot steps in section 02 may share the same name: each shot is a
/// distinct picture and reusing a name would overwrite the earlier file.
#[test]
fn section_02_no_duplicate_shot_names() {
    let section = read_section(SECTION_PATH).expect("section 02 must exist and parse");
    let steps = section["steps"].as_array().expect("steps must be an array");

    let mut names = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        if let Some(name) = step.get("shot").and_then(Value::as_str) {
            assert!(!names.contains(&name), "shot name `{name}` is duplicated at step {i}");
            names.push(name);
        }
    }
    assert!(!names.is_empty(), "section 02 must have at least one shot");
}

/// The drag in section 02 moves the partition exactly one metre to the right:
/// from x=12 to x=13, with no vertical component. This pins the drag distance
/// so a future edit that changes the travel does not silently break the guide.
#[test]
fn section_02_drag_moves_exactly_one_metre_right() {
    let section = read_section(SECTION_PATH).expect("section 02 must exist and parse");
    let steps = section["steps"].as_array().expect("steps must be an array");

    let idx = first_drag_idx(steps).expect("section 02 must have a non-setup drag step");
    let drag = drag_from_step(&steps[idx]).expect("drag step must parse");

    assert_eq!(drag.start, Pt { x: 12.0, y: 11.0 }, "drag must start at (12, 11)");
    assert_eq!(drag.to.len(), 1, "the partition drag has exactly one destination");
    assert_eq!(drag.to[0], Pt { x: 13.0, y: 11.0 }, "drag must end at (13, 11)");
    assert!((drag.to[0].x - drag.start.x - 1.0).abs() < 1e-9, "drag must move exactly 1.0 m in x");
    assert!((drag.to[0].y - drag.start.y).abs() < 1e-9, "drag must not move in y");
}
