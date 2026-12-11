use serde_json::Value;
use std::fs;
use std::path::Path;

const SECTION_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/04-windows/section.json");

#[test]
fn section_04_sets_the_grille_with_a_click_and_two_numbers() {
    let path = Path::new(SECTION_PATH);
    assert!(path.is_file(), "missing guide section: {}", SECTION_PATH);

    let text = fs::read_to_string(path).unwrap();
    let root: Value = serde_json::from_str(&text).unwrap();
    let steps = root["steps"].as_array().unwrap();

    let mut saw_keyword_grille = false;
    let mut saw_label_grille = false;
    let mut saw_text_grille = false;
    let mut saw_expect_grille_across = false;
    let mut saw_expect_grille_down = false;

    for step in steps {
        let obj = step.as_object().unwrap();

        if obj.get("keyword").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("Grille")) {
            saw_keyword_grille = true;
        }
        if obj.get("label").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("Grille")) {
            saw_label_grille = true;
        }
        if let Some(text) = obj.get("text").and_then(Value::as_str) {
            if text.eq_ignore_ascii_case("Grille") {
                saw_text_grille = true;
            }
            let parsed: Result<Value, _> = serde_json::from_str(text);
            if parsed.is_ok() && parsed.as_ref().is_ok_and(|v| v.is_object()) {
                panic!("text step value {:?} parses as a JSON object", text);
            }
        }

        if let Some(expect) = obj.get("expect").and_then(Value::as_object) {
            let at = expect.get("at").and_then(Value::as_str).unwrap_or("");
            if at.ends_with("/grille/across") {
                saw_expect_grille_across = true;
            }
            if at.ends_with("/grille/down") {
                saw_expect_grille_down = true;
            }
        }
    }

    assert!(saw_keyword_grille || saw_label_grille, "missing Grille keyword or label step");
    assert!(!saw_text_grille, "text step must not type Grille");
    assert!(saw_expect_grille_across, "missing expect for /grille/across");
    assert!(saw_expect_grille_down, "missing expect for /grille/down");

    for step in steps {
        if let Some(text) = step.get("text").and_then(Value::as_str) {
            assert_ne!(text, "Grille", "text step must not type Grille");
            assert_ne!(text.to_ascii_lowercase(), "grille");
            let parsed: Result<Value, _> = serde_json::from_str(text);
            assert!(!parsed.is_ok() || !parsed.as_ref().unwrap().is_object(), "text step value {text:?} should not parse as a JSON object");
        }
    }
}
