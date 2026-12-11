use serde_json::Value;
use std::fs;
use std::path::Path;

const SECTION_12: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/12-cabinets-and-countertops/section.json");
const SECTION_13: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/13-fixtures-and-appliances/section.json");

fn read_section(path: &str) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|err| {
        panic!("missing guide section {path}: {err}");
    });
    serde_json::from_str(&text).unwrap_or_else(|err| {
        panic!("invalid JSON in {path}: {err}");
    })
}

fn step_text(step: &Value) -> Option<String> {
    step.get("text").and_then(Value::as_str).map(str::to_owned)
}

fn normalize_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            current.push(ch.to_ascii_lowercase());
        } else if !current.is_empty() {
            words.push(current.clone());
            current.clear();
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn contains_kind_word(step: &Value, kinds: &[&str]) -> bool {
    let Some(text) = step_text(step) else {
        return false;
    };
    let words = normalize_words(&text);
    kinds.iter().any(|kind| words.iter().any(|word| word == *kind))
}

fn has_keyword(step: &Value, expected: &str) -> bool {
    step.get("keyword").and_then(Value::as_str).is_some_and(|value| value.eq_ignore_ascii_case(expected))
}

fn has_label(step: &Value, expected: &str) -> bool {
    step.get("label").and_then(Value::as_str).is_some_and(|value| value.eq_ignore_ascii_case(expected))
}

#[test]
fn section_12_clicks_the_cabinet_kind() {
    let path = Path::new(SECTION_12);
    assert!(path.is_file(), "missing guide section: {}", path.display());

    let section = read_section(SECTION_12);
    let steps = section.get("steps").and_then(Value::as_array).unwrap_or_else(|| panic!("section 12 steps missing"));

    assert!(steps.iter().any(|step| has_keyword(step, "Base")), "section 12 must choose Base by keyword in the command line");
    assert!(!steps.iter().any(|step| contains_kind_word(step, &["base", "wall", "tall"])), "section 12 must not type a cabinet kind in a text step");
}

#[test]
fn section_13_clicks_each_fixture_kind() {
    let path = Path::new(SECTION_13);
    assert!(path.is_file(), "missing guide section: {}", path.display());

    let section = read_section(SECTION_13);
    let steps = section.get("steps").and_then(Value::as_array).unwrap_or_else(|| panic!("section 13 steps missing"));

    let expected = ["Sink", "Toilet", "Range"];
    for kind in expected {
        assert!(
            steps.iter().any(|step| has_keyword(step, kind) || has_label(step, kind)),
            "section 13 must choose {kind} by keyword or label before placement"
        );
    }

    assert!(
        !steps
            .iter()
            .any(|step| contains_kind_word(step, &["sink", "lavatory", "toilet", "bathtub", "shower", "range", "refrigerator", "dishwasher"])),
        "section 13 must not type a fixture kind in a text step"
    );
}
