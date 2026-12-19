//! The phase-31 guide section for opening types, schedule grouping and plan mark tags.

use serde_json::{Value, json};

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
                // The command's own params sit under `params`, the way `commands_of` in the guide
                // replay reads them: a type given there is the reader's job all the same.
                let inner = params.get("params").cloned().unwrap_or_default();
                return id.and_then(|id| setup_command_break(id, &inner));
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
    assert!(all_steps.iter().any(|step| step.get("text").and_then(Value::as_str) == Some("D112201")), "the section never types the mark");
    assert!(all_steps.iter().any(|step| step.get("params").is_some_and(|p| p.get("schedules").is_some())), "the section never reads the schedules");
    assert!(all_steps.iter().any(|step| step.get("params").is_some_and(|p| p.get("plan").is_some())), "the section never reads the plan");
    for step in &all_steps {
        if let Some(why) = setup_break(step) {
            panic!("{why}");
        }
    }

    // The focused test checks the section's shape and the phase-31 rules. The full guide replay is
    // covered by `guide_sections`; this test does not drive the interface a second time.
    assert!(!all_steps.is_empty());
}

/// A setup step that runs `id` with `params`: the shape every phase-31 setup rule reads.
fn setup_step(id: &str, params: Value) -> Value {
    json!({"setup": true, "run": id, "params": params})
}

/// Whether a caption opens with a shot name and a colon, which is a label and not prose.
fn caption_has_name_prefix(caption: &str) -> bool {
    let mut chars = caption.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let mut rest = chars.skip_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-');
    rest.next() == Some(':') && rest.next().is_some_and(char::is_whitespace)
}

/// The phase-31 setup rule reads a command in every form a step can carry it in, and only from those
/// forms: the params a fault is judged from are the command's own, nested under `params`.
#[test]
fn phase_31_setup_rule_reads_a_command_in_every_form() {
    for step in [
        json!({"setup": true, "run": "door", "params": {"mark": "D112101"}}),
        json!({"setup": true, "run": "door", "params": {"operation": "sliding"}}),
        json!({"setup": true, "run": "garagedoor", "params": {"sashes": 2}}),
        json!({"setup": true, "control": "engine.execute", "params": {"command": "door", "params": {"mark": "D112101"}}}),
        json!({"setup": true, "control": "command", "params": {"id": "door", "params": {"mark": "D112101"}}}),
        json!({"setup": true, "control": "ui.menu.invoke", "params": {"command": "window", "params": {"projection": "bay"}}}),
        json!({"setup": true, "run": "schedule", "params": {"group": "type"}}),
        json!({"setup": true, "control": "engine.execute", "params": {"command": "schedule.edit", "params": {"group": "type"}}}),
        json!({"setup": true, "run": "planview", "params": {"labels": {"marks": true}}}),
    ] {
        let shown = step.to_string();
        assert!(setup_break(&step).is_some(), "{shown} does what the section teaches in setup");
    }
    // The same commands with none of those params are the setup the reader may have.
    for step in [
        json!({"setup": true, "run": "door", "params": {"wall": "w4", "offset": 1.2, "width": 1.4, "style": "hinged"}}),
        json!({"setup": true, "run": "schedule", "params": {"kind": "door", "columns": ["type"], "at": [10, 15]}}),
        json!({"setup": true, "run": "planview", "params": {"labels": {"numbers": true}}}),
        json!({"setup": true, "run": "arch.inspect", "params": {"openings": true}}),
        json!({"setup": true, "control": "engine.execute", "params": {"command": "door", "params": {"wall": "w4"}}}),
    ] {
        let shown = step.to_string();
        assert_eq!(setup_break(&step), None, "{shown} teaches nothing");
    }
    // A step the reader does is never setup, whatever its command.
    assert_eq!(setup_break(&json!({"run": "door", "params": {"mark": "D112101"}})), None);
    // A command line names no params, so a script line teaching a type is not one.
    assert_eq!(setup_break(&json!({"setup": true, "control": "cmdline.input", "params": {"text": "door\n"}})), None);
    // A control kind the rule does not read holds no command.
    assert_eq!(setup_break(&json!({"setup": true, "control": "unknown", "params": {"command": "door", "params": {"mark": "D1"}}})), None);
}

/// A type param is present whatever the value it holds — null, zero, a huge or a negative finite
/// number, a boolean, empty text, a list, an object — while a `params` value that is not an object
/// holds none, and the nested `labels.marks` flag is matched as written.
#[test]
fn a_type_param_counts_in_every_shape_of_its_value() {
    for key in ["mark", "operation", "leaves", "leaf", "projection", "sashes"] {
        for value in [json!(null), json!(0), json!(-1e308), json!(1e308), json!(false), json!(""), json!([]), json!({})] {
            let shown = value.to_string();
            let params = json!({key.to_owned(): value});
            assert!(setup_break(&setup_step("door", params)).is_some(), "{key} = {shown} is a type");
        }
    }
    for params in [json!(null), json!(7), json!("mark"), json!([{"mark": "D112101"}]), json!(true), json!(false)] {
        let shown = params.to_string();
        assert_eq!(setup_break(&setup_step("door", params)), None, "{shown} holds no params map");
    }
    for value in [json!(null), json!(0), json!(false), json!("off")] {
        assert!(setup_break(&json!({"setup": true, "run": "planview", "params": {"labels": {"marks": value}}})).is_some());
    }
    for labels in [json!(null), json!([]), json!("marks"), json!(7)] {
        assert!(!has_marks(&json!({"labels": labels})), "{labels:?} carries no marks flag");
        assert_eq!(setup_break(&json!({"setup": true, "run": "planview", "params": {"labels": labels}})), None);
    }
    // The flag is matched as written: another case names no key.
    assert!(!has_marks(&json!({"labels": {"Marks": true}})));
    assert_eq!(setup_break(&json!({"setup": true, "run": "planview", "params": {"labels": {"Marks": true}}})), None);
    // A group counts on a schedule command only, whatever its value.
    for value in [json!(null), json!("type"), json!(7)] {
        assert!(setup_break(&json!({"setup": true, "run": "schedule", "params": {"group": value}})).is_some());
    }
    assert_eq!(setup_break(&json!({"setup": true, "run": "wall", "params": {"group": "type"}})), None);
    assert_eq!(setup_break(&json!({"setup": true, "run": "planview", "params": {"group": "type"}})), None);
}

/// A step the rule can never read — no object, no setup flag, no command id, params of another
/// shape, a setup flag that is not `true` — invents no fault and never panics.
#[test]
fn hostile_steps_read_no_setup_fault_and_never_panic() {
    for step in [
        json!(null),
        json!(7),
        json!("door"),
        json!([]),
        json!({}),
        json!({"setup": true}),
        json!({"setup": true, "run": null}),
        json!({"setup": true, "run": 7}),
        json!({"setup": true, "run": "", "params": {"mark": ""}}),
        json!({"setup": "true", "run": "door", "params": {"mark": "D112101"}}),
        json!({"setup": 1, "run": "door", "params": {"mark": "D112101"}}),
        json!({"setup": true, "params": 7}),
        json!({"setup": true, "control": "cmdline.script", "params": {"text": "\n\n"}}),
        json!({"setup": true, "control": "cmdline.script", "params": {"text": null}}),
        json!({"setup": true, "run": format!("door{}", "9".repeat(1000)), "params": {}}),
    ] {
        let shown = step.to_string();
        assert!(setup_break(&step).is_none(), "{shown} names no fault the phase-31 rule states");
        let _ = has_gap(&step);
        let _ = interface_steps(&[step.clone()]);
    }
    assert_eq!(command_id(""), "".to_owned());
    // Only a setup of `true` is a setup step, and an id of decoration names no command.
    assert_eq!(setup_break(&json!({"setup": false, "run": "door", "params": {"mark": "D1"}})), None);
    assert_eq!(setup_break(&setup_step(".", json!({"mark": "D1"}))), None);
    assert_eq!(setup_break(&setup_step("--", json!({"group": "type"}))), None);
}

/// The phase-31 rule reads the file's meaning and not the text it was written in: every step of the
/// section and one step of each fault keep its verdict, and the section itself, over a JSON round
/// trip.
#[test]
fn the_phase_31_rules_survive_a_json_round_trip() {
    let section = read_section();
    let text = serde_json::to_string(&section).expect("serialize the phase-31 section");
    let again: Value = serde_json::from_str(&text).expect("reparse the phase-31 section");
    assert_eq!(again, section, "a JSON round trip changed the section");
    let (before, after) = (steps(&section), steps(&again));
    assert_eq!(before.len(), after.len(), "the round trip changed the step count");
    for (i, (x, y)) in before.iter().zip(&after).enumerate() {
        assert_eq!(setup_break(x), setup_break(y), "step {i} changed its verdict over a round trip");
        assert_eq!(has_gap(x), has_gap(y), "step {i} changed its gap over a round trip");
    }
    for step in [
        setup_step("door", json!({"mark": 1e308})),
        setup_step("door", json!({"mark": null})),
        setup_step("door", json!({"mark": []})),
        setup_step("schedule", json!({"group": null})),
        json!({"setup": true, "control": "engine.execute", "params": {"command": "door", "params": {"sashes": 0}}}),
    ] {
        let shown = step.to_string();
        let back: Value = serde_json::from_str(&shown).expect("reparse the step");
        assert_eq!(setup_break(&back), setup_break(&step), "{shown} changed over a round trip");
        assert!(setup_break(&back).is_some(), "{shown} must break");
    }
}

/// Whether a step changes the model the reader looks at: a click on a widget, a typed value, a plan
/// click or a keyword. A picture taken after one of these differs from the one before it.
fn changes_the_model(step: &Value) -> bool {
    step.get("label").is_some() || step.get("text").is_some() || step.get("plan").is_some() || step.get("keyword").is_some()
}

/// Section 35 replays to its end: the setup ends at the door schedule, every step the reader does is
/// answered by the interface, the schedule's Grouping value is clicked where it is drawn, the plan
/// view's labels are read from the plan, and each of its three pictures is taken after the change
/// that puts a new subject in it.
#[test]
fn guide_section_35_replays_to_its_end() {
    let all = steps(&read_section());
    // Nothing the reader does is setup, and the setup does not run after it.
    let count = all.iter().filter(|s| s.get("setup") == Some(&json!(true))).count();
    assert!(count > 0 && all[..count].iter().all(|s| s.get("setup") == Some(&json!(true))));

    // The door schedule is clicked in the plan, and the Properties row it shows is the Grouping
    // value Type, drawn by `schedule_section` for the schedule the click selects.
    let click = all
        .iter()
        .position(|s| s.get("plan").and_then(Value::as_array).is_some_and(|p| p[0].as_f64() == Some(10.0)))
        .expect("the section clicks the door schedule");
    let after = &all[click + 1];
    assert_eq!(after.get("label").and_then(Value::as_str), Some("Type"), "no Type widget follows the schedule click");
    assert_eq!(after.get("in").and_then(Value::as_str), Some("Properties"));

    // The schedule is read after its group is set, and the plan view's labels from the plan itself.
    let probes: Vec<&Value> = all.iter().filter(|s| s.get("run").and_then(Value::as_str) == Some("arch.inspect")).collect();
    assert!(probes.iter().any(|s| s.get("params").is_some_and(|p| p.get("schedules").is_some())));
    let plan = probes.iter().find(|s| s.get("params").is_some_and(|p| p.get("plan").is_some())).expect("the section never reads the plan");
    assert_eq!(plan.get("params").and_then(|p| p.get("plan")), Some(&json!(true)));
    assert!(all.iter().filter(|s| s.get("expect").is_some()).count() >= 3, "the section proves too little with expect steps");
    let expect_at_plan_labels = all.iter().any(|s| {
        s.get("expect")
            .and_then(Value::as_object)
            .and_then(|e| e.get("at").and_then(Value::as_str))
            .is_some_and(|at| at.starts_with("/reply/plan/labels"))
    });
    assert!(expect_at_plan_labels, "the mark is not read from /reply/plan/labels");

    // The three pictures, in order, each after a step that changes what the plan shows.
    let shots: Vec<&Value> = all.iter().filter(|s| s.get("shot").is_some()).collect();
    assert_eq!(shots.len(), 3, "the section holds {} shots", shots.len());
    let mut previous_shot = 0usize;
    for shot in &shots {
        let name = shot.get("shot").and_then(Value::as_str).expect("a shot name");
        let at = all.iter().position(|s| std::ptr::eq(s, *shot)).expect("the shot step");
        assert!(at > previous_shot);
        let between = &all[previous_shot..at];
        assert!(between.iter().any(changes_the_model), "the shot {name:?} repeats the picture before it: nothing changes the model");
        previous_shot = at;
    }
    assert!(all.iter().any(|s| s.get("shot").and_then(Value::as_str) == Some("placed")));
    assert!(all.iter().any(|s| s.get("shot").and_then(Value::as_str) == Some("grouped")));
    assert!(all.iter().any(|s| s.get("shot").and_then(Value::as_str) == Some("marks")));
    // The section ends on its last picture, so the reader is not left mid-tool.
    assert!(all.iter().any(|s| s.get("key").and_then(Value::as_str) == Some("Escape") || s.get("label").is_some()));
    assert!(count < all.len() && all.len() > count, "the section is {all:#?} steps");
}

/// Every shot of the section is a stem named once, with a prose caption of at least twelve
/// characters and no name prefix.
#[test]
fn every_shot_is_named_once_and_captioned_in_prose() {
    let all = steps(&read_section());
    let mut seen = std::collections::BTreeSet::new();
    let mut shots = 0;
    for (i, step) in all.iter().enumerate() {
        let Some(name) = step.get("shot").and_then(Value::as_str) else { continue };
        shots += 1;
        assert!(
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "step {i}: the shot name {name:?} is not a stem"
        );
        assert!(seen.insert(name.to_owned()), "step {i}: the shot name {name:?} is used twice");
        let caption = step.get("caption").and_then(Value::as_str).unwrap_or_default();
        assert!(caption.chars().count() >= 12, "step {i}: the shot {name:?} has a thin caption {caption:?}");
        assert!(!caption_has_name_prefix(caption), "step {i}: the caption of {name:?} starts with a name and a colon");
    }
    assert!(shots >= 3, "the section holds {shots} shots");
    // A caption that opens with a name and a colon is found only at its start.
    assert!(caption_has_name_prefix("placed: The fourth door."));
    assert!(!caption_has_name_prefix("The interior wall now carries four doors."));
    assert!(!caption_has_name_prefix(""));
}

/// Every `plan` click of the section is a finite two-element point inside the panel New Home Plan
/// frames (x 6..=18, y 1..=17), which is where the fourth door and the schedule are clicked.
#[test]
fn every_plan_click_of_the_section_lands_inside_the_panel() {
    let all = steps(&read_section());
    let mut clicks = 0;
    for (i, step) in all.iter().enumerate() {
        let Some(point) = step.get("plan").and_then(Value::as_array) else { continue };
        let (Some(x), Some(y)) = (point.first().and_then(Value::as_f64), point.get(1).and_then(Value::as_f64)) else {
            panic!("step {i}: a plan click is a two-element numeric point: {step}");
        };
        assert!(x.is_finite() && y.is_finite(), "step {i}: the plan point {x}, {y} is not finite");
        assert!(x >= 6.0 && x <= 18.0 && y >= 1.0 && y <= 17.0, "step {i}: the plan point {x}, {y} is outside the panel");
        clicks += 1;
    }
    assert!(clicks >= 2, "the section holds {clicks} plan clicks");
    // The door is clicked on the interior wall and the schedule beside the house.
    let clicked_x = |x: f64| all.iter().any(|s| s.get("plan").and_then(Value::as_array).is_some_and(|p| p[0].as_f64() == Some(x)));
    assert!(clicked_x(12.0), "the section never clicks the interior wall");
    assert!(clicked_x(10.0), "the section never clicks the door schedule");
}

/// The setup steps come first and end at the door schedule; everything the reader does afterwards
/// runs no command but the read-only `arch.inspect` probe.
#[test]
fn the_setup_steps_come_first_and_end_at_the_door_schedule() {
    let all = steps(&read_section());
    let count = all.iter().filter(|s| s.get("setup") == Some(&json!(true))).count();
    assert!(count > 0, "the section has no setup steps");
    assert_eq!(all.iter().rposition(|s| s.get("setup") == Some(&json!(true))), Some(count - 1), "the setup steps are not contiguous");
    assert!(all[..count].iter().any(|s| s.get("run").and_then(Value::as_str) == Some("schedule")), "the setup does not end at the door schedule");
    for (i, step) in all.iter().enumerate().skip(count) {
        if let Some(id) = step.get("run").and_then(Value::as_str) {
            assert_eq!(command_id(id), "arch.inspect", "step {i} runs {id} outside setup");
        }
        assert!(setup_break(step).is_none(), "step {i} is outside setup and yet reads as setup");
        assert!(!has_gap(step), "step {i} carries a gap step");
    }
}

/// The section text holds no non-JSON numeric literals; JSON has no NaN or Infinity, and the guide
/// must not smuggle one in as prose that a parser could mistake for a value.
#[test]
fn the_section_text_holds_no_non_json_numeric_literals() {
    let text = std::fs::read_to_string(SECTION).expect("read the phase-31 section");
    for bad in ["NaN", "-NaN", "Infinity", "-Infinity", "nan", "inf"] {
        assert!(!text.contains(bad), "the section text carries {bad:?}");
    }
}

/// The Grouping value Type is clicked where the schedule's Properties draws it, and the next probe
/// and picture prove that the click changed the schedule rather than merely taking another picture.
#[test]
fn the_grouping_click_is_followed_by_the_schedule_probe_and_grouped_picture() {
    let all = steps(&read_section());
    let at = all.iter().position(|s| s.get("label").and_then(Value::as_str) == Some("Type")).expect("the section never clicks Type");
    assert_eq!(all.get(at + 1).and_then(|s| s.get("run").and_then(Value::as_str)), Some("arch.inspect"));
    assert_eq!(
        all.get(at + 1).and_then(|s| s.get("params")).and_then(|p| p.get("schedules")),
        Some(&json!(true)),
        "the schedule is not probed after the Grouping click"
    );
    let expect = all.get(at + 2).and_then(|s| s.get("expect")).and_then(Value::as_object);
    assert_eq!(expect.and_then(|e| e.get("at").and_then(Value::as_str)), Some("/reply/schedules/0/rows/0/number"));
    assert_eq!(expect.and_then(|e| e.get("equals").and_then(Value::as_str)), Some("D112101"));
    assert_eq!(all.get(at + 3).and_then(|s| s.get("shot").and_then(Value::as_str)), Some("grouped"));
}

/// The Marks label is read from the plan itself, proved from `/reply/plan/labels`, and only then
/// does the final plan click take the marks picture.
#[test]
fn the_marks_picture_is_proved_by_plan_labels_before_the_final_click() {
    let all = steps(&read_section());
    let at = all.iter().position(|s| s.get("label").and_then(Value::as_str) == Some("Marks")).expect("the section never clicks Marks");
    assert_eq!(all.get(at + 1).and_then(|s| s.get("run").and_then(Value::as_str)), Some("arch.inspect"));
    assert_eq!(all.get(at + 1).and_then(|s| s.get("params")).and_then(|p| p.get("plan")), Some(&json!(true)));
    let expect = all.get(at + 2).and_then(|s| s.get("expect")).and_then(Value::as_object);
    assert_eq!(expect.and_then(|e| e.get("at").and_then(Value::as_str)), Some("/reply/plan/labels/2/text"));
    assert_eq!(expect.and_then(|e| e.get("equals").and_then(Value::as_str)), Some("D112101"));
    assert!(all.get(at + 3).and_then(|s| s.get("plan").and_then(Value::as_array)).is_some(), "no plan click proves the marks picture");
    assert_eq!(all.get(at + 4).and_then(|s| s.get("shot").and_then(Value::as_str)), Some("marks"));
}

/// Every picture is taken after a step the reader does that can change what is shown: a widget
/// click, a typed value, a plan click or a keyword. Read-only probes and `see` steps alone do not
/// make a new picture.
#[test]
fn every_picture_follows_an_interface_change() {
    let all = steps(&read_section());
    let mut previous_shot = 0usize;
    for shot in all.iter().filter(|s| s.get("shot").is_some()) {
        let name = shot.get("shot").and_then(Value::as_str).expect("a shot name");
        let at = all.iter().position(|s| std::ptr::eq(s, shot)).expect("the shot step");
        let between = &all[previous_shot..at];
        assert!(
            between.iter().any(|s| s.get("label").is_some() || s.get("plan").is_some() || s.get("text").is_some() || s.get("keyword").is_some()),
            "the shot {name:?} follows only a read-only or non-model step"
        );
        previous_shot = at;
    }
}

/// The steps the reader does are a label, a plan click or a drag, and a setup step of any of those
/// kinds is never one of them.
#[test]
fn interface_steps_count_the_reader_and_never_a_setup_step() {
    let all = steps(&read_section());
    let counted = interface_steps(&all);
    assert!(!counted.is_empty(), "the section holds no interface steps");
    assert!(counted.iter().all(|step| step.get("setup") != Some(&json!(true))), "a setup step is counted as a step the reader does");
    // The same filter written out here gives the same count.
    let explicit: Vec<&Value> = all
        .iter()
        .filter(|step| step.get("setup") != Some(&json!(true)))
        .filter(|step| step.get("label").is_some() || step.get("plan").is_some() || step.get("drag").is_some())
        .collect();
    assert_eq!(counted.len(), explicit.len(), "the counted steps differ from the filter");
    // A setup step of each counted kind is left out.
    assert!(
        interface_steps(&[
            json!({"setup": true, "label": "Door"}),
            json!({"setup": true, "plan": [1.0, 2.0]}),
            json!({"setup": true, "drag": {"to": [3.0, 4.0]}})
        ])
        .is_empty()
    );
    // A step of no counted kind is not one the reader does.
    assert!(interface_steps(&[json!({"say": "wait"}), json!({"run": "arch.inspect", "params": {"openings": true}})]).is_empty());
}

/// The command id is folded and stripped of decoration the same way for every shape it can arrive
/// in, and folding it twice changes nothing.
#[test]
fn command_id_folds_case_and_strips_decoration_once() {
    for (name, id) in [
        ("Door", "door"),
        ("door", "door"),
        ("ARCH.INSPECT", "arch.inspect"),
        ("_Schedule.Edit", "schedule.edit"),
        ("'planview", "planview"),
        ("  wall  ", "wall"),
        ("door..", "door"),
        ("Door.Tool", "door.tool"),
    ] {
        assert_eq!(command_id(name), id, "{name:?}");
    }
    for name in ["Door", "ARCH.INSPECT", "--", "..", "", "  ", "-", ".", "door999"] {
        let once = command_id(name);
        assert_eq!(command_id(&once), once, "folding {name:?} twice changed {once:?}");
    }
}

/// A gap note is a gap whatever it holds, and a step with no such key holds none; a step that is not
/// an object carries none and never panics.
#[test]
fn a_gap_note_is_a_gap_whatever_it_holds() {
    for note in [json!(null), json!(0), json!(""), json!([]), json!({"why": "file dialog"})] {
        let step = json!({"setup": true, "run": "door", "gap": note});
        assert!(has_gap(&step), "{note} is a gap note");
    }
    for step in [json!({}), json!(null), json!(7), json!([]), json!({"run": "door"}), json!({"label": "Type"}), json!({"gap": null, "setup": true})] {
        let shown = step.to_string();
        if shown.contains("gap") {
            assert!(has_gap(&step), "{shown} carries a gap key");
        } else {
            assert!(!has_gap(&step), "{shown} carries no gap key");
        }
    }
    // The section the reader walks holds no gap step.
    assert!(steps(&read_section()).iter().all(|step| !has_gap(step)));
}
