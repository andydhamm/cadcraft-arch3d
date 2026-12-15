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
