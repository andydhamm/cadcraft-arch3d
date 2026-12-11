//! Guide section 23 (sun and lighting) clicks the Save, Lights and Backdrop keywords.

use serde_json::Value;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/23-sun-and-lighting/section.json");

/// Words the reader must click, never type.
const CLICKED: [&str; 7] = ["Save", "Lights", "Backdrop", "Date", "Time", "Sun", "sky"];

#[test]
fn section_23_clicks_save_lights_and_backdrop() -> Result<(), String> {
    let text = std::fs::read_to_string(SECTION).map_err(|e| format!("{SECTION}: {e}"))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("{SECTION}: {e}"))?;
    let steps = section.get("steps").and_then(Value::as_array).ok_or("no steps")?;
    let field = |step: &Value, key: &str| step.get(key).and_then(Value::as_str).map(str::to_owned);

    for typed in steps.iter().filter_map(|s| field(s, "text")) {
        assert!(!CLICKED.iter().any(|w| w.eq_ignore_ascii_case(typed.trim())), "`{typed}` is typed instead of clicked");
    }
    for word in ["Save", "Lights", "Backdrop"] {
        let clicked = steps.iter().any(|s| ["keyword", "label"].iter().any(|k| field(s, k).as_deref() == Some(word)));
        assert!(clicked, "no step clicks `{word}`");
    }
    let reads_light_set = steps.iter().any(|s| s.pointer("/expect/at").and_then(Value::as_str) == Some("/reply/look/lightSet"));
    assert!(reads_light_set, "no expect reads /reply/look/lightSet");
    Ok(())
}
