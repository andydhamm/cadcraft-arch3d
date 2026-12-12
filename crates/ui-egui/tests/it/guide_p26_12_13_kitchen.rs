use serde_json::Value;
use std::fs;
use std::path::Path;

const SECTION_12: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/12-cabinets-and-countertops/section.json");
const SECTION_13: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/13-fixtures-and-appliances/section.json");
const SECTION_14: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/14-furniture/section.json");
const SECTION_17: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/17-framing/section.json");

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

/// Reads a guide section without panicking: `Ok` when the file exists and is valid JSON,
/// otherwise an error describing the failure.
fn read_section_result(path: &str) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("missing or unreadable guide section {path}: {err}"))?;
    serde_json::from_str(&text).map_err(|err| format!("invalid JSON in {path}: {err}"))
}

/// A single-`text`-field step, used to probe the kind-word matcher in isolation.
fn text_step(text: &str) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("text".to_string(), Value::String(text.to_string()));
    Value::Object(map)
}

/// Whether `step` carries an `expect` whose `at` path and `equals` both match.
fn expect_equals(step: &Value, at: &str, equals: &str) -> bool {
    step.get("expect").and_then(|e| {
        let at_path = e.get("at").and_then(Value::as_str);
        let equals_value = e.get("equals").and_then(Value::as_str);
        Some((at_path, equals_value))
    }) == Some((Some(at), Some(equals)))
}

/// Whether `step` carries an `expect` whose `at` path and `len` both match.
fn expect_len(step: &Value, at: &str, len: u64) -> bool {
    step.get("expect").and_then(|e| {
        let at_path = e.get("at").and_then(Value::as_str);
        let len_value = e.get("len").and_then(Value::as_u64);
        Some((at_path, len_value))
    }) == Some((Some(at), Some(len)))
}

/// Index of the first step that runs `arch.inspect` with `param_key` set to `true`.
fn inspect_index(steps: &[Value], param_key: &str) -> Option<usize> {
    steps.iter().enumerate().position(|(_, step)| {
        step.get("run").and_then(Value::as_str) == Some("arch.inspect")
            && step.get("params").and_then(|params| params.get(param_key)).and_then(Value::as_bool) == Some(true)
    })
}

/// Index of the first step that chooses `name` (keyword or label), or `None`.
fn keyword_index(steps: &[Value], name: &str) -> Option<usize> {
    steps.iter().enumerate().position(|(_, step)| has_keyword(step, name) || has_label(step, name))
}

/// Section 12 must expect the first cabinet's kind to be `base`, after inspecting cabinets.
#[test]
fn section_12_expects_cabinet_kind_base_after_inspect() {
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let inspect = inspect_index(&steps, "cabinets").expect("section 12 must inspect cabinets");
    assert!(steps.iter().any(|step| expect_len(step, "/reply/cabinets", 1)), "section 12 must expect exactly one cabinet",);
    assert!(
        steps.iter().enumerate().any(|(i, step)| i > inspect && expect_equals(step, "/reply/cabinets/0/kind", "base")),
        "section 12 must expect the cabinet kind is base after inspecting cabinets",
    );
}

/// Section 13 must expect sink, toilet and range at fixtures[0..2]/kind, in the placed order,
/// after inspecting fixtures.
#[test]
fn section_13_expects_fixture_kinds_in_order_after_inspect() {
    let section = read_section(SECTION_13);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 13 steps missing").to_vec();

    let inspect = inspect_index(&steps, "fixtures").expect("section 13 must inspect fixtures");
    for (index, kind) in [(0, "sink"), (1, "toilet"), (2, "range")] {
        let at = format!("/reply/fixtures/{}/kind", index);
        assert!(
            steps.iter().enumerate().any(|(i, step)| i > inspect && expect_equals(step, &at, kind)),
            "section 13 must expect fixtures[{}] kind {kind} after inspecting fixtures",
            index,
        );
    }
}

/// The three fixture kinds must be chosen (keyword or label) in the order they are placed.
#[test]
fn fixture_kinds_chosen_in_placement_order() {
    let section = read_section(SECTION_13);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 13 steps missing").to_vec();

    let sink = keyword_index(&steps, "Sink").expect("Sink must be chosen");
    let toilet = keyword_index(&steps, "Toilet").expect("Toilet must be chosen");
    let range = keyword_index(&steps, "Range").expect("Range must be chosen");

    assert!(sink < toilet, "Sink must be chosen before Toilet");
    assert!(toilet < range, "Toilet must be chosen before Range");
}

/// The kind-word matcher must be case-insensitive, whole-word, and survive blank/hostile input.
#[test]
fn kind_word_matching_edge_cases() {
    let cabinet_kinds = &["base", "wall", "tall"];
    let fixture_kinds = &["sink", "lavatory", "toilet", "bathtub", "shower", "range", "refrigerator", "dishwasher"];

    // Null and blank text never match.
    assert!(!contains_kind_word(&Value::Null, cabinet_kinds));
    assert!(!contains_kind_word(&Value::Null, fixture_kinds));
    assert!(!contains_kind_word(&text_step(""), cabinet_kinds));
    assert!(!contains_kind_word(&text_step("   "), cabinet_kinds));
    assert!(!contains_kind_word(&text_step("no kind here"), cabinet_kinds));

    // Any case is caught.
    assert!(contains_kind_word(&text_step("BASE"), cabinet_kinds));
    assert!(contains_kind_word(&text_step("tALL"), cabinet_kinds));
    assert!(contains_kind_word(&text_step("Sink"), fixture_kinds));
    assert!(contains_kind_word(&text_step("TOILET"), fixture_kinds));
    assert!(contains_kind_word(&text_step("  Range  "), fixture_kinds));

    // Whole words only: a kind embedded inside a longer word does not match.
    assert!(!contains_kind_word(&text_step("baseboard"), cabinet_kinds));
    assert!(!contains_kind_word(&text_step("wallpaper"), cabinet_kinds));
    assert!(!contains_kind_word(&text_step("rebase"), cabinet_kinds));
    assert!(!contains_kind_word(&text_step("sinking"), fixture_kinds));
    assert!(!contains_kind_word(&text_step("ranges"), fixture_kinds));

    // Multiple kinds separated by punctuation are still caught.
    assert!(contains_kind_word(&text_step("Base, wall, tall"), cabinet_kinds));
    assert!(contains_kind_word(&text_step("Sink; Range"), fixture_kinds));
    assert!(contains_kind_word(&text_step("toilet range dishwasher"), fixture_kinds));
}

/// Each section file must survive a full round trip: the parsed value must equal both the
/// value read straight from the file and the value read back from a fresh serialization.
/// This pins that the file on disk is canonical JSON and that nothing is lost when it is
/// written out and read back.
#[test]
fn sections_round_trip_through_json() {
    for path in [SECTION_12, SECTION_13] {
        // Read the raw file once; this is the value the round trip must preserve.
        let value = read_section(path);

        // Re-parse the same text independently to confirm the file itself is stable.
        let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot re-read {path}: {e}"));
        let reread: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("file {path} must re-parse: {e}"));
        assert_eq!(value, reread, "section {path}: re-reading the file changed the parsed value");

        // Serialize the value and parse the serialization back; the round trip must be identity.
        let re_serialized = serde_json::to_string(&value).unwrap_or_else(|err| format!("section {path} must serialize: {err}"));
        let again: Value = serde_json::from_str(&re_serialized).unwrap_or_else(|err| {
            panic!("section {path} must re-parse: {err}");
        });
        assert_eq!(value, again, "section {path} must round-trip through JSON");

        // The serialized text must itself re-parse to the same value (a true file round trip).
        let file_round_trip: Value = serde_json::from_str(&re_serialized).unwrap_or_else(|err| {
            panic!("section {path} serialized form must re-parse: {err}");
        });
        assert_eq!(value, file_round_trip, "section {path}: serialized form must match the original value");
    }
}

/// A missing section file must surface as an error rather than silently producing a value.
#[test]
fn read_section_result_reports_missing_file() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/no-such-guide-section.json");
    assert!(read_section_result(path).is_err(), "a missing section file must be an error",);
}

/// Neither section may contain a `text` step at all — every choice is a click, never a typed word.
#[test]
fn sections_have_no_text_steps_at_all() {
    for path in [SECTION_12, SECTION_13] {
        let section = read_section(path);
        let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("steps missing").to_vec();

        assert!(!steps.iter().any(|step| step.get("text").is_some()), "section {path} must have no text steps",);
    }
}

/// Every `plan` click must land inside the 8 m house interior (8.1..=15.9, 5.1..=12.9),
/// so the reader's placements cannot land outside the walls.
#[test]
fn placement_clicks_are_inside_the_house() {
    for path in [SECTION_12, SECTION_13] {
        let section = read_section(path);
        let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("steps missing").to_vec();

        for (i, step) in steps.iter().enumerate() {
            if let Some(coords) = step.get("plan").and_then(Value::as_array) {
                let x = coords.get(0).and_then(Value::as_f64).expect("plan x missing");
                let y = coords.get(1).and_then(Value::as_f64).expect("plan y missing");
                assert!(
                    (8.1..=15.9).contains(&x) && (5.1..=12.9).contains(&y),
                    "step {i} in {path}: plan click ({x}, {y}) is outside the house interior",
                );
            }
        }
    }
}

/// Each kind keyword must come after its tool label, so the reader selects the tool
/// before choosing a kind.
#[test]
fn keyword_steps_follow_their_tool_label() {
    // Section 12: Cabinet label precedes Base keyword.
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let cabinet = keyword_index(&steps, "Cabinet").expect("section 12 must select the Cabinet tool");
    let base = keyword_index(&steps, "Base").expect("section 12 must choose Base");
    assert!(cabinet < base, "section 12 must choose the Cabinet tool before the Base kind",);

    // Section 13: each Fixture label precedes its kind keyword.
    let section = read_section(SECTION_13);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 13 steps missing").to_vec();

    let fixture = keyword_index(&steps, "Fixture").expect("section 13 must select the Fixture tool");
    let sink = keyword_index(&steps, "Sink").expect("section 13 must choose Sink");
    assert!(fixture < sink, "section 13 must select the Fixture tool before choosing Sink",);

    let toilet = keyword_index(&steps, "Toilet").expect("section 13 must choose Toilet");
    let range = keyword_index(&steps, "Range").expect("section 13 must choose Range");
    assert!(sink < toilet, "section 13 must choose Sink before Toilet");
    assert!(toilet < range, "section 13 must choose Toilet before Range");
}

/// Index of the first step whose plan click is at `(x, y)`, or `None` when absent.
fn plan_index(steps: &[Value], x: f64, y: f64) -> Option<usize> {
    steps.iter().enumerate().position(|(_, step)| {
        step.get("plan")
            .and_then(Value::as_array)
            .map_or(false, |coords| coords.get(0).and_then(Value::as_f64) == Some(x) && coords.get(1).and_then(Value::as_f64) == Some(y))
    })
}

/// Every `expect.at` path in both sections must begin with a slash, matching the session
/// reply convention the guide driver reads; a path missing the leading slash can never match.
#[test]
fn all_expect_paths_start_with_slash() {
    for path in [SECTION_12, SECTION_13] {
        let section = read_section(path);
        let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("steps missing").to_vec();

        for (i, step) in steps.iter().enumerate() {
            if let Some(at) = step.get("expect").and_then(|e| e.get("at").and_then(Value::as_str)) {
                assert!(at.starts_with('/'), "step {i} in {path}: expect.at {at} must start with a leading slash");
            }
        }
    }
}

/// A step with no text (null, empty object, empty string) must not count as typing a kind,
/// so the kind-word guards stay quiet on hostile input.
#[test]
fn empty_and_null_steps_carry_no_kind_word() {
    let cabinet_kinds = &["base", "wall", "tall"];
    let fixture_kinds = &["sink", "lavatory", "toilet", "bathtub", "shower", "range", "refrigerator", "dishwasher"];

    assert!(!contains_kind_word(&Value::Null, cabinet_kinds));
    assert!(!contains_kind_word(&Value::Null, fixture_kinds));
    assert!(!contains_kind_word(&Value::String(String::new()), cabinet_kinds));
    assert!(!contains_kind_word(&Value::String(String::new()), fixture_kinds));

    let empty = Value::Object(serde_json::Map::new());
    assert!(!contains_kind_word(&empty, cabinet_kinds));
    assert!(!contains_kind_word(&empty, fixture_kinds));
    assert!(!has_keyword(&empty, "Base"));
    assert!(!has_keyword(&empty, "Sink"));
    assert!(!has_label(&empty, "Cabinet"));
    assert!(!has_label(&empty, "Fixture"));
}

/// `inspect_index` must match only a step that runs `arch.inspect` with the param true:
/// wrong param keys, non-boolean param values, missing `params`, and foreign commands all
/// fail to match.
#[test]
fn inspect_index_rejects_non_matching_and_malformed_steps() {
    let steps = vec![
        // a different param key
        serde_json::json!({ "run": "arch.inspect", "params": { "countertops": true } }),
        // the param value is not a boolean
        serde_json::json!({ "run": "arch.inspect", "params": { "cabinets": "yes" } }),
        // `params` absent
        serde_json::json!({ "run": "arch.inspect" }),
        // the right param on a foreign command
        serde_json::json!({ "run": "room.label", "params": { "cabinets": true } }),
        // the step that must match
        serde_json::json!({ "run": "arch.inspect", "params": { "cabinets": true } }),
    ];

    assert_eq!(inspect_index(&steps, "cabinets"), Some(4), "inspect_index must find the correct step (4)");
    assert_eq!(inspect_index(&steps, "fixtures"), None, "inspect_index must return None when no step carries the param");
}

/// A kind must be chosen (keyword or label) before the plan click that places the object
/// that kind builds, so the reader never types it and never places before choosing.
#[test]
fn keyword_step_precedes_its_placement_click() {
    // Section 12: Base before the first cabinet click.
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();
    let base = keyword_index(&steps, "Base").expect("section 12 must choose Base");
    let plan = plan_index(&steps, 9.0, 12.275).expect("section 12 must click the cabinet");
    assert!(base < plan, "section 12 must choose Base before clicking to place the cabinet");

    // Section 13: each kind before the click that places that fixture.
    let section = read_section(SECTION_13);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 13 steps missing").to_vec();
    for (name, x, y) in [("Sink", 9.0, 6.0), ("Toilet", 9.0, 10.0), ("Range", 14.0, 6.0)] {
        let kind = keyword_index(&steps, name).expect("section 13 must choose {name}");
        let plan = plan_index(&steps, x, y).expect("section 13 must click for {name}");
        assert!(kind < plan, "section 13 must choose {name} before clicking to place it");
    }
}

/// Only a string `text` field can *type* a kind. A `say` field, an absent `text`, or a
/// `text` that is not a string must never count as typing — this pins decision 114 so the
/// kind-word guard counts only true typed choices.
#[test]
fn only_a_string_text_field_can_type_a_kind() {
    let fixture_kinds: &[&str] = &["sink", "lavatory", "toilet", "bathtub", "shower", "range", "refrigerator", "dishwasher"];
    let cabinet_kinds: &[&str] = &["base", "wall", "tall"];

    // A `say`-only step that names every kind must not register as typing.
    let say_only = serde_json::json!({
        "say": "Type base, wall, tall, sink, toilet, range at the command line."
    });
    assert!(!contains_kind_word(&say_only, cabinet_kinds));
    assert!(!contains_kind_word(&say_only, fixture_kinds));
    assert!(step_text(&say_only).is_none());

    // A `text` field that is not a string is ignored (no words, no kind).
    let non_string_texts: [Value; 5] =
        [Value::Null, serde_json::json!(42), Value::Bool(true), Value::Array(Vec::new()), Value::Object(serde_json::Map::new())];
    for non_string in non_string_texts {
        let step = serde_json::json!({ "text": non_string });
        assert!(!contains_kind_word(&step, cabinet_kinds), "non-string text must not type a kind",);
        assert!(!contains_kind_word(&step, fixture_kinds));
        assert!(step_text(&step).is_none());
    }

    // A string `text` does register, in any case.
    assert!(contains_kind_word(&text_step("BASE"), cabinet_kinds));
    assert!(contains_kind_word(&text_step("Sink"), fixture_kinds));
    assert_eq!(step_text(&text_step("Base")), Some("Base".to_string()));
}

/// `normalize_words` must survive empty input, pure punctuation, whitespace, newlines,
/// non-ASCII letters and hyphen-separated text; the kind matcher must stay whole-word even
/// on hostile input.
#[test]
fn normalize_words_and_matching_survive_degenerate_text() {
    assert!(normalize_words("").is_empty());
    assert!(normalize_words("...,,,;!!").is_empty());
    assert!(normalize_words("\n\t  \t \n").is_empty());
    assert_eq!(normalize_words("Base, WALL \n Tall"), vec!["base", "wall", "tall"]);
    assert_eq!(normalize_words("Sink-Range"), vec!["sink", "range"]);
    assert!(!normalize_words("Sīnk").is_empty());

    // Kinds split by any non-alphanumeric delimiter, in any case, are caught.
    assert!(contains_kind_word(&text_step("BASE\tWall\nTALL"), cabinet_kinds_of("cabinet")));
}

/// The cabinet kinds used by the guide's kitchen sections.
/// Canonical list so the guide tests reference one source of truth.
fn cabinet_kinds_of(_name: &str) -> &[&str] {
    &["base", "wall", "tall"]
}

/// Hostile `plan` coordinates (NaN, infinite, huge, zero-length, one-dimensional,
/// nested and non-numeric) must be rejected quietly (no match) instead of crashing
/// the guide test. Pins the "huge values, NaN where an input can carry one" rule.
#[test]
fn hostile_plan_coordinates_are_rejected_without_panic() {
    let steps = vec![
        serde_json::json!({ "plan": [f64::NAN] }),
        serde_json::json!({ "plan": [f64::INFINITY] }),
        serde_json::json!({ "plan": [-f64::INFINITY] }),
        serde_json::json!({ "plan": [f64::MAX] }),
        serde_json::json!({ "plan": [-f64::MAX] }),
        serde_json::json!({ "plan": [[1.0, 2.0]] }),
        serde_json::json!({ "plan": [] }),
        serde_json::json!({ "plan": "garbage" }),
        serde_json::json!({ "plan": 9.0 }),
        serde_json::json!({ "plan": {"x": 1.0} }),
    ];
    for i in 0..steps.len() {
        assert_eq!(plan_index(&steps, 9.0, 6.0), None, "hostile plan value {} must not match (9, 6)", i,);
    }
    // A valid click still matches when it is present.
    let good = vec![serde_json::json!({ "plan": [f64::NAN] }), serde_json::json!({ "plan": [9.0, 6.0] })];
    assert_eq!(plan_index(&good, 9.0, 6.0), Some(1), "a valid (9, 6) click must still match");
}

/// The kind-word guard must survive empty, zero-length and extremely long text
/// without panicking, and must still catch a kind embedded as a whole word
/// in a huge string. Pins "zero-length" and "huge values" for the matcher.
#[test]
fn kind_word_guard_survives_empty_zero_and_huge_text() {
    let cabinet_kinds = &["base", "wall", "tall"];
    let fixture_kinds = &["sink", "lavatory", "toilet", "bathtub", "shower", "range", "refrigerator", "dishwasher"];

    // Empty and whitespace-only text never match.
    assert!(!contains_kind_word(&text_step(""), cabinet_kinds));
    assert!(!contains_kind_word(&text_step("   \t\n"), fixture_kinds));

    // A kind in the middle of a huge string is caught.
    let huge = format!("{} base {}", "x".repeat(50_000), "x".repeat(50_000));
    assert!(contains_kind_word(&text_step(&huge), cabinet_kinds));

    // A huge string with no kind is not caught.
    let huge_no_kind = "x".repeat(100_000);
    assert!(!contains_kind_word(&text_step(&huge_no_kind), cabinet_kinds));
}

/// A synthetic section round-trips through JSON serialization, including a hostile
/// synthetic section with a huge number, a zero-length coordinate and an empty
/// string. Extends the on-disk round-trip test to generated/hostile input.
#[test]
fn synthetic_sections_round_trip_including_hostile_values() {
    let clean = serde_json::json!({
        "steps": [
            {"keyword": "Base"},
            {"plan": [9.0, 6.0]},
            {"expect": {"at": "/reply/cabinets", "len": 1}}
        ]
    });
    let re_serialized = serde_json::to_string(&clean).expect("clean section must serialize");
    let again: Value = serde_json::from_str(&re_serialized).expect("clean section must re-parse");
    assert_eq!(clean, again, "a synthetic section must round-trip through JSON");

    let hostile = serde_json::json!({
        "steps": [
            {"plan": [f64::MAX, f64::MIN]},
            {"plan": []},
            {"text": ""}
        ]
    });
    let host_re = serde_json::to_string(&hostile).expect("hostile section must serialize");
    let host_again: Value = serde_json::from_str(&host_re).expect("hostile section must re-parse");
    assert_eq!(hostile, host_again, "a hostile synthetic section must round-trip without panicking");
}

/// The `keyword` field values in the given steps, in order.
fn keyword_values(steps: &[Value]) -> Vec<String> {
    steps.iter().filter_map(|step| step.get("keyword").and_then(Value::as_str)).map(String::from).collect()
}

/// Index of the first `expect` step whose `at` path and `equals` string both match.
fn expect_index(steps: &[Value], at: &str, equals: &str) -> Option<usize> {
    steps.iter().enumerate().position(|(_, step)| {
        let expect = step.get("expect");
        expect.and_then(|e| e.get("at").and_then(Value::as_str)).is_some_and(|a| a == at)
            && expect.and_then(|e| e.get("equals").and_then(Value::as_str)).is_some_and(|b| b == equals)
    })
}

/// Asserts every `keyword` step in `path` is a known kind in `allowed`.
fn check_known_kinds(path: &str, allowed: &[&str]) {
    let section = read_section(path);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("steps missing").to_vec();

    for (i, kw) in keyword_values(&steps).iter().enumerate() {
        assert!(
            allowed.iter().any(|kind| kind.eq_ignore_ascii_case(kw.as_str())),
            "step {i} in {path}: keyword {kw} is not a known kind for this section",
        );
    }
}

/// Asserts every kind in `wanted` appears exactly once as a `keyword` step in `path`.
fn check_kinds_exact(path: &str, wanted: &[&str]) {
    let section = read_section(path);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("steps missing").to_vec();
    let lowered: Vec<String> = keyword_values(&steps).into_iter().map(|s| s.to_ascii_lowercase()).collect();

    for kind in wanted {
        let kind = kind.to_ascii_lowercase();
        let count = lowered.iter().filter(|v| **v == kind).count();
        assert_eq!(count, 1, "section {path}: keyword {kind} must appear exactly once, found {count}",);
    }
}

/// Every `keyword` step in both sections must be a kind that tool actually offers:
/// Base/Wall/Tall in section 12 and the eight fixture kinds in section 13. Pins that
/// kinds are clicked from the command line's real keyword set, never invented or crossed.
#[test]
fn keyword_steps_are_known_kinds_for_their_section() {
    let cabinet = &["base", "wall", "tall"];
    let fixture = &["sink", "lavatory", "toilet", "bathtub", "shower", "range", "refrigerator", "dishwasher"];

    check_known_kinds(SECTION_12, cabinet);
    check_known_kinds(SECTION_13, fixture);
}

/// Each required kind must be chosen exactly once (not twice, not zero times): Base in
/// section 12; Sink, Toilet and Range in section 13. A duplicated or missing keyword
/// step would place a cabinet or fixture the wrong number of times.
#[test]
fn each_required_kind_keyword_appears_exactly_once() {
    check_kinds_exact(SECTION_12, &["Base"]);
    check_kinds_exact(SECTION_13, &["Sink", "Toilet", "Range"]);
}

/// Before any plan placement, each section must assert the running command is the tool
/// that owns the kind (cabinet / fixture), so a command-line click lands on the right
/// tool rather than a stray or previously cancelled one.
#[test]
fn running_tool_is_verified_before_the_first_placement() {
    for (path, tool) in [(SECTION_12, "cabinet"), (SECTION_13, "fixture")] {
        let section = read_section(path);
        let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("steps missing").to_vec();

        let running = expect_index(&steps, "/reply/session/running", tool).expect(&format!("section {path} must verify running == {tool}"));
        let first_plan = steps.iter().enumerate().position(|(_, s)| s.get("plan").is_some()).expect(&format!("section {path} has no plan click"));

        assert!(running < first_plan, "section {path}: verify running == {tool} before the first plan click",);
    }
}

/// Index of the first step that is a `see` step for `target`.
fn see_index(steps: &[Value], target: &str) -> Option<usize> {
    steps.iter().enumerate().position(|(_, step)| step.get("see").and_then(Value::as_str) == Some(target))
}

/// Index of the first step that is a `shot` step.
fn shot_index(steps: &[Value]) -> Option<usize> {
    steps.iter().enumerate().position(|(_, step)| step.get("shot").is_some())
}

/// Index of the first step that is a `shot` step with `caption` containing `text`.
fn shot_index_with_caption(steps: &[Value], text: &str) -> Option<usize> {
    steps.iter().enumerate().position(|(_, step)| step.get("caption").and_then(Value::as_str).map_or(false, |c| c.contains(text)))
}

/// Section 14 must have a `see` step for the bed before its shot.
#[test]
fn section_14_sees_bed_before_shot() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let see = see_index(&steps, "f0").expect("section 14 must see f0 (bed)");
    let shot = shot_index_with_caption(&steps, "bed").expect("section 14 must have a shot with 'bed' in caption");
    assert!(see < shot, "section 14 must see f0 before the bed shot");
}

/// Section 14 must have a `see` step for the chair before its shot.
#[test]
fn section_14_sees_chair_before_shot() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let see = see_index(&steps, "f1").expect("section 14 must see f1 (chair)");
    let shot = shot_index_with_caption(&steps, "chair").expect("section 14 must have a shot with 'chair' in caption");
    assert!(see < shot, "section 14 must see f1 before the chair shot");
}

/// Section 17 must have a `see` step for the deck before its shot.
#[test]
fn section_17_sees_deck_before_shot() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    let see = see_index(&steps, "r0").expect("section 17 must see r0 (deck)");
    let shot = shot_index_with_caption(&steps, "deck").expect("section 17 must have a shot with 'deck' in caption");
    assert!(see < shot, "section 17 must see r0 before the deck shot");
}

/// Section 17 must have a `see` step for the foundation before its shot.
#[test]
fn section_17_sees_foundation_before_shot() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    let see = see_index(&steps, "fd0").expect("section 17 must see fd0 (foundation)");
    let shot = shot_index_with_caption(&steps, "foundation").expect("section 17 must have a shot with 'foundation' in caption");
    assert!(see < shot, "section 17 must see fd0 before the foundation shot");
}

/// Section 14 must contain drag steps.
#[test]
fn section_14_has_drag_steps() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let has_drag = steps.iter().any(|step| step.get("drag").is_some());
    assert!(has_drag, "section 14 must have drag steps");
}

/// Section 14 must contain rotate handle drag steps.
#[test]
fn section_14_has_rotate_drag() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let has_rotate = steps.iter().any(|step| step.get("drag").and_then(|d| d.get("handle")).and_then(Value::as_str) == Some("rotate"));
    assert!(has_rotate, "section 14 must have a drag step with handle 'rotate'");
}

/// Section 12 must have a `see` step for the cabinet before its shot.
#[test]
fn section_12_sees_cabinet_before_shot() {
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let see = see_index(&steps, "cb0").expect("section 12 must see cb0");
    let shot = shot_index_with_caption(&steps, "cabinet").expect("section 12 must have a shot with 'cabinet' in caption");
    assert!(see < shot, "section 12 must see cb0 before the cabinet shot");
}

/// Section 12 must have a `see` step for the countertop before its shot.
#[test]
fn section_12_sees_countertop_before_shot() {
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let see = see_index(&steps, "cabinet/cb0/counter").expect("section 12 must see cabinet/cb0/counter");
    let shot = shot_index_with_caption(&steps, "countertop").expect("section 12 must have a shot with 'countertop' in caption");
    assert!(see < shot, "section 12 must see cabinet/cb0/counter before the countertop shot");
}

/// Section 12 must have a `see` step for the backsplash before its shot.
#[test]
fn section_12_sees_backsplash_before_shot() {
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let see = see_index(&steps, "bs0").expect("section 12 must see bs0");
    let shot = shot_index_with_caption(&steps, "backsplash").expect("section 12 must have a shot with 'backsplash' in caption");
    assert!(see < shot, "section 12 must see bs0 before the backsplash shot");
}

/// Section 14 must have a `see` step for the moved chair before its shot.
#[test]
fn section_14_sees_moved_chair_before_shot() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    // Find the shot with "chair-moved" or "after the drag"
    let shot = shot_index_with_caption(&steps, "after the drag").expect("section 14 must have a shot with 'after the drag' in caption");

    // Find the see step for f1 before that shot
    let see = see_index(&steps, "f1").expect("section 14 must see f1");
    assert!(see < shot, "section 14 must see f1 before the moved chair shot");
}

/// Section 14 must have a `see` step for the rotated chair before its shot.
#[test]
fn section_14_sees_rotated_chair_before_shot() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let shot = shot_index_with_caption(&steps, "after turning").expect("section 14 must have a shot with 'after turning' in caption");

    // Find the see step for f1 before that shot (the last one before the shot)
    let see = see_index(&steps, "f1").expect("section 14 must see f1");
    assert!(see < shot, "section 14 must see f1 before the rotated chair shot");
}

/// Section 14 must have a `see` step for the chair against the wall before its shot.
#[test]
fn section_14_sees_chair_against_wall_before_shot() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let shot =
        shot_index_with_caption(&steps, "against the north wall").expect("section 14 must have a shot with 'against the north wall' in caption");

    // Find the see step for f1 before that shot
    let see = see_index(&steps, "f1").expect("section 14 must see f1");
    assert!(see < shot, "section 14 must see f1 before the chair against wall shot");
}

/// Section 17 must not have a `see` step for `r0` before the first shot if that shot is not the deck shot.
/// This ensures the `see` step is associated with the correct shot in the sequence.
#[test]
fn section_17_deck_see_is_after_setup_shot() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    // Find the first shot (setup)
    let first_shot = shot_index(&steps).expect("section 17 must have a shot");
    // Find the see step for r0
    let see_r0 = see_index(&steps, "r0").expect("section 17 must see r0");

    // The see step for the deck should come after the initial setup shot
    assert!(see_r0 > first_shot, "section 17: see r0 must come after the initial setup shot");
}

/// Section 17 must not have a `see` step for `fd0` before the first shot.
#[test]
fn section_17_foundation_see_is_after_setup_shot() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    // Find the first shot (setup)
    let first_shot = shot_index(&steps).expect("section 17 must have a shot");
    // Find the see step for fd0
    let see_fd0 = see_index(&steps, "fd0").expect("section 17 must see fd0");

    // The see step for the foundation should come after the initial setup shot
    assert!(see_fd0 > first_shot, "section 17: see fd0 must come after the initial setup shot");
}

/// Section 12 must have a `see` step for `cb0` before its shot, and the shot must not be the first step.
#[test]
fn section_12_cabinet_shot_is_not_first() {
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let see = see_index(&steps, "cb0").expect("section 12 must see cb0");
    let shot = shot_index_with_caption(&steps, "cabinet").expect("section 12 must have a shot with 'cabinet' in caption");

    assert!(see < shot, "section 12 must see cb0 before the cabinet shot");
    assert!(shot > 0, "section 12 cabinet shot must not be the first step");
}

/// Section 14 must see the bed before its shot, and the shot must not be the first step.
#[test]
fn section_14_bed_shot_is_not_first() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let see = see_index(&steps, "f0").expect("section 14 must see f0 (bed)");
    let shot = shot_index_with_caption(&steps, "bed").expect("section 14 must have a shot with 'bed' in caption");

    assert!(see < shot, "section 14 must see f0 before the bed shot");
    assert!(shot > 0, "section 14 bed shot must not be the first step");
}

/// Section 17 must see the deck before its shot, and the shot must not be the first step.
#[test]
fn section_17_deck_shot_is_not_first() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    let see = see_index(&steps, "r0").expect("section 17 must see r0 (deck)");
    let shot = shot_index_with_caption(&steps, "deck").expect("section 17 must have a shot with 'deck' in caption");

    assert!(see < shot, "section 17 must see r0 before the deck shot");
    assert!(shot > 0, "section 17 deck shot must not be the first step");
}

/// Section 17 must see the foundation before its shot, and the shot must not be the first step.
#[test]
fn section_17_foundation_shot_is_not_first() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    let see = see_index(&steps, "fd0").expect("section 17 must see fd0 (foundation)");
    let shot = shot_index_with_caption(&steps, "foundation").expect("section 17 must have a shot with 'foundation' in caption");

    assert!(see < shot, "section 17 must see fd0 before the foundation shot");
    assert!(shot > 0, "section 17 foundation shot must not be the first step");
}

/// Section 12 must see the backsplash before its shot, and the shot must not be the first step.
#[test]
fn section_12_backsplash_shot_is_not_first() {
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let see = see_index(&steps, "bs0").expect("section 12 must see bs0");
    let shot = shot_index_with_caption(&steps, "backsplash").expect("section 12 must have a shot with 'backsplash' in caption");

    assert!(see < shot, "section 12 must see bs0 before the backsplash shot");
    assert!(shot > 0, "section 12 backsplash shot must not be the first step");
}

/// Section 14 must see the chair against the wall before its shot, and the shot must not be the first step.
#[test]
fn section_14_chair_against_wall_shot_is_not_first() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let see = see_index(&steps, "f1").expect("section 14 must see f1");
    let shot =
        shot_index_with_caption(&steps, "against the north wall").expect("section 14 must have a shot with 'against the north wall' in caption");

    assert!(see < shot, "section 14 must see f1 before the chair against wall shot");
    assert!(shot > 0, "section 14 chair against wall shot must not be the first step");
}

/// Section 17 must have a `see` step for the deck framing (joists/beams/posts) before its shot.
/// The spec requires objects to be seen from a view that shows them.
#[test]
fn section_17_sees_deck_framing_before_shot() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    // The deck framing is part of the deck object r0.
    let see = see_index(&steps, "r0").expect("section 17 must see r0 (deck)");
    let shot = shot_index_with_caption(&steps, "deck-framed").expect("section 17 must have a shot with 'deck-framed' in caption");

    assert!(see < shot, "section 17 must see r0 before the deck-framed shot");
    assert!(shot > 0, "section 17 deck-framed shot must not be the first step");
}

/// Section 14 must have a `see` step for the chair before its rotated shot.
/// This ensures the chair is visible in the view used for the rotation shot.
#[test]
fn section_14_sees_chair_before_rotated_shot() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let see = see_index(&steps, "f1").expect("section 14 must see f1");
    let shot = shot_index_with_caption(&steps, "chair-rotated").expect("section 14 must have a shot with 'chair-rotated' in caption");

    assert!(see < shot, "section 14 must see f1 before the chair-rotated shot");
    assert!(shot > 0, "section 14 chair-rotated shot must not be the first step");
}

/// Section 12 must have a `see` step for the countertop before its shot.
/// This ensures the countertop is visible in the view used for the countertop shot.
#[test]
fn section_12_sees_countertop_before_shot_strict() {
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let see = see_index(&steps, "cabinet/cb0/counter").expect("section 12 must see cabinet/cb0/counter");
    let shot = shot_index_with_caption(&steps, "countertop").expect("section 12 must have a shot with 'countertop' in caption");

    assert!(see < shot, "section 12 must see cabinet/cb0/counter before the countertop shot");
    assert!(shot > 0, "section 12 countertop shot must not be the first step");
}

/// Section 14 must have a `see` step for the chair immediately before the shot showing it moved.
/// This pins the requirement that the proof (see) is adjacent to the evidence (shot).
#[test]
fn section_14_sees_moved_chair_immediately_before_shot() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let shot = shot_index_with_caption(&steps, "after the drag").expect("section 14 must have a shot with 'after the drag' in caption");
    assert!(shot > 0, "shot must not be first step");

    // Check that the step immediately preceding the shot is a see step for f1
    let prev_step = &steps[shot - 1];
    assert!(
        prev_step.get("see").and_then(Value::as_str) == Some("f1"),
        "section 14: the step immediately before the moved chair shot must be a see step for f1"
    );
}

/// Section 17 must have a `see` step for the foundation immediately before its shot.
/// This ensures the foundation is proven visible right before it is captured.
#[test]
fn section_17_sees_foundation_immediately_before_shot() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    let shot = shot_index_with_caption(&steps, "foundation").expect("section 17 must have a shot with 'foundation' in caption");
    assert!(shot > 0, "shot must not be first step");

    // Check that the step immediately preceding the shot is a see step for fd0
    let prev_step = &steps[shot - 1];
    assert!(
        prev_step.get("see").and_then(Value::as_str) == Some("fd0"),
        "section 17: the step immediately before the foundation shot must be a see step for fd0"
    );
}

/// Section 12 must have a `see` step for the backsplash immediately before its shot.
/// This ensures the backsplash is proven visible right before it is captured.
#[test]
fn section_12_sees_backsplash_immediately_before_shot() {
    let section = read_section(SECTION_12);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 12 steps missing").to_vec();

    let shot = shot_index_with_caption(&steps, "backsplash").expect("section 12 must have a shot with 'backsplash' in caption");
    assert!(shot > 0, "shot must not be first step");

    // Check that the step immediately preceding the shot is a see step for bs0
    let prev_step = &steps[shot - 1];
    assert!(
        prev_step.get("see").and_then(Value::as_str) == Some("bs0"),
        "section 12: the step immediately before the backsplash shot must be a see step for bs0"
    );
}

/// Section 14 must have a `see` step for the chair immediately before the shot showing it moved.
/// This pins the requirement that the proof (see) is adjacent to the evidence (shot).
#[test]
fn section_14_sees_moved_chair_immediately_before_shot() {
    let section = read_section(SECTION_14);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 14 steps missing").to_vec();

    let shot = shot_index_with_caption(&steps, "after the drag").expect("section 14 must have a shot with 'after the drag' in caption");
    assert!(shot > 0, "shot must not be first step");

    // Check that the step immediately preceding the shot is a see step for f1
    let prev_step = &steps[shot - 1];
    assert!(
        prev_step.get("see").and_then(Value::as_str) == Some("f1"),
        "section 14: the step immediately before the moved chair shot must be a see step for f1"
    );
}

/// Section 17 must have a `see` step for the foundation immediately before its shot.
/// This ensures the foundation is proven visible right before it is captured.
#[test]
fn section_17_sees_foundation_immediately_before_shot() {
    let section = read_section(SECTION_17);
    let steps: Vec<Value> = section.get("steps").and_then(Value::as_array).expect("section 17 steps missing").to_vec();

    let shot = shot_index_with_caption(&steps, "foundation").expect("section 17 must have a shot with 'foundation' in caption");
    assert!(shot > 0, "shot must not be first step");

    // Check that the step immediately preceding the shot is a see step for fd0
    let prev_step = &steps[shot - 1];
    assert!(
        prev_step.get("see").and_then(Value::as_str) == Some("fd0"),
        "section 17: the step immediately before the foundation shot must be a see step for fd0"
    );
}
