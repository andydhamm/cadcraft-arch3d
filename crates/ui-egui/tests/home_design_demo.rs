//! The phase-23 demo: `docs/arch3d/showcase/phase-23-demo.json` replayed through the UI script
//! runner. By default it runs without rendering; with `CADCRAFT_DEMO_SHOTS=<dir>` it renders and
//! writes the `shot` PNGs there.
#[path = "support/ui_runner.rs"]
mod ui_runner;

use serde_json::Value;

/// The demo script's path from this crate.
const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/showcase/phase-23-demo.json");

/// How many of `rows` (an `arch.inspect` list) have a `kind` containing `word`.
fn count_kind(rows: Option<&Value>, word: &str) -> usize {
    rows.and_then(Value::as_array)
        .map(|rows| rows.iter().filter(|r| r["kind"].as_str().is_some_and(|k| k.to_lowercase().contains(word))).count())
        .unwrap_or(0)
}

/// The length of the list under `key`.
fn len_of(v: &Value, key: &str) -> usize {
    v.get(key).and_then(Value::as_array).map_or(0, Vec::len)
}

/// Runs `script` (shots only when `shots` names a directory); the steps it ran with their results,
/// every result already checked to be ok.
fn run(mut script: Value, shots: Option<&std::path::Path>) -> Vec<(Value, Value)> {
    script["render"] = Value::Bool(shots.is_some());
    let steps: Vec<Value> = script["steps"].as_array().cloned().unwrap_or_default();
    // Without rendering a shot step has nothing to draw; the other steps still run in order.
    let kept: Vec<Value> = steps.into_iter().filter(|s| shots.is_some() || s.get("shot").is_none()).collect();
    script["steps"] = Value::Array(kept.clone());
    let result = ui_runner::run_script(&script, shots).expect("the script runs");
    let results = result["steps"].as_array().cloned().unwrap_or_default();
    assert_eq!(results.len(), kept.len());
    let ran: Vec<(Value, Value)> = kept.into_iter().zip(results).collect();
    for (i, (step, res)) in ran.iter().enumerate() {
        assert_eq!(res["ok"], true, "step {i} {step} failed: {res}");
    }
    ran
}

#[test]
fn home_design_demo_script_runs_clean() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let shots = std::env::var_os("CADCRAFT_DEMO_SHOTS").map(std::path::PathBuf::from);
    if let Some(dir) = &shots {
        std::fs::create_dir_all(dir).expect("the shot directory can be made");
    }
    let ran = run(script.clone(), shots.as_deref());
    // From the new plan on, after every step that inspects, the 3D view shows the drawing's revision.
    let mut seen = 0;
    let mut planned = false;
    for (i, (step, res)) in ran.iter().enumerate() {
        planned |= step["run"] == "home.new" || step["label"] == "New Home Plan";
        if !planned || step.get("inspect").is_none() {
            continue;
        }
        // A workspace without the 3D panel (Drafting) builds no scene.
        let open = res["reply"]["workspaceView"]["panels"].as_array().is_some_and(|p| p.iter().any(|p| p["id"] == "view3d" && p["open"] == true));
        if !open {
            continue;
        }
        let v = &res["reply"]["workspaceView"]["view3d"];
        seen += 1;
        assert!(v["docRevision"].is_number(), "step {i}: no drawing revision: {v}");
        assert_eq!(v["revision"], v["docRevision"], "step {i}: the 3D scene lags the drawing: {v}");
    }
    assert!(seen >= 6, "the script inspects the 3D view after its drawing steps, saw {seen}");
    // The last arch.inspect is the final drawing.
    let last =
        ran.iter().rev().find(|(s, _)| s["run"] == "arch.inspect").map(|(_, r)| r["reply"].clone()).expect("the script ends with arch.inspect");
    assert_eq!(len_of(&last, "walls"), 4, "walls: {last}");
    assert_eq!(count_kind(last.get("openings"), "door"), 1, "doors: {last}");
    assert_eq!(count_kind(last.get("openings"), "window"), 1, "windows: {last}");
    assert_eq!(len_of(&last, "roofs"), 1, "roofs: {last}");
    assert_eq!(len_of(&last, "furnishings"), 1, "furnishings: {last}");
    // The same first screen on the web host: the file's `web` script.
    let web = script.get("web").cloned().expect("the demo has a web script");
    let ran = run(web, shots.as_deref());
    let first = &ran.first().expect("the web script has steps").1;
    assert_eq!(first["reply"]["workspaceView"]["name"], "Home Design", "the web host starts in Home Design: {first}");
}

#[test]
fn demo_script_structure() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");

    // Top-level keys
    assert!(script.get("size").is_some(), "script has size");
    assert!(script.get("steps").is_some(), "script has steps");
    assert!(script.get("web").is_some(), "script has web");

    // Size is a 2-element array
    let size = script["size"].as_array().expect("size is an array");
    assert_eq!(size.len(), 2, "size has two elements");

    // Steps is a non-empty array
    let steps = script["steps"].as_array().expect("steps is an array");
    assert!(!steps.is_empty(), "steps is not empty");

    // Web script structure
    let web = script["web"].as_object().expect("web is an object");
    assert!(web.contains_key("steps"), "web has steps");
    assert_eq!(web["host"], "web", "web host is web");
}

#[test]
fn demo_helpers_on_hostile_input() {
    // count_kind with null
    assert_eq!(count_kind(None, "door"), 0);

    // count_kind with non-array
    let obj = serde_json::json!({"openings": "not an array"});
    assert_eq!(count_kind(obj.get("openings"), "door"), 0);

    // count_kind with empty array
    let empty = serde_json::json!([]);
    assert_eq!(count_kind(Some(&empty), "door"), 0);

    // count_kind with objects missing kind
    let no_kind = serde_json::json!([{"id": 1}, {"id": 2}]);
    assert_eq!(count_kind(Some(&no_kind), "door"), 0);

    // count_kind with non-string kind
    let num_kind = serde_json::json!([{"kind": 42}]);
    assert_eq!(count_kind(Some(&num_kind), "door"), 0);

    // len_of with missing key
    let obj = serde_json::json!({});
    assert_eq!(len_of(&obj, "walls"), 0);

    // len_of with non-array value
    let obj = serde_json::json!({"walls": 4});
    assert_eq!(len_of(&obj, "walls"), 0);

    // len_of with null value
    let obj = serde_json::json!({"walls": null});
    assert_eq!(len_of(&obj, "walls"), 0);

    // len_of with correct value
    let obj = serde_json::json!({"walls": [1, 2, 3]});
    assert_eq!(len_of(&obj, "walls"), 3);
}

#[test]
fn demo_script_step_sequence() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let steps = script["steps"].as_array().expect("steps is an array");

    // Collect the step types in order
    let types: Vec<String> = steps
        .iter()
        .map(|s| {
            if s.get("shot").is_some() {
                "shot".to_string()
            } else if s.get("label").is_some() {
                format!("label:{}", s["label"].as_str().unwrap_or(""))
            } else if s.get("run").is_some() {
                format!("run:{}", s["run"].as_str().unwrap_or(""))
            } else if s.get("click").is_some() {
                "click".to_string()
            } else if s.get("control").is_some() {
                format!("control:{}", s["control"].as_str().unwrap_or(""))
            } else if s.get("inspect").is_some() {
                "inspect".to_string()
            } else {
                "unknown".to_string()
            }
        })
        .collect();

    // The script must start with inspect
    assert_eq!(types[0], "inspect", "script starts with inspect");

    // Must have New Home Plan label
    assert!(types.iter().any(|t| t == "label:New Home Plan"), "has New Home Plan label");

    // Must have Door label (Window is clicked by coordinates due to duplicate labels)
    assert!(types.iter().any(|t| t == "label:Door"), "has Door label");

    // Must run roofauto
    assert!(types.iter().any(|t| t == "run:roofauto"), "runs roofauto");

    // Must switch workspaces
    assert!(types.iter().any(|t| t == "run:workspace"), "switches workspace");

    // Must end with arch.inspect
    assert_eq!(types.last().unwrap(), "run:arch.inspect", "ends with arch.inspect");

    // Count clicks (should be 9: 4 walls + door tool + door placement + window tool + window placement)
    let clicks = types.iter().filter(|t| *t == "click").count();
    assert_eq!(clicks, 9, "has 9 clicks");
}

#[test]
fn demo_script_round_trip() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");

    // Re-serialize and re-parse
    let serialized = serde_json::to_string(&script).expect("script serializes");
    let reparsed: Value = serde_json::from_str(&serialized).expect("re-serialized script parses");

    // They should be equivalent
    assert_eq!(script, reparsed, "round trip is equivalent");
}

#[test]
fn demo_web_script_structure() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let web = script["web"].as_object().expect("web is an object");

    // Web script has the same top-level keys as the main script (except web itself)
    assert!(web.contains_key("size"), "web has size");
    assert!(web.contains_key("render"), "web has render");
    assert!(web.contains_key("host"), "web has host");
    assert!(web.contains_key("profile"), "web has profile");
    assert!(web.contains_key("measurement"), "web has measurement");
    assert!(web.contains_key("launch"), "web has launch");
    assert!(web.contains_key("steps"), "web has steps");

    // Web script host is "web"
    assert_eq!(web["host"], "web", "web host is web");

    // Web script steps is a non-empty array
    let steps = web["steps"].as_array().expect("web steps is an array");
    assert!(!steps.is_empty(), "web steps is not empty");
}

#[test]
fn demo_minimal_script_runs() {
    let script = serde_json::json!({
        "size": [800, 600],
        "render": false,
        "host": "native",
        "profile": null,
        "measurement": "metric",
        "launch": "none",
        "steps": [
            {"inspect": true}
        ]
    });
    let ran = run(script, None);
    assert_eq!(ran.len(), 1, "one step ran");
}

#[test]
fn demo_shot_steps_filtered_without_rendering() {
    let script = serde_json::json!({
        "size": [800, 600],
        "render": false,
        "host": "native",
        "profile": null,
        "measurement": "metric",
        "launch": "none",
        "steps": [
            {"inspect": true},
            {"shot": "test.png"},
            {"inspect": true}
        ]
    });
    let ran = run(script, None);
    // The shot step is filtered out when not rendering
    assert_eq!(ran.len(), 2, "shot step filtered out");
}

#[test]
fn demo_script_with_no_steps() {
    let script = serde_json::json!({
        "size": [800, 600],
        "render": false,
        "host": "native",
        "profile": null,
        "measurement": "metric",
        "launch": "none",
        "steps": []
    });
    let ran = run(script, None);
    assert_eq!(ran.len(), 0, "no steps ran");
}

#[test]
fn demo_script_with_null_profile_and_launch() {
    let script = serde_json::json!({
        "size": [800, 600],
        "render": false,
        "host": "native",
        "profile": null,
        "measurement": "metric",
        "launch": null,
        "steps": [
            {"inspect": true}
        ]
    });
    let ran = run(script, None);
    assert_eq!(ran.len(), 1, "one step ran with null launch");
}

#[test]
fn demo_script_shot_filenames_unique() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let steps = script["steps"].as_array().expect("steps is an array");

    let mut names = Vec::new();
    for s in steps {
        if let Some(name) = s.get("shot").and_then(Value::as_str) {
            names.push(name);
        }
    }
    let total = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), total, "all shot filenames are unique");
}

#[test]
fn demo_script_zoom_command() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let steps = script["steps"].as_array().expect("steps is an array");

    // Find the zoom command
    let zoom = steps.iter().find(|s| s["run"] == "zoom").expect("script has a zoom command");
    let params = &zoom["params"];
    assert_eq!(params["mode"], "center", "zoom mode is center");
    assert_eq!(params["center"], serde_json::json!([6.0, 4.5]), "zoom center is [6.0, 4.5]");
    assert_eq!(params["height"], 12.0, "zoom height is 12.0");
}

#[test]
fn demo_script_library_place_command() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let steps = script["steps"].as_array().expect("steps is an array");

    // Find the library.place command
    let place = steps.iter().find(|s| s["run"] == "library.place").expect("script has a library.place command");
    let params = &place["params"];
    assert_eq!(params["item"], "sofa-futon", "placed item is sofa-futon");
    assert_eq!(params["at"], serde_json::json!([5.8, 4.8]), "placed at [5.8, 4.8]");
}

#[test]
fn demo_script_workspace_commands() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let steps = script["steps"].as_array().expect("steps is an array");

    // Find all workspace commands
    let workspace_cmds: Vec<&Value> = steps.iter().filter(|s| s["run"] == "workspace").collect();
    assert_eq!(workspace_cmds.len(), 2, "script has 2 workspace commands");

    // First switches to Drafting
    assert_eq!(workspace_cmds[0]["params"]["name"], "Drafting", "first workspace is Drafting");
    // Second switches back to Home Design
    assert_eq!(workspace_cmds[1]["params"]["name"], "Home Design", "second workspace is Home Design");
}

#[test]
fn demo_script_click_coordinates_valid() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let steps = script["steps"].as_array().expect("steps is an array");
    let size = script["size"].as_array().expect("size is an array");
    let width = size[0].as_u64().expect("width is a number");
    let height = size[1].as_u64().expect("height is a number");

    // All click coordinates must be within the window bounds
    for s in steps {
        if let Some(coords) = s.get("click").and_then(Value::as_array) {
            assert_eq!(coords.len(), 2, "click has two coordinates");
            let x = coords[0].as_f64().expect("x is a number");
            let y = coords[1].as_f64().expect("y is a number");
            assert!(x >= 0.0 && x <= width as f64, "click x {x} is within width {width}");
            assert!(y >= 0.0 && y <= height as f64, "click y {y} is within height {height}");
        }
    }
}

#[test]
fn demo_script_shot_count() {
    let text = std::fs::read_to_string(SCRIPT).expect("the demo script is readable");
    let script: Value = serde_json::from_str(&text).expect("the demo script is JSON");
    let steps = script["steps"].as_array().expect("steps is an array");

    let shot_count = steps.iter().filter(|s| s.get("shot").is_some()).count();
    // The script takes 9 shots in the main sequence
    assert_eq!(shot_count, 9, "script has 9 shots in main sequence");
}
