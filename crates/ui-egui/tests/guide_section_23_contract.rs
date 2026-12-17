//! Contract tests for guide section 23.
//!
//! The section is data, so these tests check the parts the reader depends on: the fixed start,
//! no typed feature commands outside setup, proof after each tool click, picture names and the
//! finite plan points the driver receives.

use std::{collections::HashSet, fs, path::PathBuf};

use serde_json::Value;

const SECTION_PATH: &str = "../../docs/arch3d/guide/sections/23-sun-and-lighting/section.json";
const TITLE: &str = "Sun, lights and the look of a view";
const REFERENCE: &str = "Chief Architect X18 Reference Manual: 3D Rendering (CHIEF-REFERENCE.md section 7.3)";

fn load_section() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(SECTION_PATH);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => panic!("cannot read guide section {}: {err}", path.display()),
    };
    match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(err) => panic!("cannot parse guide section {}: {err}", path.display()),
    }
}

fn steps<'a>(section: &'a Value) -> &'a [Value] {
    section.get("steps").and_then(Value::as_array).map(|items| items.as_slice()).unwrap_or(&[])
}

fn is_setup(step: &Value) -> bool {
    step.get("setup").and_then(Value::as_bool).unwrap_or(false)
}

fn run_id(step: &Value) -> Option<&str> {
    step.get("run").and_then(Value::as_str)
}

fn key_name(step: &Value) -> Option<&str> {
    step.get("key").and_then(Value::as_str)
}

fn label_name(step: &Value) -> Option<&str> {
    step.get("label").and_then(Value::as_str)
}

fn has_gap(step: &Value) -> bool {
    step.get("gap").and_then(Value::as_str).is_some()
}

fn is_read_only(run: &str) -> bool {
    run.ends_with(".inspect")
}

fn forbidden_outside_setup(run: &str) -> bool {
    run.contains("render") || run.contains("export") || run.contains("plot") || run.contains("library.install")
}

fn shot_name(step: &Value) -> Option<&str> {
    step.get("shot").and_then(Value::as_str)
}

fn caption(step: &Value) -> Option<&str> {
    step.get("caption").and_then(Value::as_str)
}

fn has_see(step: &Value) -> bool {
    step.get("see").is_some()
}

fn plan_point(step: &Value) -> Option<&[Value]> {
    step.get("plan").and_then(Value::as_array).map(Vec::as_slice)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64()
}

fn is_finite(value: f64) -> bool {
    value.is_finite()
}

fn is_lower_shot_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[test]
fn section_23_uses_the_standard_start_and_no_typed_feature_commands() {
    let section = load_section();
    let all_steps = steps(&section);

    assert_eq!(section.get("title").and_then(Value::as_str), Some(TITLE));
    assert_eq!(section.get("reference").and_then(Value::as_str), Some(REFERENCE));
    assert!(section.get("summary").and_then(Value::as_str).map(|s| s.chars().count() >= 40).unwrap_or(false));
    assert!(all_steps.len() >= 12, "section 23 is too short to teach the job");

    assert_eq!(all_steps.first().and_then(run_id), Some("home.new"));
    assert_eq!(all_steps.get(1).and_then(key_name), Some("Escape"));
    assert_eq!(all_steps.get(2).and_then(key_name), Some("Escape"));
    assert_eq!(all_steps.get(3).and_then(run_id), Some("wall"));

    for step in all_steps {
        if is_setup(step) {
            continue;
        }
        assert!(!has_gap(step), "section 23 holds no gap steps");
        if let Some(run) = run_id(step) {
            assert!(is_read_only(run), "outside setup, {run} must be read-only");
            assert!(!forbidden_outside_setup(run), "outside setup, {run} must not open files or render");
        }
    }
}

#[test]
fn section_23_proves_every_mouse_tool_click() {
    let section = load_section();
    let all_steps = steps(&section);
    let tools = [("Site Location", "site"), ("Sun", "sun"), ("Light Set", "lightset"), ("Render Look", "look")];
    let mut checked = 0;

    for (index, step) in all_steps.iter().enumerate() {
        if is_setup(step) {
            continue;
        }
        let Some(label) = label_name(step) else {
            continue;
        };
        let Some((_, command)) = tools.iter().find(|(tool, _)| *tool == label) else {
            continue;
        };

        let inspect = all_steps.get(index + 1);
        assert!(inspect.and_then(|s| s.get("inspect")).and_then(Value::as_bool) == Some(true), "tool click {label} is not followed by ui.inspect");

        let proof = all_steps.get(index + 2);
        assert_eq!(
            proof.and_then(|s| s.get("expect")).and_then(|e| e.get("at")).and_then(Value::as_str),
            Some("/reply/session/running"),
            "tool click {label} does not prove the running command"
        );
        assert_eq!(
            proof.and_then(|s| s.get("expect")).and_then(|e| e.get("equals")).and_then(Value::as_str),
            Some(*command),
            "tool click {label} proves the wrong running command"
        );
        checked += 1;
    }

    assert!(checked >= 4, "section 23 must prove all four mouse tools");
}

#[test]
fn section_23_shots_have_unique_readable_names_and_a_preceding_see() {
    let section = load_section();
    let all_steps = steps(&section);
    let mut names = HashSet::new();
    let mut last_shot: Option<usize> = None;
    let mut shot_count = 0;

    for (index, step) in all_steps.iter().enumerate() {
        if is_setup(step) || shot_name(step).is_none() {
            continue;
        }

        let name = shot_name(step).expect("checked above");
        assert!(is_lower_shot_name(name), "shot name {name} is not lower-case");
        assert!(names.insert(name), "shot name {name} is used twice");
        assert!(caption(step).map(|c| c.chars().count() >= 12).unwrap_or(false), "shot {name} has no readable caption");

        if let Some(previous) = last_shot {
            assert!(all_steps[previous + 1..=index].iter().any(has_see), "shot {name} has no see proving its subject");
        }

        last_shot = Some(index);
        shot_count += 1;
    }

    assert!(shot_count >= 3, "section 23 needs at least three shots");
}

#[test]
fn section_23_plan_points_are_finite_and_inside_the_plan_window() {
    let section = load_section();

    for step in steps(&section) {
        if is_setup(step) {
            continue;
        }
        let Some(point) = plan_point(step) else {
            continue;
        };

        assert_eq!(point.len(), 2, "plan clicks must be [x, y]");
        let x = number(&point[0]).expect("checked length above");
        let y = number(&point[1]).expect("checked length above");
        assert!(is_finite(x) && is_finite(y), "plan click is non-finite");
        assert!((6.0..=18.0).contains(&x), "plan click x={x} is outside the panel");
        assert!((1.0..=17.0).contains(&y), "plan click y={y} is outside the panel");
    }
}
