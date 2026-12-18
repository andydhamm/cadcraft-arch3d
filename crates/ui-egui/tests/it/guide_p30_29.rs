//! Guide section 29 (materials from the library and the material editor) exists and replays clean
//! through the UI driver: every step is accepted and every `expect` holds.

#[path = "../support/ui_runner.rs"]
mod ui_runner;

use serde_json::{Value, json};

/// The section file this test guards.
const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/29-material-library/section.json");

/// The section, or the reason it cannot be read.
fn section() -> Result<Value, String> {
    let text = std::fs::read_to_string(SECTION).map_err(|e| format!("{SECTION} cannot be read: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("section 29 is not JSON: {e}"))
}

/// Why `expect` does not hold for the step result `res`, if it does not.
fn expect_break(expect: &Value, res: &Value) -> Option<String> {
    let at = expect.get("at").and_then(Value::as_str)?;
    let got = res.pointer(at).cloned().unwrap_or(Value::Null);
    if let Some(want) = expect.get("equals") {
        if &got != want {
            return Some(format!("{at} is {got}, not {want}"));
        }
    }
    if let Some(want) = expect.get("contains").and_then(Value::as_str) {
        if !got.as_str().is_some_and(|s| s.contains(want)) {
            return Some(format!("{at} is {got}, which does not contain {want:?}"));
        }
    }
    if let Some(want) = expect.get("len").and_then(Value::as_u64) {
        if got.as_array().map(Vec::len) != usize::try_from(want).ok() {
            return Some(format!("{at} is {got}, not {want} long"));
        }
    }
    if let Some(want) = expect.get("minLen").and_then(Value::as_u64) {
        if got.as_array().is_none_or(|a| (a.len() as u64) < want) {
            return Some(format!("{at} is {got}, shorter than {want}"));
        }
    }
    None
}

#[test]
fn guide_p30_29_material_library_replays_clean() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;
    // What the driver replays: every step but the expects and the shots, each with the place in the
    // replay of the step an expect checks.
    let mut sent: Vec<Value> = Vec::new();
    let mut checks: Vec<(usize, &Value)> = Vec::new();
    for step in steps {
        if let Some(expect) = step.get("expect") {
            if let Some(last) = sent.len().checked_sub(1) {
                checks.push((last, expect));
            }
        } else if step.get("shot").is_none() {
            sent.push(step.clone());
        }
    }
    assert!(checks.len() >= 3, "section 29 needs at least 3 expects, found {}", checks.len());
    let mut script = json!({"size": [1600, 900], "render": false, "steps": sent});
    for key in ["launch", "measurement"] {
        if let Some(v) = section.get(key) {
            script[key] = v.clone();
        }
    }
    let result = ui_runner::run_script(&script, None)?;
    let results = result["steps"].as_array().cloned().ok_or("no steps in the result")?;
    let mut breaks = Vec::new();
    for (i, r) in results.iter().enumerate() {
        if r["ok"] != true {
            breaks.push(format!("step {} {} was refused: {}", i, sent.get(i).unwrap_or(&Value::Null), r["error"]));
        }
    }
    for (at, expect) in checks {
        if let Some(why) = results.get(at).and_then(|r| expect_break(expect, r)) {
            breaks.push(format!("expect after step {at}: {why}"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The section has the required top-level structure: title, summary, start, measurement, rules,
/// and a non-empty steps array.
#[test]
fn guide_p30_29_section_structure() -> Result<(), String> {
    let section = section()?;
    let mut breaks = Vec::new();
    for key in ["title", "summary", "start", "measurement", "reference", "steps"] {
        if section.get(key).is_none() {
            breaks.push(format!("missing required key {key:?}"));
        }
    }
    if section.get("rules").and_then(Value::as_u64) != Some(29) {
        breaks.push("rules is not 29".to_string());
    }
    if section.get("steps").and_then(Value::as_array).is_none_or(Vec::is_empty) {
        breaks.push("steps is missing or empty".to_string());
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The west wall (wall/w3/left) is painted twice: first with Blue glass, then with Mosaic.
/// This is the core invariant of the fix: the floor keeps the built-in tile, the wall
/// gets two user materials in turn.
#[test]
fn guide_p30_29_west_wall_painted_twice() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    // Count see+click steps targeting wall/w3/left.
    let wall_paints: Vec<usize> = steps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.get("see").and_then(Value::as_str) == Some("wall/w3/left") && s.get("click") == Some(&Value::Bool(true)))
        .map(|(i, _)| i)
        .collect();

    // Count plan clicks (floor paints).
    let plan_clicks: Vec<usize> = steps.iter().enumerate().filter(|(_, s)| s.get("plan").is_some()).map(|(i, _)| i).collect();

    let mut breaks = Vec::new();
    if wall_paints.len() != 2 {
        breaks.push(format!("wall/w3/left is painted {} times, not 2 (steps: {:?})", wall_paints.len(), wall_paints));
    }
    if plan_clicks.len() != 1 {
        breaks.push(format!("the floor is painted {} times, not 1 (steps: {:?})", plan_clicks.len(), plan_clicks));
    }
    // The floor paint (plan click) must come before the first wall paint.
    if let (Some(&floor_step), Some(&first_wall)) = (plan_clicks.first(), wall_paints.first()) {
        if floor_step >= first_wall {
            breaks.push(format!("floor paint at step {floor_step} must come before first wall paint at step {first_wall}"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// Every label step has an "in" field naming the panel (guide rule from phase 27: a twin label
/// needs "in").
#[test]
fn guide_p30_29_all_labels_have_panel() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;
    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        if step.get("label").is_some() && step.get("in").is_none() {
            breaks.push(format!("step {i}: label step has no 'in' field: {step}"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The section meets the guide minimums: at least 3 interface steps, 4 shots, 3 expects.
#[test]
fn guide_p30_29_minimum_steps_and_shots() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let shots = steps.iter().filter(|s| s.get("shot").is_some()).count();
    let expects = steps.iter().filter(|s| s.get("expect").is_some()).count();
    // Interface steps: anything that is not setup and not expect/shot.
    let interface =
        steps.iter().filter(|s| s.get("setup") != Some(&Value::Bool(true)) && s.get("expect").is_none() && s.get("shot").is_none()).count();

    let mut breaks = Vec::new();
    if shots < 4 {
        breaks.push(format!("only {shots} shots, need at least 4"));
    }
    if expects < 3 {
        breaks.push(format!("only {expects} expects, need at least 3"));
    }
    if interface < 3 {
        breaks.push(format!("only {interface} interface steps, need at least 3"));
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// Whether a shot's subject is the interface rather than the model: the Library panel and the
/// material editor under it are their shot's subject, and there is no model geometry to `see`
/// (decision 144 lets a shot opt out in words its caption carries).
fn panel_shot(step: &Value) -> bool {
    let caption = step.get("caption").and_then(Value::as_str).unwrap_or_default().to_lowercase();
    caption.contains("library") || caption.contains("editor")
}

/// The target of the nearest `see` within the last 5 steps before step `i`, if there is one.
fn see_before(steps: &[Value], i: usize) -> Option<&str> {
    (i.saturating_sub(5)..i).rev().find_map(|j| steps[j].get("see").and_then(Value::as_str))
}

/// Every shot of the model follows a step that proves what the shot shows (phase 27 and 29 picture
/// rules: the subject is proved before the shot, not after). A shot whose subject is the Library
/// panel or the material editor has no model geometry to see and says so in its caption instead,
/// which `guide_p30_29_panel_shot_captions` pins.
#[test]
fn guide_p30_29_shots_follow_sees() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let Some(shot) = step.get("shot").and_then(Value::as_str) else { continue };
        if panel_shot(step) {
            continue;
        }
        if see_before(steps, i).is_none() {
            breaks.push(format!("shot at step {i} ({shot}) has no see step within 5 steps before it"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// Every text step is a value: a name or a number, not a keyword, JSON or an id.
/// (Phase 26 rule: typed choices are not text steps; text steps type values.)
#[test]
fn guide_p30_29_text_steps_are_values() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        if let Some(text) = step.get("text").and_then(Value::as_str) {
            // Reject JSON-looking strings.
            if text.starts_with('{') || text.starts_with('[') {
                breaks.push(format!("step {i}: text step is JSON: {text:?}"));
            }
            // Reject obvious command keywords.
            let lower = text.to_lowercase();
            if lower == "escape" || lower == "enter" || lower == "close" || lower == "cancel" {
                breaks.push(format!("step {i}: text step is a keyword, not a value: {text:?}"));
            }
            // Reject object ids like wall/w0 or item:material:x.
            if text.contains("wall/") || text.contains("room/") || text.contains("item:") {
                breaks.push(format!("step {i}: text step is an id, not a value: {text:?}"));
            }
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// No run or control step outside setup except read-only commands (arch.inspect, library, etc.).
/// (The spec says: "no `run` or `control` outside setup except read-only `arch.inspect` / `library`".)
#[test]
fn guide_p30_29_only_read_only_outside_setup() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    // Commands that are read-only and allowed outside setup.
    let read_only = ["arch.inspect", "library"];

    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let is_setup = step.get("setup") == Some(&Value::Bool(true));
        if let Some(cmd) = step.get("run").and_then(Value::as_str) {
            if !is_setup && !read_only.contains(&cmd) {
                breaks.push(format!("step {i}: run command {cmd:?} outside setup is not read-only"));
            }
        }
        // Check control steps too (the spec mentions them).
        if step.get("control").is_some() && !is_setup {
            breaks.push(format!("step {i}: control step outside setup is not allowed"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The section round-trips through JSON: read, parse, serialize, parse again, identical.
/// (Decision 32: a writer of a text format is tested by parsing what it wrote.)
#[test]
fn guide_p30_29_round_trips_through_json() -> Result<(), String> {
    let section = section()?;

    // Serialize it back to a string.
    let serialized = serde_json::to_string_pretty(&section).map_err(|e| format!("section 29 cannot be serialized: {e}"))?;

    // Parse it again.
    let reparsed: Value = serde_json::from_str(&serialized).map_err(|e| format!("section 29 cannot be re-parsed: {e}"))?;

    // The reparsed version should equal the original.
    if section != reparsed {
        return Err("section 29 does not round-trip through JSON serialization".to_string());
    }

    Ok(())
}

/// No step references the north wall (wall/w2/left), which is not visible from this section's
/// 3D camera (operator note from the fix).
#[test]
fn guide_p30_29_no_north_wall_reference() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;
    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let step_str = step.to_string();
        if step_str.contains("wall/w2/") {
            breaks.push(format!("step {i} references wall/w2/: {step}"));
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The section ends with the built-in tile still on the floor and a user material on a wall:
/// after the last `arch.inspect {surfaces}` there is an expect containing 'item:material:' and one
/// containing 'item:user:', no expect on surfaces/8 has 'item:user:', and no plan click or 3D click
/// paints the floor again after the Hex grey tile's one.
#[test]
fn guide_p30_29_ends_with_a_built_in_and_a_user_material() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    // Find the last arch.inspect with surfaces: true.
    let mut last_inspect = None;
    for (i, step) in steps.iter().enumerate() {
        if step.get("run").and_then(Value::as_str) == Some("arch.inspect") && step.get("params").and_then(|p| p.get("surfaces")).is_some() {
            last_inspect = Some(i);
        }
    }
    let last_inspect = last_inspect.ok_or("no arch.inspect {surfaces} step found")?;

    // Collect expects after the last inspect.
    let mut has_built_in = false;
    let mut has_user = false;
    let mut floor_repainted = false;
    for step in &steps[last_inspect + 1..] {
        if let Some(expect) = step.get("expect") {
            let at = expect.get("at").and_then(Value::as_str).unwrap_or("");
            if let Some(contains) = expect.get("contains").and_then(Value::as_str) {
                if contains == "item:material:" {
                    has_built_in = true;
                }
                if contains == "item:user:" {
                    has_user = true;
                    if at == "/reply/surfaces/8/material" {
                        floor_repainted = true;
                    }
                }
            }
        }
    }

    // The plan click that follows the Hex grey tile paints the floor; nothing later may.
    let tile = steps.iter().position(|s| s.get("label").and_then(Value::as_str) == Some("Hex grey tile")).ok_or("no step takes the Hex grey tile")?;
    let after = &steps[tile + 1..];
    let plan_clicks = after.iter().filter(|s| s.get("plan").is_some()).count();
    let floor_clicks = after.iter().filter(|s| s.get("click").is_some() && s.get("see").and_then(Value::as_str) == Some("room/r0/floor")).count();

    let mut breaks = Vec::new();
    if plan_clicks != 1 || floor_clicks != 0 {
        breaks.push(format!("the floor is painted again: {plan_clicks} plan clicks and {floor_clicks} 3D floor clicks after the tile"));
    }
    if !has_built_in {
        breaks.push("no expect containing 'item:material:' after the last inspect".to_string());
    }
    if !has_user {
        breaks.push("no expect containing 'item:user:' after the last inspect".to_string());
    }
    if floor_repainted {
        breaks.push("floor (surfaces/8) was repainted with a user material; it should keep the built-in tile".to_string());
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The spec states the section has no gap: no step carries a `gap` note, and neither a caption nor
/// a reader line names one (decision 105 keeps the gap list short, but this section owes none).
#[test]
fn guide_p30_29_no_gap_step() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        if step.get("gap").is_some() {
            breaks.push(format!("step {i} is a gap step: {step}"));
        }
        for key in ["say", "caption"] {
            if let Some(text) = step.get(key).and_then(Value::as_str) {
                if text.to_lowercase().contains("gap") {
                    breaks.push(format!("step {i}: {key} names a gap: {text:?}"));
                }
            }
        }
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The hidden setup is exactly what the spec says and nothing else: `home.new`, the 8 m square
/// house and `roomdetect`; every setup step comes before the first reader step. The wall's four
/// points are the corners of an 8 m square, no two of them the same point, and the wall is
/// closed, 0.2 m thick and exterior.
#[test]
fn guide_p30_29_setup_builds_only_the_square_house() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let mut breaks = Vec::new();
    let mut setup: Vec<usize> = Vec::new();
    let mut runs: Vec<&str> = Vec::new();
    let mut wall: Option<&Value> = None;
    for (i, step) in steps.iter().enumerate() {
        if step.get("setup") != Some(&Value::Bool(true)) {
            continue;
        }
        setup.push(i);
        if let Some(cmd) = step.get("run").and_then(Value::as_str) {
            runs.push(cmd);
            if cmd == "wall" {
                wall = step.get("params");
            }
        }
    }
    if !setup.iter().enumerate().all(|(n, &i)| i == n) {
        breaks.push(format!("the setup steps are not the first steps of the section: {setup:?}"));
    }
    if runs != ["home.new", "wall", "roomdetect"] {
        breaks.push(format!("the setup runs {runs:?}, not home.new, wall and roomdetect"));
    }
    let Some(params) = wall else {
        breaks.push("the setup does not run the wall command".to_string());
        return Err(breaks.join("\n"));
    };
    if params.get("closed") != Some(&Value::Bool(true)) {
        breaks.push("the wall is not closed".to_string());
    }
    if params.get("exterior") != Some(&Value::Bool(true)) {
        breaks.push("the wall is not marked exterior".to_string());
    }
    if params.get("thickness").and_then(Value::as_f64) != Some(0.2) {
        breaks.push(format!("the wall's thickness is {:?}, not 0.2", params.get("thickness")));
    }

    let points = params.get("points").and_then(Value::as_array).ok_or("the wall step has no points")?;
    let mut corners: Vec<[f64; 2]> = Vec::new();
    for p in points {
        let corner = p.as_array().and_then(|a| {
            let x = a.first()?.as_f64()?;
            let y = a.get(1)?.as_f64()?;
            Some([x, y])
        });
        match corner {
            Some(v) => corners.push(v),
            None => breaks.push(format!("wall point {p} is not a pair of numbers")),
        }
    }
    if corners.len() == 4 {
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            if a == b {
                breaks.push(format!("corners {a:?} and {b:?} are the same point"));
            }
            let side = (((a[0] - b[0]).abs()).powi(2) + ((a[1] - b[1]).abs()).powi(2)).sqrt();
            if (side - 8.0).abs() > 1e-9 {
                breaks.push(format!("the side {a:?} to {b:?} is {side}, not 8.0 m"));
            }
        }
    } else {
        breaks.push(format!("the house has {} corners, not 4", corners.len()));
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// The picture rule for model shots, tightened: a shot whose subject is the model has a `see`
/// within the last 5 steps, and what it sees names a surface (a room or a wall), not a keyword.
#[test]
fn guide_p30_29_model_shots_prove_their_subject() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let mut model_shots = 0usize;
    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let Some(shot) = step.get("shot").and_then(Value::as_str) else { continue };
        if panel_shot(step) {
            continue;
        }
        model_shots += 1;
        match see_before(steps, i) {
            None => breaks.push(format!("shot {shot} at step {i} has no see step before it")),
            Some(target) => {
                if !(target.starts_with("room/") || target.starts_with("wall/")) {
                    breaks.push(format!("shot {shot} at step {i} sees {target:?}, which is not a surface"));
                }
            }
        }
    }
    if model_shots < 3 {
        breaks.push(format!("only {model_shots} shots of the model, need at least 3"));
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// A shot whose subject is the Library panel or the material editor says so in its caption, so a
/// reader knows why no model geometry is proved for it.
#[test]
fn guide_p30_29_panel_shot_captions() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let mut panel = 0usize;
    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let Some(shot) = step.get("shot").and_then(Value::as_str) else { continue };
        if !panel_shot(step) {
            continue;
        }
        panel += 1;
        let caption = step.get("caption").and_then(Value::as_str).unwrap_or_default().to_lowercase();
        if !caption.contains("library") && !caption.contains("editor") {
            breaks.push(format!("the panel shot {shot} at step {i} does not say what it shows: {caption:?}"));
        }
    }
    if panel == 0 {
        breaks.push("the section never shows the Library or the material editor".to_string());
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}

/// Every expect of a user material follows the click that painted it: the wall the reader clicked
/// in the 3D view is the surface the expect names, and the material expect follows that surface
/// expect. A user material with no click behind it is a claim the section did not make.
#[test]
fn guide_p30_29_user_material_expects_follow_their_paint() -> Result<(), String> {
    let section = section()?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("section 29 has no steps")?;

    let mut checked = 0usize;
    let mut breaks = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let Some(expect) = step.get("expect") else { continue };
        if expect.get("contains").and_then(Value::as_str) != Some("item:user:") {
            continue;
        }
        // The 3D click that painted the surface, within the last 10 steps.
        let painted = (i.saturating_sub(10)..i).rev().find_map(|j| {
            let s = &steps[j];
            (s.get("click") == Some(&Value::Bool(true))).then(|| s.get("see").and_then(Value::as_str)).flatten()
        });
        let Some(target) = painted else {
            breaks.push(format!("the user-material expect at step {i} has no 3D click before it"));
            continue;
        };
        // The surface expect naming that wall, within the four steps before the material expect.
        let named = (i.saturating_sub(4)..i).rev().any(|j| {
            steps[j].get("expect").is_some_and(|e| {
                e.get("at").and_then(Value::as_str).is_some_and(|at| at.ends_with("/surface"))
                    && e.get("equals").and_then(Value::as_str) == Some(target)
            })
        });
        if !named {
            breaks.push(format!("no surface expect naming {target} before the user-material expect at step {i}"));
        }
        checked += 1;
    }
    if checked < 2 {
        breaks.push(format!("only {checked} user-material expects; the section paints two user materials"));
    }
    if breaks.is_empty() { Ok(()) } else { Err(breaks.join("\n")) }
}
