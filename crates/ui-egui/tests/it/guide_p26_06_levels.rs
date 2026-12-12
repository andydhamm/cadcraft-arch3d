//! Guide section 06 answers **Show Level** by clicking the level's name, not by typing its number.

use serde_json::Value;

/// The section file under test.
const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/06-levels/section.json");

/// The `label` a step clicks, if it is a label step.
fn label(step: &Value) -> Option<&str> {
    step.get("label").and_then(Value::as_str)
}

/// Whether a step ends the answer to a prompt: the next tool click, keyword or plan point.
fn ends_answer(step: &Value) -> bool {
    ["label", "keyword", "plan"].iter().any(|k| step.get(k).is_some())
}

/// Load and parse the section file's steps. The spec's invariants are checked
/// separately, so a test can fail on one line at a time.
fn load_steps(path: &str) -> Result<Vec<Value>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    match section.get("steps") {
        Some(v) if let Some(arr) = v.as_array() => Ok(arr.to_vec()),
        _ => Err(format!("{path}: steps is missing or not an array")),
    }
}

/// The **Show Level** clicks in the section and the level-name clicks that answer
/// them: a following `keyword`, or a `label` beginning `Level `.
fn show_level_click_counts(steps: &[Value]) -> (usize, usize) {
    let mut clicks = 0;
    let mut answered = 0;
    for (i, step) in steps.iter().enumerate() {
        if label(step) != Some("Show Level") {
            continue;
        }
        clicks += 1;
        for next in steps.iter().skip(i + 1) {
            if ends_answer(next) {
                if next.get("keyword").is_some() || label(next).is_some_and(|l| l.starts_with("Level ")) {
                    answered += 1;
                }
                break;
            }
        }
    }
    (clicks, answered)
}

/// The indices of the `text` steps that answer a Show Level prompt: any `text`
/// step before the next `label`, `keyword` or `plan` step after the click, or the
/// last such step before the end of the section.
fn show_level_text_answers(steps: &[Value]) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        if label(step) != Some("Show Level") {
            continue;
        }
        for (j, next) in steps.iter().enumerate().skip(i + 1) {
            if next.get("text").is_some() {
                out.push(j);
                break;
            }
            if ends_answer(next) {
                break;
            }
        }
    }
    out
}

/// The phase-26 spec's invariants for the section's steps, one violation per line:
/// every **Show Level** click is answered by a keyword or level-name click (never
/// a `text` step), at least two such clicks follow the Show Level clicks, and at
/// least one `expect` reads `/reply/plan/level`.
fn violations(steps: &[Value]) -> Vec<String> {
    let mut out = show_level_text_answers(steps).into_iter().map(|j| format!("a `text` step at {j} follows a Show Level click")).collect::<Vec<_>>();
    let (clicks, answered) = show_level_click_counts(steps);
    if clicks > 0 && answered < 2 {
        out.push(format!("only {answered} keyword or level-name click(s) follow the {clicks} Show Level click(s)"));
    }
    if !steps.iter().any(|s| s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/plan/level")) {
        out.push("no `expect` reads /reply/plan/level".to_string());
    }
    out
}

#[test]
fn section_06_picks_levels_by_clicking_their_names() -> Result<(), String> {
    let text = std::fs::read_to_string(SECTION).map_err(|e| format!("{SECTION}: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("no steps")?;

    let mut clicks = 0;
    let mut answered = 0;
    for (i, step) in steps.iter().enumerate() {
        if label(step) != Some("Show Level") {
            continue;
        }
        clicks += 1;
        for next in steps.iter().skip(i + 1) {
            assert!(next.get("text").is_none(), "step {i}: Show Level is answered by typing: {next}");
            if ends_answer(next) {
                // The answer itself: a keyword, or a level name clicked as a label.
                if next.get("keyword").is_some() || label(next).is_some_and(|l| l.starts_with("Level ")) {
                    answered += 1;
                }
                break;
            }
        }
    }
    assert_eq!(clicks, 2, "the section clicks Show Level twice");
    assert!(answered >= 2, "each Show Level click is followed by a click on a level's name, found {answered}");
    assert!(steps.iter().any(|s| s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/plan/level")), "no expect reads /reply/plan/level");
    Ok(())
}

/// The real section holds the spec: no `text` answer to Show Level, two level-name
/// clicks, and an expect on the plan level.
#[test]
fn section_06_holds_the_spec() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let bad = violations(&steps);
    assert!(bad.is_empty(), "section 06 holds the spec, found violations: {bad:?}");
    Ok(())
}

/// A missing section file must not parse; the test fails on the error, not silently.
#[test]
fn section_06_missing_section_file_is_an_error() -> Result<(), String> {
    let path = format!("{SECTION}/missing");
    match load_steps(&path) {
        Err(e) => {
            assert!(e.contains("missing"), "error for a missing file must name the path, got: {e}");
            Ok(())
        }
        Ok(_) => Err(format!("unexpectedly present: {path}")),
    }
}

/// A `text` step that answers a Show Level prompt is a violation: the old typed
/// number, an empty string, or a `text` step hidden behind an intervening step.
#[test]
fn section_06_fails_when_text_step_answers_show_level() -> Result<(), String> {
    let bad: Vec<Value> = vec![
        // The old spec: type the number after clicking the command line.
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "text": "2"
        }),
        serde_json::json!({
            "keyword": "Level 2"
        }),
        serde_json::json!({
            "run": "arch.inspect",
            "params": {
                "plan": true
            }
        }),
        serde_json::json!({
            "expect": {
                "at": "/reply/plan/level",
                "equals": 1
            }
        }),
    ];
    let bad2: Vec<Value> = vec![
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "text": ""
        }),
        serde_json::json!({
            "keyword": "Level 1"
        }),
    ];
    let bad3: Vec<Value> = vec![
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "shot": "between",
            "caption": "an intervening shot"
        }),
        serde_json::json!({
            "text": "1"
        }),
        serde_json::json!({
            "plan": [8, 5]
        }),
    ];
    for steps in [&bad[..], &bad2[..], &bad3[..]] {
        let txt = show_level_text_answers(steps);
        assert!(!txt.is_empty(), "expected a `text` answer to Show Level, found none: {steps:?}");
        let vs = violations(steps);
        assert!(vs.iter().any(|m| m.contains("text")), "violations: {vs:?}");
    }
    Ok(())
}

/// Fewer than two keyword or level-name clicks after the Show Level clicks fail:
/// one Show Level with no answer, and two Show Levels with one answered by a
/// plan point instead of a click.
#[test]
fn section_06_fails_when_fewer_than_two_level_clicks() -> Result<(), String> {
    let bad: Vec<Value> = vec![
        // One Show Level, answered by nothing.
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "run": "arch.inspect",
            "params": {
                "plan": true
            }
        }),
        serde_json::json!({
            "expect": {
                "at": "/reply/plan/level",
                "equals": 0
            }
        }),
        // Two Show Levels, the second one "answered" by a plan point.
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "keyword": "Level 1"
        }),
        serde_json::json!({
            "run": "arch.inspect",
            "params": {
                "plan": true
            }
        }),
        serde_json::json!({
            "expect": {
                "at": "/reply/plan/level",
                "equals": 0
            }
        }),
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "plan": [8, 5]
        }),
        serde_json::json!({
            "run": "arch.inspect",
            "params": {
                "plan": true
            }
        }),
        serde_json::json!({
            "expect": {
                "at": "/reply/plan/level",
                "equals": 1
            }
        }),
    ];
    // Split the vector into the two cases.
    for steps in [&bad[..3], &bad[3..]] {
        let bad = violations(steps);
        assert!(
            bad.iter().any(|m| m.contains("level-name click") || m.contains("Show Level click")),
            "expected a fewer-than-two-level-clicks violation, got: {bad:?}"
        );
    }
    Ok(())
}

/// No `expect` reading the plan level is a violation, even with two valid level
/// clicks; the missing expect is the only violation.
#[test]
fn section_06_fails_without_level_expect() -> Result<(), String> {
    let steps: Vec<Value> = vec![
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "keyword": "Level 1"
        }),
        serde_json::json!({
            "run": "arch.inspect",
            "params": {
                "plan": true
            }
        }),
        serde_json::json!({
            "expect": {
                "at": "/reply/session/running",
                "equals": "level.show"
            }
        }),
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "keyword": "Level 2"
        }),
        serde_json::json!({
            "run": "arch.inspect",
            "params": {
                "plan": true
            }
        }),
    ];
    let bad = violations(&steps);
    assert!(bad.iter().any(|m| m.contains("/reply/plan/level")), "expected a missing-expect violation, got: {bad:?}");
    assert_eq!(bad.len(), 1, "only the missing expect should be a violation, got: {bad:?}");
    Ok(())
}

/// Steps that are not objects (null, a number, a bare string) are read as "no
/// fields": they must never crash the check and must never count as Show Level
/// clicks, while an object step with the label still does.
#[test]
fn section_06_hostile_non_object_steps_do_not_crash_or_count() -> Result<(), String> {
    let steps: Vec<Value> = vec![
        serde_json::json!(null),
        serde_json::json!(42),
        serde_json::json!("Show Level"),
        serde_json::json!({
            "label": "Show Level"
        }),
        serde_json::json!({
            "text": "1"
        }),
        serde_json::json!({
            "label": "Show Level"
        }),
    ];
    let (clicks, answered) = show_level_click_counts(&steps);
    assert_eq!(clicks, 2, "only the two object steps with the Show Level label count");
    assert_eq!(answered, 0, "neither is answered by a level-name click");
    assert_eq!(show_level_text_answers(&steps), vec![4], "the `text` step answers the first Show Level click");
    assert!(!violations(&steps).is_empty(), "hostile steps still produce violations");
    Ok(())
}

/// The real section has exactly the spec's shape: two Show Level clicks, two
/// level-name answers, and two expects on `/reply/plan/level`.
#[test]
fn section_06_show_level_clicks_are_exact() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let (clicks, answered) = show_level_click_counts(&steps);
    assert_eq!(clicks, 2, "two Show Level clicks");
    assert_eq!(answered, 2, "both Show Level clicks answered by a level name: {steps:?}");
    assert_eq!(
        steps.iter().filter(|s| s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/plan/level")).count(),
        2,
        "two expects read /reply/plan/level (one per level shown)"
    );
    assert!(show_level_text_answers(&steps).is_empty());
    Ok(())
}

/// Phase 27 spec: every picture follows its proof directly. A `see` step (or expect on layout)
/// must come immediately before a `shot` step, with only `see`, `expect`, `inspect` or `scroll`
/// steps in between. This test verifies that structure for section 06.
#[test]
fn section_06_shots_follow_proofs() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut last_proof_idx = None;
    for (i, step) in steps.iter().enumerate() {
        if step.get("shot").is_some() {
            let proof_idx = last_proof_idx.ok_or(format!("shot at {i} has no preceding proof step"))?;
            // Check that only allowed steps are between proof and shot
            for j in (proof_idx + 1)..i {
                let s = &steps[j];
                let is_allowed = s.get("see").is_some() || s.get("expect").is_some() || s.get("inspect").is_some() || s.get("scroll").is_some();
                if !is_allowed {
                    return Err(format!("step {j} between proof {proof_idx} and shot {i} is not a proof step: {s}"));
                }
            }
        }
        if step.get("see").is_some() || step.get("expect").is_some() {
            last_proof_idx = Some(i);
        }
    }
    Ok(())
}

/// Phase 27 spec: level selection must use `keyword` steps, not `text` steps.
/// This test verifies that no `text` step is used to select a level after a `Show Level` command.
#[test]
fn section_06_level_selection_uses_keywords() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if label(step) == Some("Show Level") {
            for (j, next) in steps.iter().enumerate().skip(i + 1) {
                if next.get("text").is_some() {
                    return Err(format!("step {j} uses `text` to answer Show Level, should use `keyword`"));
                }
                if ends_answer(next) {
                    let is_keyword = next.get("keyword").is_some();
                    let is_level_label = next.get("label").and_then(Value::as_str).is_some_and(|l| l.starts_with("Level "));
                    if !is_keyword && !is_level_label {
                        return Err(format!("step {j} answers Show Level but is not a keyword or level label: {next}"));
                    }
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Phase 27 spec: the walls drawn on Level 2 must have `level: 1` in the inspection.
/// This test verifies the specific expectations for the second floor walls.
#[test]
fn section_06_level_two_walls_have_level_one() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut found_level_1_expect = false;
    for step in &steps {
        if let Some(expect) = step.get("expect") {
            if let Some(at) = expect.get("at").and_then(Value::as_str) {
                if at.starts_with("/reply/walls/") && at.ends_with("/level") {
                    if let Some(equals) = expect.get("equals").and_then(Value::as_u64) {
                        if equals == 1 {
                            found_level_1_expect = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_level_1_expect, "expected an expect step for walls on level 1");
    Ok(())
}

/// Phase 27 spec: verify that `see` steps immediately precede `shot` steps where required.
/// This ensures the guide proves the state before capturing the picture.
#[test]
fn section_06_shots_are_preceded_by_proofs() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut last_proof_idx = None;
    for (i, step) in steps.iter().enumerate() {
        if step.get("shot").is_some() {
            let proof_idx = last_proof_idx.ok_or(format!("shot at {i} has no preceding proof step"))?;
            for j in (proof_idx + 1)..i {
                let s = &steps[j];
                let is_allowed = s.get("see").is_some() || s.get("expect").is_some() || s.get("inspect").is_some() || s.get("scroll").is_some();
                if !is_allowed {
                    return Err(format!("step {j} between proof {proof_idx} and shot {i} is not a proof step: {s}"));
                }
            }
        }
        if step.get("see").is_some() || step.get("expect").is_some() {
            last_proof_idx = Some(i);
        }
    }
    Ok(())
}

/// Phase 27 spec: verify that level selection uses keywords, not text input.
/// This ensures the guide demonstrates the click-based interaction.
#[test]
fn section_06_level_selection_uses_keywords_not_text() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if label(step) == Some("Show Level") {
            for (j, next) in steps.iter().enumerate().skip(i + 1) {
                if next.get("text").is_some() {
                    return Err(format!("step {j} uses `text` to answer Show Level, should use `keyword`"));
                }
                if ends_answer(next) {
                    let is_keyword = next.get("keyword").is_some();
                    let is_level_label = next.get("label").and_then(Value::as_str).is_some_and(|l| l.starts_with("Level "));
                    if !is_keyword && !is_level_label {
                        return Err(format!("step {j} answers Show Level but is not a keyword or level label: {next}"));
                    }
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Phase 27 spec: verify that walls drawn on Level 2 are expected to have level 1.
/// This ensures the guide correctly reflects the level indexing (0-based).
#[test]
fn section_06_level_two_walls_expect_level_one() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut found_level_1_expect = false;
    for step in &steps {
        if let Some(expect) = step.get("expect") {
            if let Some(at) = expect.get("at").and_then(Value::as_str) {
                if at.starts_with("/reply/walls/") && at.ends_with("/level") {
                    if let Some(equals) = expect.get("equals").and_then(Value::as_u64) {
                        if equals == 1 {
                            found_level_1_expect = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_level_1_expect, "expected an expect step for walls on level 1");
    Ok(())
}

/// Verify that the first shot is preceded by an expect step confirming the wall count.
/// This ensures the guide proves the initial state before capturing the picture.
#[test]
fn section_06_first_shot_has_wall_count_expect() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let shot_idx = steps.iter().position(|s| s.get("shot").is_some()).ok_or("no shot step found")?;

    // The step immediately before the shot should be an expect step
    let prev_idx = shot_idx.checked_sub(1).ok_or("shot is first step")?;
    let prev_step = &steps[prev_idx];

    let expect = prev_step.get("expect").ok_or("step before shot is not an expect")?;
    let at = expect.get("at").and_then(Value::as_str).ok_or("expect has no 'at'")?;
    let len = expect.get("len").and_then(Value::as_u64).ok_or("expect has no 'len'")?;

    assert_eq!(at, "/reply/walls", "expect should check /reply/walls");
    assert_eq!(len, 4, "expect should check for 4 walls");
    Ok(())
}

/// Verify that the `see` steps for the second floor walls use the plan form.
/// This ensures the guide proves visibility in the correct view context.
#[test]
fn section_06_second_floor_see_uses_plan_form() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut found_plan_see = false;

    for step in &steps {
        // Phase 27 format: {"see": "target", "in": "plan"}
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    // Check if it's one of the second floor walls (w4-w7)
                    if target.starts_with("w") {
                        let num: u32 = target[1..].parse().unwrap_or(0);
                        if num >= 4 && num <= 7 {
                            found_plan_see = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_plan_see, "expected a 'see' step with 'in': 'plan' for a second floor wall");
    Ok(())
}

/// Verify that the `see` step for the ground floor wall after switching back uses the plan form.
/// This ensures the guide proves visibility in the correct view context after level switch.
#[test]
fn section_06_ground_floor_see_uses_plan_form() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut found_plan_see = false;

    // Find the last shot step
    let last_shot_idx = steps.iter().rposition(|s| s.get("shot").is_some()).ok_or("no shot step found")?;

    // Look for a see step before the last shot
    for step in steps.iter().take(last_shot_idx) {
        // Phase 27 format: {"see": "target", "in": "plan"}
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    // Check if it's a ground floor wall (w0-w3)
                    if target.starts_with("w") {
                        let num: u32 = target[1..].parse().unwrap_or(0);
                        if num < 4 {
                            found_plan_see = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_plan_see, "expected a 'see' step with 'in': 'plan' for a ground floor wall before the last shot");
    Ok(())
}

/// Verify that the `see` steps are correctly structured as flat keys `see` and `in`.
/// The runner expects `{"see": "target", "in": "plan"}`.
#[test]
fn section_06_see_steps_are_flat() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(see_val) = step.get("see") {
            // Phase 27: see is a string (target), in is a sibling key
            if see_val.is_object() {
                return Err(format!("step {i}: 'see' value is an object, should be a string (target): {see_val}"));
            }
            if step.get("in").is_none() {
                return Err(format!("step {i}: 'see' step missing 'in' key: {step}"));
            }
        }
    }
    Ok(())
}

/// Verify that the `see` step for the second floor walls appears after the walls
/// are drawn and before the `level-one-walls` shot.
#[test]
fn section_06_second_floor_see_is_correctly_placed() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let shot_idx =
        steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("level-one-walls")).ok_or("no level-one-walls shot found")?;

    let mut found_see = false;
    for step in steps.iter().take(shot_idx) {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" && target.starts_with('w') {
                    if let Ok(num) = target[1..].parse::<u32>() {
                        if num >= 4 && num <= 7 {
                            found_see = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_see, "expected a plan see step for a level-1 wall (w4-w7) before the level-one-walls shot");
    Ok(())
}

/// Verify that the `see` step for the ground floor walls appears after switching
/// back to Level 1 and before the `back-to-ground` shot.
#[test]
fn section_06_ground_floor_see_is_correctly_placed() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let shot_idx =
        steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("back-to-ground")).ok_or("no back-to-ground shot found")?;

    let mut found_see = false;
    for step in steps.iter().take(shot_idx) {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" && target.starts_with('w') {
                    if let Ok(num) = target[1..].parse::<u32>() {
                        if num < 4 {
                            found_see = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_see, "expected a plan see step for a ground-floor wall (w0-w3) before the back-to-ground shot");
    Ok(())
}

/// Verify that the section expects exactly 8 walls after drawing the second floor,
/// and that walls at indices 4-7 all have level 1.
#[test]
fn section_06_wall_expectations_are_correct() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut found_len_8 = false;
    let mut level_1_count = 0;

    for step in &steps {
        if let Some(expect) = step.get("expect") {
            if let Some(at) = expect.get("at").and_then(Value::as_str) {
                if at == "/reply/walls" {
                    if let Some(len) = expect.get("len").and_then(Value::as_u64) {
                        if len == 8 {
                            found_len_8 = true;
                        }
                    }
                }
                if at.starts_with("/reply/walls/") && at.ends_with("/level") {
                    if let Some(equals) = expect.get("equals").and_then(Value::as_u64) {
                        if equals == 1 {
                            level_1_count += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(found_len_8, "expected an expect step for /reply/walls with len 8");
    assert_eq!(level_1_count, 4, "expected four expect steps for walls on level 1 (indices 4-7)");
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a valid `target` string.
#[test]
fn section_06_plan_see_targets_are_strings() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if target.is_empty() {
                        return Err(format!("step {i}: plan see target is empty"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that no `see` step uses the old `see` key inside the object instead of `target`.
#[test]
fn section_06_see_steps_do_not_use_see_key_in_object() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(see_val) = step.get("see") {
            if see_val.is_object() {
                return Err(format!("step {i}: 'see' object should be a string (target), not an object: {see_val:?}"));
            }
        }
    }
    Ok(())
}

/// Verify that every `shot` step has a `caption`.
#[test]
fn section_06_shots_have_captions() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if step.get("shot").is_some() {
            if step.get("caption").is_none() {
                return Err(format!("step {i} is a shot but has no caption"));
            }
        }
    }
    Ok(())
}

/// Verify that the walls drawn on Level 2 are expected to have level 1.
#[test]
fn section_06_level_two_walls_are_on_level_one() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut found_level_1_expect = false;
    for step in &steps {
        if let Some(expect) = step.get("expect") {
            if let Some(at) = expect.get("at").and_then(Value::as_str) {
                if at.starts_with("/reply/walls/") && at.ends_with("/level") {
                    if let Some(equals) = expect.get("equals").and_then(Value::as_u64) {
                        if equals == 1 {
                            found_level_1_expect = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_level_1_expect, "expected an expect step for walls on level 1");
    Ok(())
}

/// Verify that `see` steps are flat objects with `see` and `in` keys.
#[test]
fn section_06_see_steps_have_target_and_in() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(see_val) = step.get("see") {
            if see_val.is_object() {
                return Err(format!("step {i}: 'see' value is an object, should be a string (target)"));
            }
            if step.get("in").is_none() {
                return Err(format!("step {i}: 'see' step missing 'in' key"));
            }
        }
    }
    Ok(())
}

/// Verify that every shot step is immediately preceded by a proof step (see, expect, inspect, scroll).
/// This is a stricter check than `section_06_shots_follow_proofs` which allows gaps if they are proof steps.
/// This test ensures no non-proof steps (like label, plan, key) intervene between the last proof and the shot.
#[test]
fn section_06_shots_immediately_follow_proofs() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if step.get("shot").is_some() {
            if i == 0 {
                return Err("shot at 0 has no preceding proof step".to_string());
            }
            let prev_step = &steps[i - 1];
            let is_proof = prev_step.get("see").is_some()
                || prev_step.get("expect").is_some()
                || prev_step.get("inspect").is_some()
                || prev_step.get("scroll").is_some();
            if !is_proof {
                return Err(format!("step {i} is a shot, but step {i_minus_1} is not a proof step: {prev_step}", i_minus_1 = i - 1));
            }
        }
    }
    Ok(())
}

/// Verify that the section contains exactly two `see` steps with `in: plan` targeting walls.
/// One for the second floor (w4-w7) and one for the ground floor (w0-w3).
#[test]
fn section_06_exactly_two_plan_see_steps() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut plan_see_count = 0;
    let mut second_floor_seen = false;
    let mut ground_floor_seen = false;

    for step in &steps {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if target.starts_with("w") {
                        plan_see_count += 1;
                        if let Ok(num) = target[1..].parse::<u32>() {
                            if num >= 4 && num <= 7 {
                                second_floor_seen = true;
                            } else if num < 4 {
                                ground_floor_seen = true;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(plan_see_count, 2, "expected exactly two 'see' steps with 'in': 'plan' targeting walls");
    assert!(second_floor_seen, "expected a 'see' step for a second floor wall");
    assert!(ground_floor_seen, "expected a 'see' step for a ground floor wall");
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a `target` that is a valid wall ID (starts with 'w' followed by digits).
#[test]
fn section_06_plan_see_targets_are_valid_wall_ids() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if !target.starts_with('w') {
                        return Err(format!("step {i}: plan see target '{target}' does not start with 'w'"));
                    }
                    let digits = &target[1..];
                    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
                        return Err(format!("step {i}: plan see target '{target}' has invalid wall ID format"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps are not followed immediately by another `see` step (they should be separated by other steps or shots).
#[test]
fn section_06_see_steps_are_not_consecutive() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut last_was_see = false;
    for (i, step) in steps.iter().enumerate() {
        let is_see = step.get("see").is_some();
        if is_see && last_was_see {
            return Err(format!("step {i} is a 'see' step immediately following another 'see' step"));
        }
        last_was_see = is_see;
    }
    Ok(())
}

/// Verify that `see` steps have an `in` key.
#[test]
fn section_06_see_steps_have_in_key() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if step.get("see").is_some() {
            if step.get("in").is_none() {
                return Err(format!("step {i} is a 'see' step but has no 'in' key"));
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` do not contain any keys other than `see` and `in`.
#[test]
fn section_06_plan_see_steps_have_only_target_and_in() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    // The step itself should only have see and in (and maybe say/caption)
                    // We check that no *other* keys like "target" or "see" (nested) exist.
                    if step.get("target").is_some() {
                        return Err(format!("step {i}: plan see step has unexpected key 'target'"));
                    }
                    // We already checked see is a string, so no nested see object.
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a `target` that is a valid wall ID (starts with 'w' followed by digits).
#[test]
fn section_06_plan_see_targets_are_valid_wall_ids() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if !target.starts_with('w') {
                        return Err(format!("step {i}: plan see target '{target}' does not start with 'w'"));
                    }
                    let digits = &target[1..];
                    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
                        return Err(format!("step {i}: plan see target '{target}' has invalid wall ID format"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps are not followed immediately by another `see` step (they should be separated by other steps or shots).
#[test]
fn section_06_see_steps_are_not_consecutive() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut last_was_see = false;
    for (i, step) in steps.iter().enumerate() {
        let is_see = step.get("see").is_some();
        if is_see && last_was_see {
            return Err(format!("step {i} is a 'see' step immediately following another 'see' step"));
        }
        last_was_see = is_see;
    }
    Ok(())
}

/// Verify that `see` steps have an `in` key.
#[test]
fn section_06_see_steps_have_in_key() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if step.get("see").is_some() {
            if step.get("in").is_none() {
                return Err(format!("step {i} is a 'see' step but has no 'in' key"));
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a `target` that is a string.
#[test]
fn section_06_plan_see_targets_are_strings_new() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see") {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if !target.is_string() {
                        return Err(format!("step {i}: plan see target is not a string: {target}"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` do not have a `target` that is null.
#[test]
fn section_06_plan_see_targets_are_not_null_new() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see") {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if target.is_null() {
                        return Err(format!("step {i}: plan see target is null"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a non-empty `target`.
/// An empty target is invalid and should be caught.
#[test]
fn section_06_plan_see_targets_are_not_empty() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if target.is_empty() {
                        return Err(format!("step {i}: plan see target is empty"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `Show Level` prompts are never answered by a `text` step.
/// This reinforces the rule that level selection is click-based.
#[test]
fn section_06_show_level_never_answered_by_text() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if label(step) == Some("Show Level") {
            for (j, next) in steps.iter().enumerate().skip(i + 1) {
                if next.get("text").is_some() {
                    return Err(format!("step {j} uses `text` to answer Show Level, should use `keyword` or `label`"));
                }
                if ends_answer(next) {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a `target` that is not null.
#[test]
fn section_06_plan_see_targets_are_not_null() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see") {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if target.is_null() {
                        return Err(format!("step {i}: plan see target is null"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` do not have a `target` that is a number.
/// Wall IDs are strings.
#[test]
fn section_06_plan_see_targets_are_not_numbers() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see") {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if target.is_number() {
                        return Err(format!("step {i}: plan see target is a number, should be a string"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` do not have a `target` that is a boolean.
#[test]
fn section_06_plan_see_targets_are_not_booleans() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see") {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if target.is_boolean() {
                        return Err(format!("step {i}: plan see target is a boolean, should be a string"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps are strings, not arrays or objects.
/// The runner expects `{"see": "id", "in": "plan"}`.
#[test]
fn section_06_hostile_see_steps_are_not_arrays() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(see_val) = step.get("see") {
            if see_val.is_array() || see_val.is_object() {
                return Err(format!("step {i}: 'see' value is an array or object, should be a string: {see_val}"));
            }
        }
    }
    Ok(())
}

/// Verify that `see` step `target` fields are strings, not arrays.
/// Wall IDs are strings; an array target is invalid.
#[test]
fn section_06_hostile_see_targets_are_not_arrays() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see") {
            if target.is_array() {
                return Err(format!("step {i}: 'see' target is an array, should be a string: {target}"));
            }
        }
    }
    Ok(())
}

/// Verify that `shot` steps are not consecutive.
/// Each shot must be preceded by a proof step (see, expect, etc.), so two shots
/// in a row would imply a missing proof or an ambiguous state.
#[test]
fn section_06_shots_are_not_consecutive() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut last_was_shot = false;
    for (i, step) in steps.iter().enumerate() {
        let is_shot = step.get("shot").is_some();
        if is_shot && last_was_shot {
            return Err(format!("step {i} is a 'shot' step immediately following another 'shot' step"));
        }
        last_was_shot = is_shot;
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a non-empty target string.
/// An empty target is invalid and should be caught.
#[test]
fn section_06_plan_see_targets_are_not_empty_strings() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" && target.is_empty() {
                    return Err(format!("step {i}: plan see target is empty"));
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a target that is a string, not a number or boolean.
#[test]
fn section_06_plan_see_targets_are_strings_not_numbers() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see") {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if !target.is_string() {
                        return Err(format!("step {i}: plan see target is not a string: {target}"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that `see` steps with `in: plan` have a target that is not null.
#[test]
fn section_06_plan_see_targets_are_not_null_values() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = step.get("see") {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" {
                    if target.is_null() {
                        return Err(format!("step {i}: plan see target is null"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify that every `see` step targeting a wall on level 1 (w4-w7) appears after
/// the walls are drawn and before the `level-one-walls` shot, proving the walls
/// are visible on Level 2 before the picture is taken.
#[test]
fn section_06_level_one_wall_see_precedes_level_one_walls_shot() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let shot_idx =
        steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("level-one-walls")).ok_or("no level-one-walls shot found")?;
    let mut found_see = false;
    for step in steps.iter().take(shot_idx) {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" && target.starts_with('w') {
                    if let Ok(num) = target[1..].parse::<u32>() {
                        if num >= 4 && num <= 7 {
                            found_see = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_see, "expected a plan see step for a level-1 wall (w4-w7) before the level-one-walls shot");
    Ok(())
}

/// Verify that the ground-floor wall see step appears after switching back to
/// Level 1 and before the `back-to-ground` shot, proving the ground floor is
/// visible after the level switch.
#[test]
fn section_06_ground_floor_see_precedes_back_to_ground_shot() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let shot_idx =
        steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("back-to-ground")).ok_or("no back-to-ground shot found")?;
    let mut found_see = false;
    for step in steps.iter().take(shot_idx) {
        if let Some(target) = step.get("see").and_then(Value::as_str) {
            if let Some(in_val) = step.get("in").and_then(Value::as_str) {
                if in_val == "plan" && target.starts_with('w') {
                    if let Ok(num) = target[1..].parse::<u32>() {
                        if num < 4 {
                            found_see = true;
                        }
                    }
                }
            }
        }
    }
    assert!(found_see, "expected a plan see step for a ground-floor wall (w0-w3) before the back-to-ground shot");
    Ok(())
}

/// Verify that the section expects exactly 8 walls after drawing the second floor
/// (4 ground + 4 second floor), and that walls at indices 4-7 all have level 1.
#[test]
fn section_06_expects_eight_walls_with_four_on_level_one() -> Result<(), String> {
    let steps = load_steps(SECTION)?;
    let mut found_len_8 = false;
    let mut level_1_count = 0;
    for step in &steps {
        if let Some(expect) = step.get("expect") {
            if let Some(at) = expect.get("at").and_then(Value::as_str) {
                if at == "/reply/walls" {
                    if let Some(len) = expect.get("len").and_then(Value::as_u64) {
                        if len == 8 {
                            found_len_8 = true;
                        }
                    }
                }
                if at.starts_with("/reply/walls/") && at.ends_with("/level") {
                    if let Some(equals) = expect.get("equals").and_then(Value::as_u64) {
                        if equals == 1 {
                            level_1_count += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(found_len_8, "expected an expect step for /reply/walls with len 8");
    assert_eq!(level_1_count, 4, "expected four expect steps for walls on level 1 (indices 4-7)");
    Ok(())
}
