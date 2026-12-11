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
