//! The UI driver's `drag` and `release` steps: a press, a path of moves and a release in the
//! Drafting workspace, with the button optionally held between steps.

#[path = "../support/ui_runner.rs"]
mod ui_runner;

use serde_json::{Value, json};

/// Steps that leave a drawing with one line from (3, 5) to (7, 5) in a 10 unit high view.
fn setup() -> Vec<Value> {
    vec![
        json!({"run": "workspace", "params": {"name": "Drafting"}}),
        json!({"run": "line", "params": {"points": [[3, 5], [7, 5]]}}),
        json!({"run": "view.set", "params": {"center": [5, 5], "height": 10}}),
        json!({"inspect": true}),
    ]
}

/// Replays `steps`; the results of all steps.
fn replay(steps: Vec<Value>) -> Result<Vec<Value>, String> {
    let result = ui_runner::run_script(&json!({"launch": "drawing", "steps": steps}), None)?;
    result["steps"].as_array().cloned().ok_or_else(|| "no steps in the result".to_owned())
}

/// The window point of the drawing point (x, y) as the setup's inspect (the last of `setup`) shows it.
fn window_point(seen: &Value, x: f64, y: f64) -> Result<[f64; 2], String> {
    let n = |v: &Value| v.as_f64().ok_or_else(|| format!("not a number in {seen}"));
    let rect = &seen["reply"]["canvasRect"];
    let (rx, ry, rw, rh) = (n(&rect[0])?, n(&rect[1])?, n(&rect[2])?, n(&rect[3])?);
    let scale = rh / n(&seen["reply"]["view"]["height"])?;
    let (cx, cy) = (n(&seen["reply"]["view"]["center"][0])?, n(&seen["reply"]["view"]["center"][1])?);
    Ok([rx + rw / 2.0 + (x - cx) * scale, ry + rh / 2.0 - (y - cy) * scale])
}

fn selected(result: &Value) -> usize {
    result["reply"]["session"]["selection"].as_array().map_or(0, Vec::len)
}

/// The corner points of a window around the line, from the setup's inspect.
fn corners() -> Result<([f64; 2], [f64; 2]), String> {
    let seen = replay(setup())?;
    let seen = seen.last().ok_or("no inspect")?;
    Ok((window_point(seen, 1.0, 8.0)?, window_point(seen, 9.0, 2.0)?))
}

#[test]
fn drag_step_presses_moves_and_releases() -> Result<(), String> {
    let (from, to) = corners()?;
    let mut steps = setup();
    steps.push(json!({"drag": from, "screen": true, "to": [to]}));
    steps.push(json!({"inspect": true}));
    let results = replay(steps)?;
    let n = setup().len();
    assert_eq!(selected(&results[n - 1]), 0, "nothing is selected before the drag");
    let drag = &results[n];
    assert_eq!(drag["ok"], true, "{drag}");
    assert_eq!(drag["reply"]["from"], json!([from[0] as f32, from[1] as f32]));
    assert_eq!(drag["reply"]["to"], json!([to[0] as f32, to[1] as f32]));
    assert_eq!(selected(&results[n + 1]), 1, "the window the drag opened and closed selects the line");
    Ok(())
}

#[test]
fn held_drag_keeps_the_button_down_until_release() -> Result<(), String> {
    let (from, to) = corners()?;
    let mut steps = setup();
    steps.push(json!({"drag": from, "screen": true, "to": [to], "hold": true}));
    steps.push(json!({"inspect": true}));
    steps.push(json!({"drag": from, "screen": true, "to": [to]}));
    steps.push(json!({"release": true}));
    steps.push(json!({"inspect": true}));
    let results = replay(steps)?;
    let n = setup().len();
    assert_eq!(results[n]["ok"], true, "{}", results[n]);
    assert_eq!(results[n + 1]["ok"], true, "other steps run while the button is held");
    assert_eq!(selected(&results[n + 1]), 0, "the window is still open while the button is down");
    assert_eq!(results[n + 2]["ok"], false, "a second drag while one is held is refused");
    assert_eq!(results[n + 3]["ok"], true, "{}", results[n + 3]);
    assert_eq!(selected(&results[n + 4]), 1, "the release closes the window");
    Ok(())
}

#[test]
fn release_without_a_held_drag_is_refused() -> Result<(), String> {
    let mut steps = setup();
    steps.push(json!({"release": true}));
    let results = replay(steps)?;
    let refused = &results[setup().len()];
    assert_eq!(refused["ok"], false);
    assert!(refused["error"].as_str().is_some_and(|e| e.contains("no drag is held")), "{refused}");
    Ok(())
}

#[test]
fn drag_by_handle_is_refused_when_no_handle_is_shown() -> Result<(), String> {
    let mut steps = setup();
    steps.push(json!({"drag": {"handle": "rotate"}, "by": [[1, 0]]}));
    let results = replay(steps)?;
    let refused = &results[setup().len()];
    assert_eq!(refused["ok"], false);
    assert!(refused["error"].as_str().is_some_and(|e| e.contains("no handle \"rotate\" is shown")), "{refused}");
    Ok(())
}

#[test]
fn drag_step_rejects_both_to_and_by() -> Result<(), String> {
    let mut steps = setup();
    steps.push(json!({"drag": [2, 2], "to": [[4, 4]], "by": [[1, 1]]}));
    steps.push(json!({"drag": [2, 2], "to": []}));
    let results = replay(steps)?;
    let n = setup().len();
    assert_eq!(results[n]["ok"], false, "{}", results[n]);
    assert!(results[n]["error"].as_str().is_some_and(|e| e.contains("not both")), "{}", results[n]);
    assert_eq!(results[n + 1]["ok"], false, "an empty path is refused");
    Ok(())
}
