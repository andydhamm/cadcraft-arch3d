//! Guide section 32, part 1 (light fixtures from the Library): the section exists and holds the
//! picture, expect and rule counts the guide asks for. The step-by-step replay itself is
//! `guide_sections`, which replays every section folder against the real interface.
use serde_json::Value;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/32-light-fixtures/section.json");

/// The section's JSON; panics when the file is missing or is not JSON.
fn section() -> Value {
    let text = std::fs::read_to_string(SECTION).unwrap_or_else(|e| panic!("cannot read {SECTION}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{SECTION} is not JSON: {e}"))
}

/// The section's steps.
fn steps(section: &Value) -> Vec<Value> {
    section.get("steps").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The section exists and meets the guide's counts: rules 29, at least 4 shots and 3 expects, no
/// gap, numeric text only, the Library scrolled to the copy button, and a say on each interface step.
#[test]
fn guide_p30_32_light_fixtures_replays_clean() {
    let section = section();
    assert_eq!(section.get("rules").and_then(Value::as_u64), Some(29), "the section follows rules 29");
    let steps = steps(&section);
    let count = |key: &str| steps.iter().filter(|s| s.get(key).is_some()).count();
    assert!(count("shot") >= 4, "at least 4 shots, got {}", count("shot"));
    assert!(count("expect") >= 3, "at least 3 expects, got {}", count("expect"));
    assert!(!steps.iter().any(|s| s.get("gap").is_some()), "the section holds no gap");
    for s in steps.iter().filter(|s| s.get("text").is_some()) {
        let t = s.get("text").and_then(Value::as_str).unwrap_or("");
        assert!(t.parse::<f64>().is_ok(), "a text step types a number: {s}");
    }
    assert!(
        steps.iter().any(|s| {
            s.get("scroll").and_then(Value::as_str) == Some("Library") && s.get("to").and_then(Value::as_str) == Some("Copy to User Catalog")
        }),
        "the Library is scrolled to Copy to User Catalog"
    );
    for s in steps.iter().filter(|s| s.get("setup").is_none() && s.get("shot").is_none() && s.get("expect").is_none()) {
        let interface = ["label", "keyword", "plan", "drag", "click", "text"].iter().any(|k| s.get(*k).is_some());
        if interface {
            let say = s.get("say").and_then(Value::as_str).unwrap_or("");
            assert!(say.len() >= 12, "an interface step needs a say: {s}");
        }
    }
}

/// The lamp half of the section: the section leaves the User catalog filter, clicks the Lamp tile in
/// the Library, copies it to the user catalog, gives the copy a lumen and colour-temperature answer,
/// places it, sees it as `f0`, and proves its light from `arch.inspect`.
#[test]
fn guide_p30_32_lamp_copy_lights_the_room() {
    let steps = steps(&section());
    let label = |name: &str| steps.iter().any(|s| s.get("label").and_then(Value::as_str) == Some(name));

    assert!(
        steps.iter().any(|s| label("Lamp") && s.get("in").and_then(Value::as_str) == Some("Library")),
        "the section clicks the Lamp tile in the Library"
    );
    assert!(
        steps.iter().filter(|s| label("Copy to User Catalog")).count() >= 2,
        "the section copies both the fixture and the lamp to the user catalog"
    );
    assert!(
        steps.iter().any(|s| label("category: User catalog ×") && s.get("in").and_then(Value::as_str) == Some("Library")),
        "the section leaves the User catalog filter by clicking its chip"
    );

    let temp =
        steps.iter().position(|s| label("Colour temperature (K)")).unwrap_or_else(|| panic!("the section clicks the Colour temperature (K) box"));
    assert!(steps.iter().skip(temp + 1).any(|s| s.get("text").is_some()), "a number is typed into the Colour temperature (K) box");

    let inspect = steps
        .iter()
        .position(|s| {
            s.get("run").and_then(Value::as_str) == Some("arch.inspect")
                && s.get("params").and_then(|p| p.get("furnishings")).and_then(Value::as_bool) == Some(true)
        })
        .unwrap_or_else(|| panic!("the section reads arch.inspect with furnishings: true"));
    assert!(
        steps.iter().skip(inspect + 1).take_while(|s| s.get("run").is_none()).any(|s| s
            .get("expect")
            .and_then(|e| e.get("at"))
            .and_then(Value::as_str)
            .is_some_and(|at| at.contains("/light"))),
        "an expect on a /light path follows the furnishings inspect"
    );

    assert!(steps.iter().any(|s| s.get("see").and_then(Value::as_str) == Some("f0")), "the section sees the placed lamp");

    match (steps.iter().rposition(|s| s.get("shot").is_some()), steps.iter().rposition(|s| s.get("see").is_some())) {
        (Some(shot), Some(see)) => assert!(see < shot, "the last shot at {shot} comes after a see"),
        (_, None) => panic!("every picture of the section follows a see"),
        _ => {}
    }
}
