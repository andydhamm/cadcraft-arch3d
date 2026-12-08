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
