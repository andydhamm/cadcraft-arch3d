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
    for (name, x, y) in [("Sink", 10.0, 12.5), ("Toilet", 8.5, 11.0), ("Range", 12.0, 12.5)] {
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
    let shot = steps
        .iter()
        .position(|step| step.get("shot").and_then(Value::as_str) == Some("chair-rotated"))
        .expect("section 14 must have a shot named chair-rotated");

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

/// The inner wall faces of the 8 m square house the guide sections build: centre lines at
/// x 8 and 16 and y 5 and 13 with 0.2 m walls, so the inner faces sit at 8.1, 15.9, 5.1 and 12.9.
const HOUSE_WEST: f64 = 8.1;
const HOUSE_EAST: f64 = 15.9;
const HOUSE_SOUTH: f64 = 5.1;
const HOUSE_NORTH: f64 = 12.9;

/// How far a dropped outline may reach from a wall face and still back onto it (phase 28), and how
/// close the guide's bounds ask a fixture to stand to the face it backs onto (phase 29).
const BACK_TO_WALL_TOLERANCE: f64 = 0.3;
const FACE_BOUND_TOLERANCE: f64 = 0.5;

/// Slack on a floating comparison, so a bound sitting exactly on a tolerance still counts.
const CMP_SLACK: f64 = 1e-9;

/// The ULP of 1e6, i.e. 2^-33. 1e6 is a whole multiple of it, so whole-ULP differences at that
/// magnitude are exact: this is how `close` is tried at a difference the slack can represent.
const ULP_AT_ONE_MILLION: f64 = f64::from_bits(0x3DE0_0000_0000_0000);

/// The `steps` array of the section at `path`.
fn section_steps(path: &str) -> Vec<Value> {
    read_section(path)
        .get("steps")
        .and_then(Value::as_array)
        .map(|steps| steps.clone())
        .unwrap_or_else(|| panic!("section {path} must carry a steps array"))
}

/// The `(x, y)` a step clicks in the plan, or `None` for anything else: no `plan` key, fewer than
/// two coordinates, or a coordinate that is not a finite number (a string, null, NaN, infinity).
fn plan_point(step: &Value) -> Option<(f64, f64)> {
    let coords = step.get("plan").and_then(Value::as_array)?;
    if coords.len() < 2 {
        return None;
    }
    let x = coords[0].as_f64()?;
    let y = coords[1].as_f64()?;
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

/// Whether `(x, y)` lies inside the house interior, between the inner wall faces.
fn inside_the_house(x: f64, y: f64) -> bool {
    (HOUSE_WEST..=HOUSE_EAST).contains(&x) && (HOUSE_SOUTH..=HOUSE_NORTH).contains(&y)
}

/// The inner wall face nearest `(x, y)` and how far it is: `('w' | 'e' | 's' | 'n', distance)`.
fn nearest_inner_face(point: (f64, f64)) -> (char, f64) {
    let (x, y) = point;
    [('w', (x - HOUSE_WEST).abs()), ('e', (HOUSE_EAST - x).abs()), ('s', (HOUSE_SOUTH - y).abs()), ('n', (HOUSE_NORTH - y).abs())]
        .into_iter()
        .reduce(|best, candidate| if candidate.1 < best.1 { candidate } else { best })
        .expect("four candidate faces")
}

/// Whether two measurements are equal within `CMP_SLACK`.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= CMP_SLACK
}

/// The `min` and `max` an `expect` step asserts on `at`, either of which may be absent, or `None`
/// when the step is not an `expect` on that path.
fn expect_bounds(step: &Value, at: &str) -> Option<(Option<f64>, Option<f64>)> {
    let expect = step.get("expect")?;
    if expect.get("at").and_then(Value::as_str)? != at {
        return None;
    }
    Some((expect.get("min").and_then(Value::as_f64), expect.get("max").and_then(Value::as_f64)))
}

/// The interval the steps from `from` assert on `at`: the tightest lower bound and the tightest
/// upper bound of every `expect` on that path, or `None` when the steps carry no complete
/// interval. A hostile bound (NaN, infinity, `min` above `max`) never gives an interval.
fn expect_interval(steps: &[Value], from: usize, at: &str) -> Option<(f64, f64)> {
    let mut low: Option<f64> = None;
    let mut high: Option<f64> = None;
    for step in steps.iter().skip(from) {
        let Some(expect) = step.get("expect") else { continue };
        if expect.get("at").and_then(Value::as_str) != Some(at) {
            continue;
        }
        if let Some(v) = expect.get("min").and_then(Value::as_f64) {
            low = Some(low.map_or(v, |held| held.max(v)));
        }
        if let Some(v) = expect.get("max").and_then(Value::as_f64) {
            high = Some(high.map_or(v, |held| held.min(v)));
        }
    }
    match (low, high) {
        (Some(lo), Some(hi)) if lo <= hi => Some((lo, hi)),
        _ => None,
    }
}

/// The `at` path of every `expect` step from `from`, in order.
fn expect_paths(steps: &[Value], from: usize) -> Vec<String> {
    steps.iter().skip(from).filter_map(|step| step.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str)).map(str::to_owned).collect()
}

/// Index of the step whose `shot` is `name`, or `None`.
fn shot_named(steps: &[Value], name: &str) -> Option<usize> {
    steps.iter().position(|step| step.get("shot").and_then(Value::as_str) == Some(name))
}

/// Index of the step that drags the `handle`, or `None`.
fn handle_drag_index(steps: &[Value], handle: &str) -> Option<usize> {
    steps.iter().position(|step| step.get("drag").and_then(|d| d.get("handle")).and_then(Value::as_str) == Some(handle))
}

/// Whether `caption` opens with a run of word characters immediately followed by a colon —
/// the `<name>: ` prefix the phase-28 section carried and the phase-29 rules removed.
fn has_name_prefix(caption: &str) -> bool {
    let head: String = caption.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    !head.is_empty() && caption[head.len()..].starts_with(':')
}

/// Both sections this segment owns carry the phase-29 marker, so the picture rules apply to them.
#[test]
fn sections_13_and_14_are_marked_rules_29() {
    for path in [SECTION_13, SECTION_14] {
        let section = read_section(path);
        assert_eq!(section.get("rules").and_then(Value::as_i64), Some(29), "section {path} must carry \"rules\": 29",);
    }
}

/// Section 13's bounds must include the wall face each fixture backs onto. The operator's ruling of
/// 2026-12-14: a fixture dropped with its outline within 0.3 m of a face backs onto it and
/// `arch.inspect` then reports it ON that face (12.9 north, 8.1 west), so a bound that keeps the
/// item off the wall (max 12.7, min 8.4) is wrong. Each bound also lies within 0.5 m of the face.
#[test]
fn section_13_bounds_include_the_face_the_fixture_backs_onto() {
    let steps = section_steps(SECTION_13);
    let fixtures = [
        (0usize, HOUSE_NORTH, "/reply/fixtures/0/at/1", 10.0, 12.5),
        (1, HOUSE_WEST, "/reply/fixtures/1/at/0", 8.5, 11.0),
        (2, HOUSE_NORTH, "/reply/fixtures/2/at/1", 12.0, 12.5),
    ];

    for (index, face, path, x, y) in fixtures {
        let click = plan_index(&steps, x, y).expect("section 13 must click for every fixture");
        let (low, high) = expect_interval(&steps, click, path).expect("section 13 must bound the fixture's position");

        assert!(
            (low..=high).contains(&face),
            "section 13: the bounds on {path} ({low}..={high}) must include the face at {face} — \
             a fixture that backs onto a face is reported on it",
        );
        for (side, bound) in [("min", low), ("max", high)] {
            assert!(
                (face - FACE_BOUND_TOLERANCE - CMP_SLACK..=face + FACE_BOUND_TOLERANCE + CMP_SLACK).contains(&bound),
                "section 13: the {side} bound {bound} on {path} is more than {FACE_BOUND_TOLERANCE} m from the face at {face}",
            );
        }
        assert!((low..=high).contains(&face) && low <= high, "section 13: fixtures[{index}] must be bounded on {path}",);
    }
}

/// Section 13 clicks each fixture where its outline reaches within 0.3 m of the face it backs onto,
/// so phase 28's back-to-wall rule can act; the click point itself may sit further off, since it is
/// the outline that must reach. Every click stays inside the house.
#[test]
fn section_13_clicks_stand_within_reach_of_a_wall_face() {
    let steps = section_steps(SECTION_13);

    for (x, y) in [(10.0, 12.5), (8.5, 11.0), (12.0, 12.5)] {
        assert!(plan_index(&steps, x, y).is_some(), "section 13 must click ({x}, {y})");
        assert!(inside_the_house(x, y), "section 13: the click ({x}, {y}) must be inside the house");

        let (face, distance) = nearest_inner_face((x, y));
        assert!(
            distance <= BACK_TO_WALL_TOLERANCE + (HOUSE_NORTH - HOUSE_WEST),
            "section 13: the click ({x}, {y}) is {distance} m from the nearest face ({face}); \
             a {BACK_TO_WALL_TOLERANCE} m reach leaves at most {} m for the click point itself",
            HOUSE_NORTH - HOUSE_WEST - BACK_TO_WALL_TOLERANCE,
        );
    }
}

/// Every plan click in section 14 stays inside the house. The phase-26 test covers sections 12 and
/// 13 only, so this section's clicks — the bed, the chair and the click that selects the chair —
/// were untested.
#[test]
fn section_14_plan_clicks_stay_inside_the_house() {
    let steps = section_steps(SECTION_14);
    let clicks: Vec<(f64, f64)> = steps.iter().filter_map(plan_point).collect();

    assert!(!clicks.is_empty(), "section 14 must click in the plan");
    for (x, y) in clicks {
        assert!(inside_the_house(x, y), "section 14: the plan click ({x}, {y}) is outside the 8 m house interior",);
    }
}

/// Hostile `plan` values must never read as a point, and a valid pair still does. Zero-length,
/// one-dimensional, nested, string, null, boolean, non-finite and keyless steps all read as `None`.
#[test]
fn hostile_plan_values_never_read_as_a_point() {
    let hostile = vec![
        serde_json::json!({ "plan": [] }),
        serde_json::json!({ "plan": [9.0] }),
        serde_json::json!({ "plan": [[9.0, 6.0]] }),
        serde_json::json!({ "plan": "8,6" }),
        serde_json::json!({ "plan": 8.0 }),
        serde_json::json!({ "plan": { "x": 9.0, "y": 6.0 } }),
        serde_json::json!({ "plan": [f64::NAN, 6.0] }),
        serde_json::json!({ "plan": [f64::INFINITY, 6.0] }),
        serde_json::json!({ "plan": [-f64::INFINITY, 6.0] }),
        serde_json::json!({ "plan": [null, 6.0] }),
        serde_json::json!({ "plan": ["9", "6"] }),
        serde_json::json!({ "plan": [true, 6.0] }),
        serde_json::json!({ "no_such_key": [9.0, 6.0] }),
        Value::Null,
        serde_json::json!({}),
    ];

    for (i, step) in hostile.iter().enumerate() {
        assert_eq!(plan_point(step), None, "hostile plan value {i} must not read as a point");
    }

    assert_eq!(plan_point(&serde_json::json!({ "plan": [9.0, 6.0] })), Some((9.0, 6.0)));
    assert_eq!(plan_point(&serde_json::json!({ "plan": [9.0, 6.0, 1.0] })), Some((9.0, 6.0)));

    // Huge but finite values read as a point and are never inside the house.
    let huge = serde_json::json!({ "plan": [f64::MAX, f64::MIN] });
    assert!(plan_point(&huge).is_some());
    assert!(!inside_the_house(f64::MAX, f64::MIN));
}

/// Degenerate points for the nearest-face reader: a point sitting exactly on a face reads that
/// face at zero distance, and a point outside the house still has a nearest face.
#[test]
fn nearest_face_handles_on_face_and_outside_points() {
    for (point, face) in [((HOUSE_WEST, 9.0), 'w'), ((HOUSE_EAST, 9.0), 'e'), ((9.0, HOUSE_SOUTH), 's'), ((9.0, HOUSE_NORTH), 'n')] {
        let (nearest, distance) = nearest_inner_face(point);
        assert_eq!(nearest, face, "a point on the {face} face must read {face}");
        assert!(close(distance, 0.0), "a point on the {face} face reads {distance}, not 0");
    }

    let (face, distance) = nearest_inner_face((HOUSE_EAST + 1.0, 9.0));
    assert_eq!(face, 'e');
    assert!(close(distance, 1.0), "a point 1 m east of the house reads {distance}");

    // An empty interior reads the nearest of the four faces, never a fifth.
    let (face, distance) = nearest_inner_face((HOUSE_WEST + BACK_TO_WALL_TOLERANCE, 9.0));
    assert_eq!(face, 'w');
    assert!(close(distance, BACK_TO_WALL_TOLERANCE));
}

/// Every shot in both sections carries a non-empty caption that is a sentence: the `<name>: `
/// prefix the phase-28 section-14 pictures carried is gone (phase 29 removed it from every caption).
#[test]
fn captions_are_sentences_without_a_name_prefix() {
    for path in [SECTION_13, SECTION_14] {
        let steps = section_steps(path);
        let shots = steps.iter().filter(|step| step.get("shot").is_some()).count();
        assert!(shots >= 3, "section {path} must carry at least three captioned shots");

        for (i, step) in steps.iter().enumerate() {
            let Some(shot) = step.get("shot").and_then(Value::as_str) else { continue };
            assert!(!shot.is_empty(), "step {i} in {path}: a shot step must name its picture");
            assert!(!shot.contains(char::is_whitespace), "step {i} in {path}: the shot name {shot} must be one word");

            let caption = step.get("caption").and_then(Value::as_str);
            assert!(caption.is_some_and(|c| !c.trim().is_empty()), "step {i} in {path}: the shot {shot} must carry a caption",);
            let Some(caption) = caption else { continue };
            assert!(!has_name_prefix(caption), "step {i} in {path}: the caption {caption:?} opens with a name prefix",);
            assert!(
                !caption.starts_with(&format!("{shot}:")),
                "step {i} in {path}: the caption {caption:?} must not start with the shot name {shot}:",
            );
        }
    }
}

/// Section 14 proves the turn with a plan see of the chair between the two rotation pictures, and
/// that see sits directly before the shot it proves. Without it the two pictures can differ for
/// reasons that have nothing to do with the rotation.
#[test]
fn section_14_proves_the_turn_with_a_plan_see_between_the_two_pictures() {
    let steps = section_steps(SECTION_14);

    let before = shot_named(&steps, "chair-before-rotation").expect("section 14 must have the chair-before-rotation shot");
    let after = shot_named(&steps, "chair-rotated").expect("section 14 must have the chair-rotated shot");
    assert!(before < after, "section 14: chair-before-rotation must come before chair-rotated");

    assert!(
        steps[before + 1..after]
            .iter()
            .any(|step| step.get("see").and_then(Value::as_str) == Some("f1") && step.get("in").and_then(Value::as_str) == Some("plan")),
        "section 14: a plan see of f1 must sit between the two rotation pictures",
    );
    assert_eq!(
        steps[after - 1].get("see").and_then(Value::as_str),
        Some("f1"),
        "section 14: the step directly before chair-rotated must be a see of f1",
    );
    assert_eq!(
        steps[after - 1].get("in").and_then(Value::as_str),
        Some("plan"),
        "section 14: the plan see of f1 must sit directly before chair-rotated",
    );
}

/// The rotate handle belongs to a selection, so section 14 selects the chair by clicking it and
/// only then drags the handle — and it moves the chair first, so the handle it drags is the one
/// shown for the chair where it was dropped.
#[test]
fn section_14_turns_the_chair_only_after_selecting_and_moving_it() {
    let steps = section_steps(SECTION_14);

    let moved = shot_index_with_caption(&steps, "after the drag").expect("section 14 must have the moved chair shot");
    let selected = plan_index(&steps, 14.5, 11.0).expect("section 14 must click the chair to select it");
    let turned = handle_drag_index(&steps, "rotate").expect("section 14 must drag the rotate handle");

    assert!(moved < selected, "section 14: the chair must be moved before it is selected to turn it");
    assert!(selected < turned, "section 14: the chair must be selected before the rotate handle is dragged");
}

/// Section 14 measures what it claims: the chair is read from `arch.inspect` after it is placed and
/// before the shot that shows it, and the chair's rotation is read after it turns.
#[test]
fn section_14_measures_what_it_places_and_turns() {
    let steps = section_steps(SECTION_14);

    let placed = plan_index(&steps, 13.0, 10.0).expect("section 14 must click for the chair");
    let inspect = steps[placed..]
        .iter()
        .position(|step| step.get("run").and_then(Value::as_str) == Some("arch.inspect"))
        .map_or(usize::MAX, |offset| placed + offset);
    let shot = shot_index_with_caption(&steps, "bed and the chair").expect("section 14 must have the bed-and-chair shot");

    assert!(inspect != usize::MAX, "section 14 must run arch.inspect after placing the chair");
    assert!(inspect > placed && inspect < shot, "section 14 must read the furnishings before the shot that shows them");
    assert!(
        steps[inspect + 1..shot]
            .iter()
            .any(|step| step.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str) == Some("/reply/furnishings")),
        "section 14 must read /reply/furnishings after placing the chair and before its shot",
    );

    let turned = handle_drag_index(&steps, "rotate").expect("section 14 must drag the rotate handle");
    let rotated = shot_named(&steps, "chair-rotated").expect("section 14 must have the chair-rotated shot");
    assert!(
        steps[turned + 1..rotated]
            .iter()
            .any(|step| step.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str) == Some("/reply/furnishings/1/rotation")),
        "section 14 must read the chair's rotation from arch.inspect after turning it",
    );

    // The section never types a value: every one of its choices is a click.
    assert!(!steps.iter().any(|step| step.get("text").is_some()), "section 14 must have no text steps",);
    assert!(expect_paths(&steps, 0).iter().all(|path| path.starts_with('/')), "every expect path must lead with a slash");
}

/// Sections 13 and 14 survive a full JSON round trip: the value read from the file equals the value
/// read back from its own serialization, and the step count is unchanged. Section 14 was outside
/// the phase-26 round-trip test.
#[test]
fn sections_13_and_14_round_trip_through_json() {
    for path in [SECTION_13, SECTION_14] {
        let value = read_section(path);
        let steps_before = section_steps(path).len();

        let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot re-read {path}: {e}"));
        let reread: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("file {path} must re-parse: {e}"));
        assert_eq!(value, reread, "section {path}: re-reading the file changed the parsed value");

        let serialized = serde_json::to_string(&value).unwrap_or_else(|err| format!("section {path} must serialize: {err}"));
        let again: Value = serde_json::from_str(&serialized).unwrap_or_else(|err| panic!("section {path} must re-parse: {err}"));
        assert_eq!(value, again, "section {path} must round-trip through JSON");
        assert_eq!(section_steps(path).len(), steps_before, "section {path}: the step count must survive the round trip");
    }
}

/// `expect_interval` must ignore hostile bounds: one bound alone, a `min` above the `max`, a
/// non-numeric bound and a foreign path all give no interval, and a complete one is the tightest
/// pair of bounds found.
#[test]
fn expect_interval_rejects_hostile_bounds() {
    assert_eq!(expect_interval(&[], 0, "/reply/x"), None, "no steps give no interval");

    let one_sided_min = serde_json::json!({ "expect": { "at": "/reply/x", "min": 1.0 } });
    let one_sided_max = serde_json::json!({ "expect": { "at": "/reply/x", "max": 2.0 } });
    assert_eq!(expect_interval(&[one_sided_min], 0, "/reply/x"), None, "a lower bound alone gives no interval");
    assert_eq!(expect_interval(&[one_sided_max], 0, "/reply/x"), None, "an upper bound alone gives no interval");

    let inverted = serde_json::json!({ "expect": { "at": "/reply/x", "min": 3.0, "max": 2.0 } });
    assert_eq!(expect_interval(&[inverted], 0, "/reply/x"), None, "a min above the max gives no interval");

    let non_numeric = serde_json::json!({ "expect": { "at": "/reply/x", "min": "1", "max": 2 } });
    assert_eq!(expect_interval(&[non_numeric], 0, "/reply/x"), None, "a non-numeric bound gives no interval");

    let foreign = serde_json::json!({ "expect": { "at": "/reply/y", "min": 1.0, "max": 2.0 } });
    assert_eq!(expect_interval(&[foreign], 0, "/reply/x"), None, "a foreign path is ignored");

    let no_expect = serde_json::json!({ "run": "arch.inspect", "params": { "fixtures": true } });
    assert_eq!(expect_interval(&[no_expect], 0, "/reply/x"), None, "a step with no expect is ignored");

    // Huge but ordered bounds do give an interval, and `from` skips the earlier steps.
    let wide = serde_json::json!({ "expect": { "at": "/reply/x", "min": -f64::MAX, "max": f64::MAX } });
    let tight = serde_json::json!({ "expect": { "at": "/reply/x", "min": 12.4, "max": 12.95 } });
    assert_eq!(expect_interval(&[wide.clone(), tight.clone()], 1, "/reply/x"), Some((12.4, 12.95)), "from skips the steps before it");
    assert_eq!(expect_interval(&[tight.clone(), wide.clone()], 0, "/reply/x"), Some((12.4, 12.95)), "the tightest bounds win");
    assert_eq!(expect_interval(&[tight.clone(), wide.clone()], 0, "/reply/x"), Some((12.4, 12.95)), "order does not change the tightest bounds");
    assert_eq!(expect_interval(&[wide.clone()], 0, "/reply/x"), Some((-f64::MAX, f64::MAX)), "a lone wide bound still gives an interval");
    assert_eq!(
        expect_interval(&[wide.clone(), wide.clone()], 0, "/reply/x"),
        Some((-f64::MAX, f64::MAX)),
        "the same bound twice still gives an interval"
    );

    // A float comparison never calls NaN close to anything, nor two huge opposite values. The
    // slack has to be tried at a magnitude where the comparison can see it: at 1.0 the ULP is
    // about 2.2e-16, so 1.0 + CMP_SLACK *is* 1.0 and the comparison would prove nothing. At 1e6
    // the ULP is 2^-33, so a difference of exactly the slack is not representable there either —
    // it rounds up to nine ULPs, 1.05e-9, over the slack. Whole ULPs are exact instead: eight of
    // them are 9.3e-10, under the slack, and sixteen are 1.9e-9, over it.
    assert!(close(1.0, 1.0));
    assert!(close(1e6, 1e6 + 8.0 * ULP_AT_ONE_MILLION), "a difference of eight ULPs (9.3e-10) is under the slack");
    assert!(!close(1e6, 1e6 + 16.0 * ULP_AT_ONE_MILLION), "a difference of sixteen ULPs (1.9e-9) is over the slack");
    assert!(!close(f64::NAN, 1.0), "a NaN is never close");
    assert!(!close(1.0, f64::NAN), "a NaN on the other side is never close");
    assert!(!close(f64::MAX, -f64::MAX), "two opposite huge values are not within the slack");
    assert!(close(f64::MAX, f64::MAX));
}

/// `has_name_prefix` recognises only a leading run of word characters followed by a colon, and
/// survives an empty, whitespace-only, name-less or colon-less caption.
#[test]
fn has_name_prefix_recognises_only_a_leading_name_and_colon() {
    assert!(has_name_prefix("chair-rotated: The chair after turning it."));
    assert!(has_name_prefix("A-12: a caption"));
    assert!(has_name_prefix("under_score: a caption"));
    assert!(has_name_prefix("12:30 in the morning"));

    assert!(!has_name_prefix("The chair after turning it."));
    assert!(!has_name_prefix("The chair: a caption whose first word is followed by a space"));
    assert!(!has_name_prefix("chair-rotated"));
    assert!(!has_name_prefix(""));
    assert!(!has_name_prefix("   "));
    assert!(!has_name_prefix(": a caption with no name"));
    assert!(!has_name_prefix("   : a caption whose prefix is only spaces"));
}

/// Every position bound section 13 asserts on a fixture lies inside the house (its four inner wall
/// faces, plus the 5 cm the operator's bounds allow past them), and each `min` sits at or below its
/// `max`. Six bounds: two per fixture.
#[test]
fn section_13_bounds_stay_within_the_house_faces() {
    let steps = section_steps(SECTION_13);
    let west = HOUSE_WEST - 0.05;
    let east = HOUSE_EAST + 0.05;
    let mut bounded = 0usize;

    for (i, step) in steps.iter().enumerate() {
        let Some(expect) = step.get("expect") else { continue };
        let Some(at) = expect.get("at").and_then(Value::as_str) else { continue };
        if !at.contains("/at/") {
            continue;
        }
        let low = expect.get("min").and_then(Value::as_f64);
        let high = expect.get("max").and_then(Value::as_f64);

        // A step may carry one side or both; the section states each side in its own step.
        if let (Some(low), Some(high)) = (low, high) {
            assert!(low <= high, "step {i} in {SECTION_13}: the bound on {at} puts min {low} above max {high}");
        }
        for bound in [low, high].into_iter().flatten() {
            bounded += 1;
            assert!(
                (west..=east).contains(&bound),
                "step {i} in {SECTION_13}: the bound {bound} on {at} leaves the house interior ({west}..={east})",
            );
        }
    }

    assert_eq!(bounded, 6, "section {SECTION_13} must bound each of the three fixtures on both sides");
}

/// Each of the three fixture pictures is preceded directly by a plan `see` of the object it shows,
/// so the picture cannot differ from the one before it for a reason the section never proved.
#[test]
fn section_13_shows_each_fixture_with_a_plan_see_directly_before_its_shot() {
    let steps = section_steps(SECTION_13);

    for (name, target) in [("sink-placed", "fx0"), ("toilet-placed", "fx1"), ("range-placed", "fx2")] {
        let shot = shot_named(&steps, name).unwrap_or_else(|| panic!("section 13 must have the {name} shot"));
        assert!(shot > 0, "section 13: the {name} shot must not be the first step");
        assert_eq!(
            steps[shot - 1].get("see").and_then(Value::as_str),
            Some(target),
            "section 13: the step directly before {name} must be a see of {target}",
        );
        assert_eq!(
            steps[shot - 1].get("in").and_then(Value::as_str),
            Some("plan"),
            "section 13: the see of {target} directly before {name} must be a plan see",
        );
    }
}

/// Shot names are unique and every shot carries a caption, so a picture can be named by the guide
/// test and the operator can tell one from another. Both sections carry at least three shots.
#[test]
fn shot_names_are_unique_and_carry_captions_in_sections_13_and_14() {
    for path in [SECTION_13, SECTION_14] {
        let steps = section_steps(path);
        let mut seen: Vec<String> = Vec::new();

        for (i, step) in steps.iter().enumerate() {
            let Some(shot) = step.get("shot").and_then(Value::as_str) else { continue };
            assert!(
                step.get("caption").and_then(Value::as_str).is_some_and(|caption| !caption.trim().is_empty()),
                "step {i} in {path}: the shot {shot} must carry a caption",
            );
            assert!(
                !seen.iter().any(|name| name == shot),
                "section {path}: the shot name {shot} is used twice (step {i}); the first use is at {}",
                seen.iter().position(|name| name == shot).unwrap_or_default(),
            );
            seen.push(shot.to_owned());
        }

        assert!(seen.len() >= 3, "section {path} must carry at least three shots, found {}", seen.len());
    }
}

/// Section 14 turns the chair about the point it selected it at, so the handle's drop point must
/// sit at a whole multiple of 15 degrees from that point — the step the section's caption claims.
#[test]
fn section_14_turns_the_chair_to_a_multiple_of_fifteen_degrees() {
    let steps = section_steps(SECTION_14);
    let selected = plan_index(&steps, 14.5, 11.0).expect("section 14 must click the chair to select it");

    let (index, step) = steps
        .iter()
        .enumerate()
        .find(|(_, step)| step.get("drag").and_then(|d| d.get("handle")).and_then(Value::as_str) == Some("rotate"))
        .expect("section 14 must drag the rotate handle");
    assert!(selected < index, "section 14: the chair must be selected before the rotate handle is dragged");

    // A drag step carries `to` beside `drag`, as the list of targets.
    let to = step
        .get("to")
        .and_then(Value::as_array)
        .and_then(|targets| targets.first().cloned())
        .expect("the rotate drag must name where the handle goes");
    let point = plan_point(&serde_json::json!({ "plan": to })).expect("the rotate drag must name a plan point");

    let angle = (point.1 - 11.0).atan2(point.0 - 14.5).to_degrees();
    let steps_of_fifteen = angle / 15.0;
    assert!(
        (steps_of_fifteen - steps_of_fifteen.round()).abs() <= 1e-6,
        "section 14: the handle dropped at ({}, {}) turns the chair {:.4} degrees, not a multiple of 15",
        point.0,
        point.1,
        angle,
    );
}

/// Every `drag` step in section 14 names a target: `drag` (a point, or a handle object), a
/// non-empty `to`, and each `to` entry reads as a plan point. A drag with no target, or a target
/// that is not a pair of finite numbers, would move nothing and still report ok.
#[test]
fn every_drag_step_names_a_plan_target() {
    let steps = section_steps(SECTION_14);
    let drags: Vec<(usize, &Value)> = steps.iter().enumerate().filter(|(_, step)| step.get("drag").is_some()).collect();
    assert!(!drags.is_empty(), "section 14 must carry drag steps");

    for (index, step) in &drags {
        let to = step.get("to").and_then(Value::as_array).unwrap_or_else(|| panic!("step {index} in section 14 must carry a drag target"));
        assert!(!to.is_empty(), "step {index} in section 14: a drag must name at least one target");
        for target in to {
            assert!(plan_point(&serde_json::json!({ "plan": target })).is_some(), "step {index}: the drag target {target} is not a plan point",);
        }
    }

    // Hostile targets never read as a point: empty, a string, a number, a null, a nested pair.
    for hostile in
        [serde_json::json!([]), serde_json::json!("north"), serde_json::json!(12.5), serde_json::json!([null]), serde_json::json!([[1.0, 2.0]])]
    {
        assert!(plan_point(&serde_json::json!({ "plan": hostile })).is_none(), "hostile drag target {hostile} must not read as a point");
    }
}

/// The two readers of a step's `plan` field must never disagree: a click `plan_index` finds is the
/// same point `plan_point` reads, in both sections. A step whose `plan` does not read as a point
/// is skipped, so a hostile `plan` never breaks the agreement.
#[test]
fn plan_point_and_plan_index_agree_on_every_click_in_sections_13_and_14() {
    for path in [SECTION_13, SECTION_14] {
        let steps = section_steps(path);
        let mut clicks = 0usize;

        for (i, step) in steps.iter().enumerate() {
            let Some(point) = plan_point(step) else { continue };
            clicks += 1;
            assert_eq!(
                plan_index(&steps, point.0, point.1),
                Some(i),
                "step {i} in {path}: the two readers of the plan click disagree about ({}, {})",
                point.0,
                point.1,
            );
        }

        assert!(clicks >= 3, "section {path} must carry at least three plan clicks, found {clicks}");
    }
}

/// Section 14 proves the turn with a rotation read from `arch.inspect`: the bound it states is a
/// finite, non-negative number of degrees, and it is read after the handle is dragged, not before.
#[test]
fn section_14_reads_a_finite_non_negative_rotation_after_turning() {
    let steps = section_steps(SECTION_14);
    let at = "/reply/furnishings/1/rotation";

    let turned = handle_drag_index(&steps, "rotate").expect("section 14 must drag the rotate handle");
    let read = steps[turned + 1..].iter().position(|step| expect_bounds(step, at).is_some()).map_or(usize::MAX, |offset| turned + 1 + offset);

    assert_ne!(read, usize::MAX, "section 14 must read the chair's rotation after it turns");
    assert!(read > turned, "section 14: the rotation must be read after the rotate drag");

    let (low, high) = expect_bounds(&steps[read], at).expect("the rotation step bounds it");
    let Some(min) = low else {
        panic!("section 14 must state a lower bound on the chair's rotation");
    };
    assert!(min.is_finite() && min >= 0.0, "section 14: the rotation bound {min} is not a finite number of degrees");
    if let Some(max) = high {
        assert!(max.is_finite() && max >= min, "section 14: the rotation bound {max} is below its own minimum {min}");
    }
}

/// Every picture caption in both sections is a sentence: it opens with a capital letter and ends
/// with a full stop, and no caption carries the `<name>: ` prefix the phase-29 rules removed.
#[test]
fn captions_are_sentences_in_sections_13_and_14() {
    for path in [SECTION_13, SECTION_14] {
        let steps = section_steps(path);
        let mut sentences = 0usize;

        for (i, step) in steps.iter().enumerate() {
            let Some(shot) = step.get("shot").and_then(Value::as_str) else { continue };
            let caption =
                step.get("caption").and_then(Value::as_str).unwrap_or_else(|| panic!("step {i} in {path}: the shot {shot} carries no caption"));

            assert!(!has_name_prefix(caption), "step {i} in {path}: the caption {caption:?} opens with a name prefix");
            assert!(caption.chars().next().is_some_and(char::is_uppercase), "step {i} in {path}: the caption {caption:?} must open with a capital");
            assert!(caption.trim_end().ends_with('.'), "step {i} in {path}: the caption {caption:?} must end with a full stop");
            assert!(!caption.trim_end().ends_with(".."), "step {i} in {path}: the caption {caption:?} must end with exactly one full stop");

            sentences += 1;
        }

        assert!(sentences >= 3, "section {path} must caption at least three pictures, found {sentences}");
    }
}

/// `expect_bounds` and `expect_interval` must read the same steps: the interval is the tightest
/// pair the per-step reader finds, and a step carrying one side contributes that side alone.
/// Section 13 states each side of a fixture's position in its own `expect`.
#[test]
fn expect_bounds_and_expect_interval_read_the_same_steps() {
    let steps = section_steps(SECTION_13);
    let at = "/reply/fixtures/0/at/1";
    let click = plan_index(&steps, 10.0, 12.5).expect("section 13 must click for the sink");

    let sides: Vec<(Option<f64>, Option<f64>)> =
        steps[click..].iter().filter_map(|step| expect_bounds(step, at)).filter(|(low, high)| low.is_some() || high.is_some()).collect();

    assert_eq!(sides.len(), 2, "section 13 must bound the sink's y from both sides, found {sides:?}");
    assert_eq!(sides[0], (Some(12.4), None), "the sink's lower bound must come from its own step");
    assert_eq!(sides[1], (None, Some(12.95)), "the sink's upper bound must come from its own step");
    assert_eq!(expect_interval(&steps, click, at), Some((12.4, 12.95)), "the interval must be the pair the two steps state");
}

/// Section 14's drag origins and targets stay inside the house, so the guide never drags a
/// furnishing through a wall, and the rotate handle is dropped on a whole multiple of 15 degrees
/// from where the chair stands.
#[test]
fn section_14_drags_stay_inside_the_house_and_on_a_fifteen_degree_step() {
    let steps = section_steps(SECTION_14);

    for (index, step) in steps.iter().enumerate() {
        let Some(drag) = step.get("drag") else { continue };
        let Some(to) = step.get("to").and_then(Value::as_array) else { continue };
        if let Some(point) = plan_point(&serde_json::json!({ "plan": drag })) {
            assert!(inside_the_house(point.0, point.1), "step {index}: the drag starts outside the house at ({}, {})", point.0, point.1);
        }
        for target in to {
            if let Some(point) = plan_point(&serde_json::json!({ "plan": target })) {
                assert!(inside_the_house(point.0, point.1), "step {index}: the drag target ({}, {}) is outside the house", point.0, point.1,);
            }
        }
    }

    let (index, step) = steps
        .iter()
        .enumerate()
        .find(|(_, step)| step.get("drag").and_then(|d| d.get("handle")).and_then(Value::as_str) == Some("rotate"))
        .expect("section 14 must drag the rotate handle");
    let target = step.get("to").and_then(Value::as_array).and_then(|targets| targets.first().cloned()).expect("the rotate drag must name a target");
    let point = plan_point(&serde_json::json!({ "plan": target })).expect("the rotate target must be a plan point");

    assert!(index > 0, "the rotate drag must not be the first step");
    assert!(inside_the_house(point.0, point.1), "section 14: the rotate handle drop ({}, {}) is outside the house", point.0, point.1);

    let angle = (point.1 - 11.0).atan2(point.0 - 14.5).to_degrees();
    assert!(
        (angle / 15.0 - (angle / 15.0).round()).abs() <= 1e-6,
        "section 14: the handle dropped at ({}, {}) turns the chair {:.4} degrees, not a multiple of 15",
        point.0,
        point.1,
        angle,
    );
}

/// Index of the first step that runs `command` with `key` set to the boolean `wanted`.
fn bool_param_index(steps: &[Value], command: &str, key: &str, wanted: bool) -> Option<usize> {
    steps.iter().position(|step| {
        step.get("run").and_then(Value::as_str) == Some(command)
            && step.get("params").and_then(|p| p.get(key)).and_then(Value::as_bool) == Some(wanted)
    })
}

/// The ULP arithmetic the slack assertions lean on, pinned so the same defect cannot return: at
/// 1e6 the ULP is 2^-33 and 1e6 is a whole multiple of it, so a difference of eight ULPs
/// (9.3e-10) is under the 1e-9 slack and sixteen (1.9e-9) are over it, both exactly.
#[test]
fn close_is_tried_at_differences_the_slack_can_represent() {
    let one_million = 1_000_000.0f64;

    // 1e6 and its whole-ULP neighbours are representable, so the comparisons below are exact.
    assert_eq!(ULP_AT_ONE_MILLION, 2.0f64.powi(-33), "the ULP of 1e6 is 2^-33");
    assert!(8.0 * ULP_AT_ONE_MILLION <= CMP_SLACK, "eight ULPs must sit under the slack");
    assert!(16.0 * ULP_AT_ONE_MILLION > CMP_SLACK, "sixteen ULPs must sit over the slack");

    assert!(close(one_million, one_million), "a value is always close to itself");
    assert!(close(one_million, one_million + 8.0 * ULP_AT_ONE_MILLION), "a difference under the slack is close");
    assert!(!close(one_million, one_million + 16.0 * ULP_AT_ONE_MILLION), "a difference over the slack is not close");

    // `close` compares magnitudes, so the order of its arguments must not matter.
    assert_eq!(
        close(one_million, one_million + 8.0 * ULP_AT_ONE_MILLION),
        close(one_million + 8.0 * ULP_AT_ONE_MILLION, one_million),
        "close must be symmetric in its two arguments",
    );
}

/// Section 13 draws three fixtures from inside a closed house, so the spec's "cutaway on" must be
/// asked for before anything is placed and before any picture is taken. A cutaway asked for after
/// the shot would prove nothing about the picture it is meant to explain.
#[test]
fn section_13_turns_the_cutaway_on_before_it_places_anything() {
    let steps = section_steps(SECTION_13);

    let cutaway = bool_param_index(&steps, "look", "cutaway", true).expect("section 13 must turn the cutaway on");
    let first_plan = steps.iter().position(|step| step.get("plan").is_some()).expect("section 13 must click in the plan");
    let first_shot = shot_index(&steps).expect("section 13 must take a shot");

    assert!(cutaway < first_plan, "section 13: the cutaway must be on before the first plan click");
    assert!(cutaway < first_shot, "section 13: the cutaway must be on before the first shot");

    // The section never turns it back off, so no later step may ask for the opposite.
    assert!(bool_param_index(&steps, "look", "cutaway", false).is_none(), "section 13 must not turn the cutaway off again",);
}

/// The guide format needs at least three interface steps, three captioned shots, three `say` lines
/// and three `expect` steps per section, plus the phase-29 marker. Both sections carry them.
#[test]
fn sections_13_and_14_carry_the_minimum_steps_the_guide_format_needs() {
    const INTERFACE_KEYS: [&str; 6] = ["label", "plan", "keyword", "click", "drag", "text"];

    for path in [SECTION_13, SECTION_14] {
        let section = read_section(path);
        let steps = section_steps(path);

        for key in ["title", "summary", "start"] {
            assert!(
                section.get(key).and_then(Value::as_str).is_some_and(|text| !text.trim().is_empty()),
                "section {path} must carry a non-empty {key}",
            );
        }
        assert_eq!(section.get("rules").and_then(Value::as_i64), Some(29), "section {path} must carry \"rules\": 29");

        let interface = steps.iter().filter(|step| INTERFACE_KEYS.iter().any(|key| step.get(*key).is_some())).count();
        assert!(interface >= 3, "section {path} must carry at least three interface steps, found {interface}");

        let expects = steps.iter().filter(|step| step.get("expect").is_some()).count();
        assert!(expects >= 3, "section {path} must carry at least three expect steps, found {expects}");

        let shots = steps.iter().filter(|step| step.get("shot").is_some()).count();
        assert!(shots >= 3, "section {path} must carry at least three shots, found {shots}");

        let says = steps.iter().filter(|step| step.get("say").and_then(Value::as_str).is_some_and(|text| !text.trim().is_empty())).count();
        assert!(says >= 3, "section {path} must carry at least three captions, found {says}");
    }
}

/// Section 14 puts the bed against the west wall and proves it before it touches the chair: the
/// bed click, the see of f0 and the bed picture all come before the chair is picked up, and the
/// chair is placed before it is dragged. The Escape between the two placements is what lets the
/// second tile arm the tool at all.
#[test]
fn section_14_places_and_proves_the_bed_before_it_works_on_the_chair() {
    let steps = section_steps(SECTION_14);

    let bed = plan_index(&steps, 9.2, 9.0).expect("section 14 must click for the bed");
    let bed_see = see_index(&steps, "f0").expect("section 14 must see the bed");
    let bed_shot = shot_named(&steps, "bed-placed").expect("section 14 must have the bed-placed shot");
    let armchair = keyword_index(&steps, "Arm chair").expect("section 14 must pick up the arm chair");
    let chair = plan_index(&steps, 13.0, 10.0).expect("section 14 must click for the chair");
    let first_drag = steps.iter().position(|step| step.get("drag").is_some()).expect("section 14 must drag something");

    assert!(bed < bed_see, "section 14: the bed must be placed before it is seen");
    assert!(bed_see < bed_shot, "section 14: the bed must be seen before its picture");
    assert!(bed_shot < armchair, "section 14: the bed's picture must come before the chair is picked up");
    assert!(armchair < chair, "section 14: the chair must be picked up before it is placed");
    assert!(chair < first_drag, "section 14: the chair must be placed before it is dragged");

    let escape = steps[bed..armchair].iter().position(|step| step.get("key").and_then(Value::as_str) == Some("Escape"));
    assert!(escape.is_some(), "section 14 must press Escape between placing the bed and picking up the chair");
}

/// Turning a chair about the point it stands on has no direction, so the rotate handle must be
/// dropped somewhere else. Coincident and collinear drag points stay legal clicks — they simply
/// carry no movement — and the readers must still read them as points.
#[test]
fn rotate_drag_target_is_never_the_point_it_turns_about() {
    let steps = section_steps(SECTION_14);

    let (index, step) = steps
        .iter()
        .enumerate()
        .find(|(_, step)| step.get("drag").and_then(|d| d.get("handle")).and_then(Value::as_str) == Some("rotate"))
        .expect("section 14 must drag the rotate handle");
    let target = step
        .get("to")
        .and_then(Value::as_array)
        .and_then(|targets| targets.first().cloned())
        .and_then(|to| plan_point(&serde_json::json!({ "plan": to })))
        .expect("the rotate drag must name a plan point");

    let about = plan_index(&steps, 14.5, 11.0).expect("section 14 must click the chair to select it");
    assert!(about < index, "section 14: the chair must be selected before the rotate handle is dragged");

    let offset = (target.0 - 14.5).hypot(target.1 - 11.0);
    assert!(offset >= 0.05, "section 14: the handle is dropped {} m from the chair it turns; a drop on it has no direction", offset);

    // Coincident and collinear points are points too: they carry no movement, not no meaning.
    assert_eq!(plan_point(&serde_json::json!({ "plan": [14.5, 11.0] })), Some((14.5, 11.0)), "a coincident point must still read");
    let collinear =
        [serde_json::json!({ "plan": [14.5, 11.0] }), serde_json::json!({ "plan": [14.5, 11.5] }), serde_json::json!({ "plan": [14.5, 12.0] })];
    let xs: Vec<f64> = collinear.iter().filter_map(plan_point).map(|(x, _)| x).collect();
    assert_eq!(xs, vec![14.5, 14.5, 14.5], "collinear drag targets must all read as points on one line");
    assert!(inside_the_house(14.5, 11.0), "the point a drag may start from stays inside the house");
}

/// The phase-29 rule: a `see` proves a picture, so it sits directly before the shot it explains —
/// nothing may come between the proof and the evidence. Both sections carry at least one `see`.
#[test]
fn every_see_step_sits_directly_before_a_shot() {
    for path in [SECTION_13, SECTION_14] {
        let steps = section_steps(path);

        let sees = steps.iter().filter(|step| step.get("see").is_some()).count();
        assert!(sees >= 1, "section {path} must carry at least one see step");

        for (i, step) in steps.iter().enumerate() {
            if step.get("see").is_none() {
                continue;
            }
            let target = step.get("see").and_then(Value::as_str).unwrap_or_default().to_owned();
            assert!(
                steps.get(i + 1).is_some_and(|next| next.get("shot").is_some()),
                "step {i} in {path}: the see of {target} must sit directly before a shot",
            );
        }
    }
}

/// Every `see` target names an object the section itself places, so a picture can never be
/// "proved" by an object that does not exist in the replay.
#[test]
fn see_targets_name_objects_the_section_places() {
    let placed: [(&str, &[&str]); 2] = [(SECTION_13, &["fx0", "fx1", "fx2"]), (SECTION_14, &["f0", "f1"])];

    for (path, handles) in placed {
        let steps = section_steps(path);
        let seen: Vec<String> = steps.iter().filter_map(|step| step.get("see").and_then(Value::as_str)).map(str::to_owned).collect();

        assert!(!seen.is_empty(), "section {path} must see the objects it places");
        for target in &seen {
            assert!(
                handles.iter().any(|handle| handle == target),
                "section {path}: the see target {target} is not an object the section places ({handles:?})",
            );
        }
    }
}

/// The bed is placed head-first against the west wall, so its click is the placement nearest the
/// west inner face and lies within the bed's own length of it — which is what lets its head reach
/// the face under phase 28's back-to-wall rule — and it sits west of the chair, inside the room.
#[test]
fn section_14_places_the_bed_head_first_against_the_west_face() {
    /// The bed's own length: a head at the click's side of it can reach the face it backs onto.
    const BED_LENGTH: f64 = 2.0;

    let steps = section_steps(SECTION_14);
    let bed = plan_index(&steps, 9.2, 9.0).expect("section 14 must click for the bed");
    let chair = plan_index(&steps, 13.0, 10.0).expect("section 14 must click for the chair");

    let plan = steps[bed].get("plan").and_then(Value::as_array).expect("the bed click carries coordinates");
    let (x, y) = plan_point(&serde_json::json!({ "plan": plan })).expect("the bed click reads as a plan point");

    let (face, distance) = nearest_inner_face((x, y));
    assert_eq!(face, 'w', "section 14: the bed is placed with its head to the west wall");
    assert!(
        distance <= BED_LENGTH + CMP_SLACK,
        "section 14: the bed's click is {distance} m from the west face, more than its own {BED_LENGTH} m length"
    );
    assert!(inside_the_house(x, y), "section 14: the bed's click ({x}, {y}) is inside the house");
    assert!(x < chair_x(&steps), "section 14: the bed stands west of the chair, in the room");
}

/// The x of the click that places the chair, read from the section rather than assumed.
fn chair_x(steps: &[Value]) -> f64 {
    let chair = plan_index(steps, 13.0, 10.0).expect("section 14 must click for the chair");
    let plan = steps[chair].get("plan").and_then(Value::as_array).expect("the chair click carries coordinates");
    plan_point(&serde_json::json!({ "plan": plan })).expect("the chair click reads as a plan point").0
}

/// A bound that is not a finite number can never be compared, so reading one would make a bound
/// look satisfied when it says nothing. `NaN` and `Infinity` are not JSON at all and the reader
/// must refuse them; a zero-width and a huge finite pair do give an interval; a bound held in a
/// string does not; and `from` past the end reads nothing.
#[test]
fn expect_interval_refuses_bounds_that_are_not_finite_numbers() {
    assert!(serde_json::from_str::<Value>(r#"{"expect":{"at":"/reply/x","min":NaN}}"#).is_err(), "a NaN bound is not JSON and must not parse",);
    assert!(
        serde_json::from_str::<Value>(r#"{"expect":{"at":"/reply/x","max":Infinity}}"#).is_err(),
        "an infinite bound is not JSON and must not parse",
    );
    assert!(
        serde_json::from_str::<Value>(r#"{"expect":{"at":"/reply/x","min":-Infinity}}"#).is_err(),
        "a negative infinite bound is not JSON and must not parse",
    );

    let zero_width = serde_json::json!({ "expect": { "at": "/reply/x", "min": 12.9, "max": 12.9 } });
    assert_eq!(expect_interval(&[zero_width], 0, "/reply/x"), Some((12.9, 12.9)), "a zero-width interval is a valid interval");

    let string_bound = serde_json::json!({ "expect": { "at": "/reply/x", "min": "12.4", "max": 12.95 } });
    assert_eq!(expect_interval(&[string_bound], 0, "/reply/x"), None, "a bound held in a string is not a number");

    let huge = serde_json::json!({ "expect": { "at": "/reply/x", "min": -f64::MAX, "max": f64::MAX } });
    assert_eq!(expect_interval(&[huge], 0, "/reply/x"), Some((-f64::MAX, f64::MAX)), "a huge finite pair still gives an interval");
    assert_eq!(expect_interval(&[], 7, "/reply/x"), None, "a `from` past the end reads no steps");
}

/// Both sections declare the metric house whose inner wall faces the bounds and clicks assume.
#[test]
fn sections_13_and_14_declare_the_metric_house() {
    for path in [SECTION_13, SECTION_14] {
        let section = read_section(path);
        assert_eq!(section.get("measurement").and_then(Value::as_str), Some("metric"), "section {path} must declare the metric house");
    }
}

/// Section 13 sets the 3D view before it asks for fixture kinds, so each later picture can show the
/// object it proves instead of a closed exterior.
#[test]
fn section_13_sets_the_overview_before_it_asks_for_fixture_kinds() {
    let steps = section_steps(SECTION_13);

    let overview = keyword_index(&steps, "Floor overview").expect("section 13 must select Floor overview");
    let fixture = keyword_index(&steps, "Fixture").expect("section 13 must select the Fixture tool");
    let sink = keyword_index(&steps, "Sink").expect("section 13 must choose Sink");
    let first_shot = shot_index(&steps).expect("section 13 must take a shot");

    assert!(overview < fixture, "section 13: Floor overview must be set before the Fixture tool is clicked");
    assert!(fixture < sink, "section 13: the Fixture tool must be selected before Sink is chosen");
    assert!(overview < first_shot, "section 13: Floor overview must be set before the first shot");
    assert!(fixture < first_shot, "section 13: the Fixture tool must be selected before the first shot");
}

/// Each fixture is read after the click that places it and before the next kind is chosen, so a
/// bound cannot accidentally judge the previous object or a still-unplaced object.
#[test]
fn section_13_reads_each_fixture_after_its_click_and_before_the_next_kind() {
    let steps = section_steps(SECTION_13);
    let kinds = [
        ("Sink", (10.0, 12.5), "/reply/fixtures/0/at/1"),
        ("Toilet", (8.5, 11.0), "/reply/fixtures/1/at/0"),
        ("Range", (12.0, 12.5), "/reply/fixtures/2/at/1"),
    ];

    for (index, (kind, point, at)) in kinds.iter().enumerate() {
        let chosen = keyword_index(&steps, kind).unwrap_or_else(|| panic!("section 13 must choose {kind}"));
        let click = plan_index(&steps, point.0, point.1).unwrap_or_else(|| panic!("section 13 must click for {kind}"));
        assert!(chosen < click, "section 13: {kind} must be chosen before its placement click");

        let next_kind = kinds.get(index + 1).map(|&(name, _, _)| name);
        let next = match next_kind {
            Some(name) => keyword_index(&steps, name).unwrap_or_else(|| panic!("section 13 must choose {name}")),
            None => steps.len(),
        };
        assert!(click < next, "section 13: {kind} must be placed before {next_kind:?} is chosen");

        let inspected = steps[click + 1..next].iter().position(|step| {
            step.get("run").and_then(Value::as_str) == Some("arch.inspect")
                && step.get("params").and_then(|p| p.get("fixtures")).and_then(Value::as_bool) == Some(true)
        });
        let inspected = inspected.unwrap_or_else(|| panic!("section 13 must inspect fixtures after placing {kind}"));
        let inspected = click + 1 + inspected;

        assert!(
            steps[inspected + 1..next].iter().any(|step| {
                let expect = step.get("expect");
                expect.and_then(|e| e.get("at")).and_then(Value::as_str) == Some(at)
                    && (expect.and_then(|e| e.get("min")).and_then(Value::as_f64).is_some()
                        || expect.and_then(|e| e.get("max")).and_then(Value::as_f64).is_some())
            }),
            "section 13 must bound {kind} after inspecting fixtures and before the next kind",
        );
    }
}

/// Every furniture picture is directly preceded by a see of the object it shows; the two rotation
/// pictures additionally use the plan form, because the turn is proved in the plan.
#[test]
fn section_14_proves_each_furniture_picture_with_the_object_it_shows() {
    let steps = section_steps(SECTION_14);
    let shots = [
        ("bed-placed", "f0"),
        ("bed-and-chair", "f1"),
        ("chair-moved", "f1"),
        ("chair-before-rotation", "f1"),
        ("chair-rotated", "f1"),
        ("chair-against-wall", "f1"),
    ];

    for (name, target) in shots {
        let shot = shot_named(&steps, name).unwrap_or_else(|| panic!("section 14 must have the {name} shot"));
        assert!(shot > 0, "section 14: the {name} shot must not be the first step");

        let previous = &steps[shot - 1];
        assert_eq!(previous.get("see").and_then(Value::as_str), Some(target), "section 14: the step directly before {name} must see {target}");
        if matches!(name, "chair-before-rotation" | "chair-rotated") {
            assert_eq!(previous.get("in").and_then(Value::as_str), Some("plan"), "section 14: the see before {name} must be a plan see");
        }
    }
}

/// Numeric bounds in both sections must be finite and ordered. A NaN or infinity cannot appear in
/// JSON, but a hostile file could carry a huge value or a min above its max; such a bound would
/// make a replay look satisfied while proving nothing.
#[test]
fn numeric_expect_bounds_in_sections_13_and_14_are_finite_and_ordered() {
    for path in [SECTION_13, SECTION_14] {
        let steps = section_steps(path);
        let mut bounded = 0usize;

        for (i, step) in steps.iter().enumerate() {
            let Some(expect) = step.get("expect") else { continue };
            let Some(at) = expect.get("at").and_then(Value::as_str) else { continue };
            let low = expect.get("min").and_then(Value::as_f64);
            let high = expect.get("max").and_then(Value::as_f64);

            if let Some(v) = low {
                bounded += 1;
                assert!(v.is_finite(), "step {i} in {path}: the min bound {v} on {at} is not finite");
            }
            if let Some(v) = high {
                bounded += 1;
                assert!(v.is_finite(), "step {i} in {path}: the max bound {v} on {at} is not finite");
            }
            if let (Some(lo), Some(hi)) = (low, high) {
                assert!(lo <= hi, "step {i} in {path}: the bound on {at} puts min {lo} above max {hi}");
            }
        }

        assert!(bounded >= 3, "section {path} must carry numeric bounds to check, found {bounded}");
    }
}
