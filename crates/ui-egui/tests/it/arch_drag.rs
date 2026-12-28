//! Dragging arch objects in the plan, through real pointer events in the UI driver: preview and
//! handles while the button is down, one command and one undo step on release, Escape, refusal.

#[path = "../support/ui_runner.rs"]
mod ui_runner;

use serde_json::{Value, json};

/// A new home plan with an 8 m square house (w0 south, y = 5, x from 8 to 16) and a door on w0 at
/// offset 3 (x = 11), the tool idle.
fn house_with_door() -> Vec<Value> {
    vec![
        json!({"run": "home.new", "params": {}}),
        json!({"key": "Escape"}),
        json!({"key": "Escape"}),
        json!({"run": "wall", "params": {"points": [[8, 5], [16, 5], [16, 13], [8, 13]], "closed": true, "thickness": 0.2, "exterior": true}}),
        json!({"run": "door", "params": {"wall": "w0", "offset": 3.0, "width": 0.9}}),
        json!({"key": "Escape"}),
        json!({"key": "Escape"}),
    ]
}

fn replay(steps: Vec<Value>) -> Result<Vec<Value>, String> {
    let result = ui_runner::run_script(&json!({"launch": "drawing", "steps": steps}), None)?;
    let results = result["steps"].as_array().cloned().ok_or("no steps in the result")?;
    for (i, r) in results.iter().enumerate() {
        if r["ok"] != true {
            return Err(format!("step {i} failed: {r}"));
        }
    }
    Ok(results)
}

fn inspect() -> Value {
    json!({"inspect": true})
}

fn openings() -> Value {
    json!({"run": "arch.inspect", "params": {"openings": true}})
}

/// The offset of the first opening in an `arch.inspect` result.
fn offset(result: &Value) -> Result<f64, String> {
    result["reply"]["openings"][0]["offset"].as_f64().ok_or_else(|| format!("no opening offset in {result}"))
}

fn selected(result: &Value) -> usize {
    result["reply"]["session"]["selection"].as_array().map_or(0, Vec::len)
}

#[test]
fn dragging_a_door_reports_a_preview_and_leaves_the_model_until_release() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(openings());
    steps.push(json!({"drag": [11, 5], "to": [[11.3, 5.1], [11.52, 5.3]], "hold": true}));
    steps.push(inspect());
    steps.push(openings());
    steps.push(json!({"release": true}));
    steps.push(inspect());
    steps.push(openings());
    let r = replay(steps)?;
    let mid = &r[n + 2]["reply"];
    assert_eq!(mid["drag"]["id"], "o0", "{mid}");
    assert_eq!(mid["drag"]["kind"], "opening");
    assert_eq!(mid["drag"]["part"], "body");
    assert!(mid["drag"]["preview"].is_object(), "a preview is reported mid-drag: {mid}");
    assert_eq!(selected(&r[n + 2]), 1, "the dragged door is selected");
    assert_eq!(offset(&r[n + 3])?, offset(&r[n])?, "the model waits for the release");
    let after = &r[n + 5]["reply"];
    assert!(after["drag"].is_null(), "{after}");
    assert_eq!(after["lastDrag"]["id"], "o0");
    assert_eq!(after["lastDrag"]["committed"], true);
    assert!(offset(&r[n + 6])? > offset(&r[n])?, "the door slid along its wall");
    Ok(())
}

#[test]
fn releasing_a_drag_runs_one_command_and_one_undo_restores() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(openings());
    steps.push(json!({"drag": [11, 5], "to": [[11.5, 5.0]]}));
    steps.push(openings());
    steps.push(json!({"run": "u", "params": {}}));
    steps.push(openings());
    let r = replay(steps)?;
    assert_ne!(offset(&r[n + 2])?, offset(&r[n])?, "the drop moved the door");
    assert_eq!(offset(&r[n + 4])?, offset(&r[n])?, "one undo restores the door");
    Ok(())
}

#[test]
fn escape_during_a_drag_cancels_and_the_release_does_nothing() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(openings());
    steps.push(json!({"drag": [11, 5], "to": [[12.5, 5.0]], "hold": true}));
    steps.push(json!({"key": "Escape"}));
    steps.push(inspect());
    steps.push(json!({"release": true}));
    steps.push(inspect());
    steps.push(openings());
    let r = replay(steps)?;
    assert!(r[n + 3]["reply"]["drag"].is_null(), "Escape ends the drag");
    let after = &r[n + 5]["reply"];
    assert!(after["drag"].is_null());
    assert!(after["lastDrag"].is_null(), "a cancelled drag leaves no last drag: {after}");
    assert_eq!(offset(&r[n + 6])?, offset(&r[n])?, "Escape leaves the door where it was");
    assert_eq!(selected(&r[n + 5]), selected(&r[n + 3]), "the release after Escape does not select or deselect");
    Ok(())
}

#[test]
fn a_refused_drop_snaps_back_and_says_why_in_the_command_line() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(openings());
    steps.push(json!({"drag": [11, 5], "to": [[11, 7], [11, 9]], "hold": true}));
    steps.push(inspect());
    steps.push(json!({"release": true}));
    steps.push(inspect());
    steps.push(json!({"control": "cmdline.state", "params": {}}));
    steps.push(openings());
    let r = replay(steps)?;
    let said = r[n + 2]["reply"]["drag"]["refused"].as_str().ok_or("the preview must carry the refusal")?.to_owned();
    let last = &r[n + 4]["reply"]["lastDrag"];
    assert_eq!(last["committed"], false, "{last}");
    assert_eq!(last["refused"], said.as_str());
    let history = r[n + 5]["reply"]["history"].as_array().ok_or("no history")?;
    assert!(history.iter().any(|l| l.as_str() == Some(said.as_str())), "the sentence is in the command line history: {history:?}");
    assert_eq!(offset(&r[n + 6])?, offset(&r[n])?, "a refused drop changes nothing");
    Ok(())
}

#[test]
fn a_click_without_movement_still_only_selects() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(openings());
    steps.push(json!({"plan": [11, 5]}));
    steps.push(inspect());
    steps.push(openings());
    let r = replay(steps)?;
    let after = &r[n + 2];
    assert_eq!(selected(after), 1, "the click selects the door");
    assert!(after["reply"]["drag"].is_null());
    assert!(after["reply"]["lastDrag"].is_null());
    assert_eq!(offset(&r[n + 3])?, offset(&r[n])?);
    Ok(())
}

#[test]
fn no_drag_starts_while_a_command_is_running() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(openings());
    steps.push(json!({"control": "cmdline.input", "params": {"text": "line"}}));
    steps.push(json!({"drag": [11, 5], "to": [[12.5, 5.0]], "hold": true}));
    steps.push(inspect());
    steps.push(json!({"release": true}));
    steps.push(openings());
    let r = replay(steps)?;
    assert!(r[n + 3]["reply"]["drag"].is_null(), "a running command owns the pointer");
    assert_eq!(r[n + 3]["reply"]["session"]["running"], "line");
    assert_eq!(offset(&r[n + 5])?, offset(&r[n])?);
    Ok(())
}

#[test]
fn handles_of_the_selection_are_reported_with_rects_inside_the_canvas() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(json!({"run": "camera", "params": {"name": "c1", "kind": "full", "eye": [10, 9], "eyeHeight": 1.6, "target": [14, 11, 1.0]}}));
    steps.push(json!({"run": "camera.use", "params": {"name": "c1"}}));
    steps.push(json!({"key": "Escape"}));
    steps.push(json!({"key": "Escape"}));
    steps.push(json!({"plan": [11, 5]}));
    steps.push(inspect());
    let r = replay(steps)?;
    let seen = &r[n + 5]["reply"];
    let canvas: Vec<f64> = seen["canvasRect"].as_array().ok_or("no canvas")?.iter().filter_map(Value::as_f64).collect();
    let handles = seen["handles"].as_array().ok_or("ui.inspect lists handles")?;
    // The engine decides which handles the selection and the active camera have; each one it
    // reports must be a rect of the plan, its centre at the drawing point it stands for.
    for h in handles {
        let rect: Vec<f64> = h["rect"].as_array().ok_or("a handle has a rect")?.iter().filter_map(Value::as_f64).collect();
        assert_eq!(rect.len(), 4, "{h}");
        assert!(rect[0] >= canvas[0] && rect[1] >= canvas[1], "{h} starts inside the canvas");
        assert!(rect[0] + rect[2] <= canvas[0] + canvas[2] && rect[1] + rect[3] <= canvas[1] + canvas[3], "{h} ends inside the canvas");
        assert!(h["id"].is_string() && h["part"].is_string() && h["at"].is_array(), "{h}");
    }
    assert!(seen["drag"].is_null() && seen["lastDrag"].is_null(), "no drag has happened");
    Ok(())
}

#[test]
fn drafting_grip_presses_are_unchanged() -> Result<(), String> {
    let setup = vec![
        json!({"run": "workspace", "params": {"name": "Drafting"}}),
        json!({"run": "line", "params": {"points": [[3, 5], [7, 5]]}}),
        json!({"run": "view.set", "params": {"center": [5, 5], "height": 10}}),
        json!({"inspect": true}),
    ];
    let n = setup.len();
    let mut steps = setup;
    steps.push(json!({"plan": [5, 5]}));
    steps.push(json!({"drag": [3, 5], "to": [[3, 8]]}));
    steps.push(inspect());
    steps.push(json!({"plan": [7, 5]}));
    steps.push(inspect());
    let r = replay(steps)?;
    let dragged = &r[n + 2]["reply"];
    assert_eq!(dragged["session"]["running"], Value::Null, "a drag from a grip does nothing");
    assert_eq!(selected(&r[n + 2]), 1, "the line stays selected");
    assert!(dragged["drag"].is_null() && dragged["lastDrag"].is_null(), "{dragged}");
    assert_eq!(r[n + 4]["reply"]["session"]["running"], "grip", "a click on a grip still starts its edit");
    Ok(())
}

/// When nothing is selected, `ui.inspect` reports no handles for the empty selection.
#[test]
fn handles_are_empty_when_nothing_is_selected() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(inspect());
    let r = replay(steps)?;
    let handles = &r[n]["reply"]["handles"];
    assert!(handles.is_array(), "handles must be an array: {handles}");
    assert!(handles.as_array().unwrap().is_empty(), "no handles when nothing is selected: {handles}");
    let drag = &r[n]["reply"]["drag"];
    assert!(drag.is_null(), "no drag armed: {drag}");
    let last_drag = &r[n]["reply"]["lastDrag"];
    assert!(last_drag.is_null(), "no last drag yet: {last_drag}");
    Ok(())
}

/// A completed drag leaves `lastDrag` set immediately after release. Escape with no active
/// drag must not move the door and must leave no active drag.
#[test]
fn escape_after_completed_drag_keeps_last_drag_record() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(openings());
    steps.push(json!({"drag": [11, 5], "to": [[11.5, 5.0]], "hold": true}));
    steps.push(json!({"release": true}));
    steps.push(openings());
    steps.push(inspect());
    steps.push(json!({"key": "Escape"}));
    steps.push(openings());
    steps.push(inspect());
    let r = replay(steps)?;
    assert_ne!(offset(&r[n + 3])?, offset(&r[n])?, "the drag moved the door");
    let after_drag = &r[n + 4]["reply"]["lastDrag"];
    assert!(after_drag.is_object(), "lastDrag must be set after a completed drag: {after_drag}");
    assert_eq!(after_drag["id"], "o0", "lastDrag must be the door: {after_drag}");
    assert_eq!(after_drag["committed"], true, "lastDrag must be committed: {after_drag}");
    assert!(after_drag["refused"].is_null(), "lastDrag must not carry a refusal: {after_drag}");
    let after_escape = &r[n + 7]["reply"];
    let drag = &after_escape["drag"];
    assert!(drag.is_null(), "no active drag after Escape: {drag}");
    assert_eq!(offset(&r[n + 6])?, offset(&r[n + 3])?, "door position unchanged by Escape");
    Ok(())
}

/// Pressing in empty space (no arch objects near the cursor) arms no drag: the release is an
/// ordinary click that selects nothing. The existing door-drag tests all press over an object;
/// this pins the no-object path so a regression in `begin` (e.g. a too-wide aperture) fails.
#[test]
fn a_press_on_empty_space_does_not_arm_a_drag() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    steps.push(json!({"plan": [12.0, 9.0]}));
    steps.push(inspect());
    let r = replay(steps)?;
    let after = &r[n + 1]["reply"];
    let drag = &after["drag"];
    assert!(drag.is_null(), "no drag armed over empty space: {drag}");
    let last_drag = &after["lastDrag"];
    assert!(last_drag.is_null(), "no last drag: {last_drag}");
    let selection = &r[n + 1]["reply"]["session"]["selection"];
    assert_eq!(selected(&r[n + 1]), 0, "no selection in empty space: {selection}");
    Ok(())
}

/// A second completed drag replaces `lastDrag` (single `Option<LastDrag>`, not a list).
#[test]
fn a_new_drag_replaces_a_previous_last_drag_record() -> Result<(), String> {
    let mut steps = house_with_door();
    let n = steps.len();
    // First drag: door 0.5 m east
    steps.push(openings());
    steps.push(json!({"drag": [11, 5], "to": [[11.5, 5.0]], "hold": true}));
    steps.push(json!({"release": true}));
    steps.push(openings());
    // Second drag: same door another 0.3 m east
    steps.push(json!({"drag": [11.5, 5], "to": [[11.8, 5.0]], "hold": true}));
    steps.push(json!({"release": true}));
    steps.push(openings());
    steps.push(inspect());
    let r = replay(steps)?;
    assert_ne!(offset(&r[n + 3])?, offset(&r[n])?, "first drag moved the door");
    assert_ne!(offset(&r[n + 6])?, offset(&r[n])?, "second drag moved it further");
    let final_offset = offset(&r[n + 6])?;
    let expected = offset(&r[n + 3])? + 0.3;
    assert!((final_offset - expected).abs() < 1e-9, "two 0.5/0.3 steps: 0.8 total (got {final_offset}, expected {expected})");
    let last = &r[n + 7]["reply"]["lastDrag"];
    assert_eq!(last["id"], "o0", "lastDrag is the door: {last}");
    assert_eq!(last["committed"], true, "lastDrag is committed: {last}");
    assert!(last["refused"].is_null(), "lastDrag carries no refusal: {last}");
    Ok(())
}
