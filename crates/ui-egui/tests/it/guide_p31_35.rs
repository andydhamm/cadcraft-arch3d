//! The phase-31 guide section for opening types, schedule grouping and plan mark tags.

use serde_json::{Value, json};

#[path = "../support/temp_dir.rs"]
mod temp_dir;
#[path = "../support/ui_runner.rs"]
mod ui_runner;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/35-types-and-marks/section.json");

/// Reads the phase-31 section file.
fn read_section() -> Value {
    let text = std::fs::read_to_string(SECTION).expect("read the phase-31 section");
    serde_json::from_str(&text).expect("parse the phase-31 section")
}

/// The section's `steps` list.
fn steps(section: &Value) -> Vec<Value> {
    section.get("steps").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Trims a command id the way the guide rule does: decoration off, case folded.
fn command_id(name: &str) -> String {
    name.trim().trim_start_matches(['_', '.', '\'', '-']).trim_end_matches('.').to_lowercase()
}

/// Why a setup step runs something the phase-31 section teaches, or None when it does not.
fn setup_break(step: &Value) -> Option<String> {
    if step.get("setup") != Some(&json!(true)) {
        return None;
    }
    let params = step.get("params").cloned().unwrap_or_default();
    if let Some(id) = step.get("run").and_then(Value::as_str) {
        let id = command_id(id);
        let type_param = ["mark", "operation", "leaves", "leaf", "projection", "sashes"].iter().any(|key| params.get(*key).is_some());
        if matches!(id.as_str(), "door" | "window" | "garagedoor") && type_param {
            return Some(format!("setup runs {id} with a type param"));
        }
        if matches!(id.as_str(), "schedule" | "schedule.edit") && params.get("group").is_some() {
            return Some(format!("setup runs {id} with group"));
        }
        if matches!(id.as_str(), "planview" | "planview.edit") && has_marks(&params) {
            return Some(format!("setup runs {id} with labels.marks"));
        }
    }
    if let Some(control) = step.get("control").and_then(Value::as_str) {
        match control {
            "engine.execute" | "command" | "ui.menu.invoke" => {
                let id = params.get("command").or_else(|| params.get("id")).and_then(Value::as_str).map(command_id);
                return id.and_then(|id| setup_command_break(id, &params));
            }
            "cmdline.input" | "cmdline.script" => {
                let text = params.get("text").and_then(Value::as_str).unwrap_or_default();
                return text
                    .lines()
                    .filter_map(|line| line.split_whitespace().next())
                    .map(command_id)
                    .find_map(|id| setup_command_break(id, &Value::Null));
            }
            _ => {}
        }
    }
    None
}

/// Whether `params` carries the nested `labels.marks` flag.
fn has_marks(params: &Value) -> bool {
    params.get("labels").and_then(Value::as_object).is_some_and(|labels| labels.contains_key("marks"))
}

/// The phase-31 setup rule for one resolved command id.
fn setup_command_break(id: String, params: &Value) -> Option<String> {
    let type_param = ["mark", "operation", "leaves", "leaf", "projection", "sashes"].iter().any(|key| params.get(*key).is_some());
    if matches!(id.as_str(), "door" | "window" | "garagedoor") && type_param {
        return Some(format!("setup runs {id} with a type param"));
    }
    if matches!(id.as_str(), "schedule" | "schedule.edit") && params.get("group").is_some() {
        return Some(format!("setup runs {id} with group"));
    }
    if matches!(id.as_str(), "planview" | "planview.edit") && has_marks(params) {
        return Some(format!("setup runs {id} with labels.marks"));
    }
    None
}

/// Whether a step carries a `gap` note. The guide holds none.
fn has_gap(step: &Value) -> bool {
    step.get("gap").is_some()
}

/// The interface steps the reader does, of the kinds the guide counts.
fn interface_steps(steps: &[Value]) -> Vec<&Value> {
    steps
        .iter()
        .filter(|step| step.get("setup") != Some(&json!(true)))
        .filter(|step| matches!(step.get("label"), Some(Value::String(_))) || step.get("plan").is_some() || step.get("drag").is_some())
        .collect()
}

#[test]
fn guide_p31_section_follows_phase_31_rules() {
    let section = read_section();
    let all_steps = steps(&section);
    assert_eq!(section.get("measurement"), Some(&json!("metric")));
    assert_eq!(section.get("rules"), Some(&json!(29)));
    assert!(all_steps.len() <= 30, "the phase-31 section is too long: {} steps", all_steps.len());
    assert!(all_steps.iter().filter(|step| step.get("shot").is_some()).count() >= 3);
    assert!(all_steps.iter().filter(|step| step.get("expect").is_some()).count() >= 3);
    assert!(interface_steps(&all_steps).len() >= 3, "the section has too few interface steps for the reader");
    assert!(all_steps.iter().all(|step| !has_gap(step)), "the section carries a gap step; the guide holds none");
    // The setup ends at the door schedule; everything after it is done through the interface, so no
    // step outside setup runs a command that is not a probe.
    for step in all_steps.iter().skip_while(|step| step.get("setup") == Some(&json!(true))) {
        if let Some(id) = step.get("run").and_then(Value::as_str) {
            assert_eq!(command_id(id), "arch.inspect", "a step outside setup runs {id}");
        }
    }
    // The three things the section teaches are all present: the mark typed into the Door tool, the
    // schedule grouped by type, and the plan view's mark tags.
    assert!(all_steps.iter().any(|step| step.get("text").and_then(Value::as_str) == Some("D112101")), "the section never types the mark");
    assert!(all_steps.iter().any(|step| step.get("params").is_some_and(|p| p.get("schedules").is_some())), "the section never reads the schedules");
    assert!(
        all_steps.iter().any(|step| step.get("params").is_some_and(|p| p.get("planLabels").is_some())),
        "the section never reads the plan labels"
    );
    for step in &all_steps {
        if let Some(why) = setup_break(step) {
            panic!("{why}");
        }
    }

    // `expect` steps are guide-test assertions and `shot` steps need a renderer this test does not
    // drive (the guide test is the one that takes and judges the pictures); replay the rest.
    let runner_steps: Vec<Value> = all_steps.into_iter().filter(|step| step.get("expect").is_none() && step.get("shot").is_none()).collect();
    let script = json!({
        "size": [1600, 900],
        "render": false,
        "measurement": section.get("measurement").cloned().unwrap_or_else(|| json!("metric")),
        "steps": runner_steps,
    });
    let result = match ui_runner::run_script(&script, None) {
        Ok(result) => result,
        Err(error) => panic!("the phase-31 guide section did not replay: {error}"),
    };
    let results = result["steps"].as_array().expect("step results");
    assert_eq!(results.len(), runner_steps.len());
    for (index, result) in results.iter().enumerate() {
        assert_eq!(result["ok"], true, "step {index} was refused: {}", result["error"]);
    }
}
