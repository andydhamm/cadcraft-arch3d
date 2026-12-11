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

#[test]
fn section_04_keyword_grille_precedes_two_text_steps() {
    let path = Path::new(SECTION_PATH);
    assert!(path.is_file(), "missing guide section: {}", SECTION_PATH);

    let text = fs::read_to_string(path).unwrap();
    let root: Value = serde_json::from_str(&text).unwrap();
    let steps = root["steps"].as_array().unwrap();

    // Find the keyword Grille step
    let grille_idx = steps.iter().position(|step| step.get("keyword").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("Grille")));
    assert!(grille_idx.is_some(), "missing keyword Grille step");
    let grille_idx = grille_idx.unwrap();

    // After the keyword step, find two text steps with "2" each followed by Enter
    let mut text_count = 0;
    let mut enter_count = 0;
    for step in &steps[grille_idx + 1..] {
        if let Some(text) = step.get("text").and_then(Value::as_str) {
            assert_eq!(text, "2", "expected text step with value 2, got {:?}", text);
            text_count += 1;
            if text_count == 2 {
                break;
            }
        }
        if step.get("key").and_then(Value::as_str).is_some_and(|k| k == "Enter") {
            enter_count += 1;
        }
    }
    assert_eq!(text_count, 2, "expected two text steps after Grille keyword");
    assert!(enter_count >= 2, "expected at least two Enter keys after Grille keyword");
}

#[test]
fn section_04_expect_values_are_correct() {
    let path = Path::new(SECTION_PATH);
    assert!(path.is_file(), "missing guide section: {}", SECTION_PATH);

    let text = fs::read_to_string(path).unwrap();
    let root: Value = serde_json::from_str(&text).unwrap();
    let steps = root["steps"].as_array().unwrap();

    let mut saw_width_12 = false;
    let mut saw_height_18 = false;
    let mut saw_sill_06 = false;
    let mut saw_grille_across_2 = false;
    let mut saw_grille_down_2 = false;

    for step in steps {
        if let Some(expect) = step.get("expect").and_then(Value::as_object) {
            let at = expect.get("at").and_then(Value::as_str).unwrap_or("");
            let equals = expect.get("equals");

            if at.ends_with("/width") {
                if equals.and_then(Value::as_f64) == Some(1.2) {
                    saw_width_12 = true;
                }
            }
            if at.ends_with("/height") {
                if equals.and_then(Value::as_f64) == Some(1.8) {
                    saw_height_18 = true;
                }
            }
            if at.ends_with("/sill") {
                if equals.and_then(Value::as_f64) == Some(0.6) {
                    saw_sill_06 = true;
                }
            }
            if at.ends_with("/grille/across") {
                if equals.and_then(Value::as_f64) == Some(2.0) {
                    saw_grille_across_2 = true;
                }
            }
            if at.ends_with("/grille/down") {
                if equals.and_then(Value::as_f64) == Some(2.0) {
                    saw_grille_down_2 = true;
                }
            }
        }
    }

    assert!(saw_width_12, "missing expect for width 1.2");
    assert!(saw_height_18, "missing expect for height 1.8");
    assert!(saw_sill_06, "missing expect for sill 0.6");
    assert!(saw_grille_across_2, "missing expect for grille across 2");
    assert!(saw_grille_down_2, "missing expect for grille down 2");
}

#[test]
fn section_04_has_required_shots_and_window_placement() {
    let path = Path::new(SECTION_PATH);
    assert!(path.is_file(), "missing guide section: {}", SECTION_PATH);

    let text = fs::read_to_string(path).unwrap();
    let root: Value = serde_json::from_str(&text).unwrap();
    let steps = root["steps"].as_array().unwrap();

    let mut saw_empty_house_shot = false;
    let mut saw_one_window_shot = false;
    let mut saw_three_windows_shot = false;
    let mut saw_edited_window_shot = false;
    let mut window_label_count = 0;

    for step in steps {
        if let Some(shot) = step.get("shot").and_then(Value::as_str) {
            match shot {
                "empty-house" => saw_empty_house_shot = true,
                "one-window" => saw_one_window_shot = true,
                "three-windows" => saw_three_windows_shot = true,
                "edited-window" => saw_edited_window_shot = true,
                _ => {}
            }
        }
        if step.get("label").and_then(Value::as_str).is_some_and(|l| l == "Window") {
            window_label_count += 1;
        }
    }

    assert!(saw_empty_house_shot, "missing empty-house shot");
    assert!(saw_one_window_shot, "missing one-window shot");
    assert!(saw_three_windows_shot, "missing three-windows shot");
    assert!(saw_edited_window_shot, "missing edited-window shot");
    assert_eq!(window_label_count, 3, "expected three Window label steps for three windows");
}
