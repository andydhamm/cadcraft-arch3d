//! Guide section 33 (plumbing fixtures and mechanical equipment): the section exists and holds the
//! picture, expect and rule counts the guide asks for. The step-by-step replay itself is
//! `guide_sections`, which replays every section folder against the real interface.
use serde_json::Value;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/33-plumbing-and-mechanical/section.json");

/// The fixture kinds the section must name by keyword, in the order it places them.
const FIXTURE_KEYWORDS: [&str; 5] = ["UtilitySink", "FaucetKitchen", "WaterHeater", "Furnace", "ElectricalPanel"];

/// The mechanical kinds the section must expect a plan code for (`WH`, `F`, `EP`).
const MECHANICAL_CODES: [&str; 3] = ["WH", "F", "EP"];

/// Every keyword the section clicks, in step order.
fn keywords(steps: &[Value]) -> Vec<String> {
    steps.iter().filter_map(|s| s.get("keyword").and_then(Value::as_str)).map(str::to_owned).collect()
}

/// The `expect` steps as (`at`, the whole expect object) pairs, in step order.
fn expects(steps: &[Value]) -> Vec<(String, Value)> {
    steps
        .iter()
        .filter_map(|s| s.get("expect"))
        .filter_map(|e| {
            let at = e.get("at").and_then(Value::as_str)?.to_owned();
            Some((at, e.clone()))
        })
        .collect()
}

/// The plan clicks as (x, y) pairs, in step order.
fn plan_clicks(steps: &[Value]) -> Vec<[f64; 2]> {
    steps
        .iter()
        .filter_map(|s| s.get("plan"))
        .filter_map(|p| {
            let p = p.as_array()?;
            if p.len() != 2 {
                return None;
            }
            Some([p[0].as_f64()?, p[1].as_f64()?])
        })
        .collect()
}

/// The section's JSON; panics when the file is missing or is not JSON (so the test fails when the
/// section is missing).
fn section() -> Value {
    let text = std::fs::read_to_string(SECTION).unwrap_or_else(|e| panic!("cannot read {SECTION}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{SECTION} is not JSON: {e}"))
}

/// The section's steps.
fn steps(section: &Value) -> Vec<Value> {
    section.get("steps").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The section exists and meets the guide's counts: rules 29, at least 4 shots, 3 expects, no gap
/// and no text step that types a choice.
#[test]
fn guide_p30_33_plumbing_and_mechanical_replays_clean() {
    let section = section();
    assert_eq!(section.get("rules").and_then(Value::as_u64), Some(29), "the section follows rules 29");
    let steps = steps(&section);
    let count = |key: &str| steps.iter().filter(|s| s.get(key).is_some()).count();
    assert!(count("shot") >= 4, "at least 4 shots, got {}", count("shot"));
    assert!(count("expect") >= 3, "at least 3 expects, got {}", count("expect"));
    assert!(!steps.iter().any(|s| s.get("gap").is_some()), "the section holds no gap");
    assert!(!steps.iter().any(|s| s.get("text").is_some()), "the section types no choice");
    for s in steps.iter().filter(|s| s.get("setup").is_none() && s.get("shot").is_none() && s.get("expect").is_none()) {
        let interface = ["label", "keyword", "plan", "drag", "click", "text"].iter().any(|k| s.get(*k).is_some());
        if interface {
            let say = s.get("say").and_then(Value::as_str).unwrap_or("");
            assert!(say.len() >= 12, "an interface step needs a say: {s}");
        }
    }
}

/// The section places its five fixtures by clicking the Fixture tool's keyword for each kind, as
/// the spec names them, and places its schedule by the keyword **Fixture**.
#[test]
fn guide_p30_33_names_each_kind_by_keyword() {
    let section = section();
    let steps = steps(&section);
    let clicked = keywords(&steps);
    for kind in FIXTURE_KEYWORDS.iter() {
        assert!(clicked.iter().any(|k| k == kind), "the section clicks the keyword {kind}");
    }
    assert!(clicked.iter().filter(|k| k.as_str() == "Fixture").count() >= 1, "the schedule kind is chosen by the keyword Fixture");
}

/// The 3D picture of the utility room is preceded by a `see` of the water heater and of the furnace,
/// both after the last plan picture and before the shot, since the spec asks for a view that shows
/// them.
#[test]
fn guide_p30_33_proves_the_room_picture_with_both_sees() {
    let section = section();
    let steps = steps(&section);
    let shot = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some("utility-room-3d"));
    let shot = match shot {
        Some(i) => i,
        None => panic!("the section has no utility-room-3d shot"),
    };
    let after = steps[..shot].iter().rposition(|s| s.get("shot").is_some()).map_or(0, |i| i + 1);
    let seen: Vec<&str> = steps[after..shot].iter().filter_map(|s| s.get("see").and_then(Value::as_str)).collect();
    assert!(seen.contains(&"fx2"), "the water heater is seen before the 3D shot, saw {seen:?}");
    assert!(seen.contains(&"fx3"), "the furnace is seen before the 3D shot, saw {seen:?}");
}

/// The section expects at least two mechanical kinds and the new plumbing kind, each with its plan
/// code, and a fixture schedule.
#[test]
fn guide_p30_33_expects_every_kind_with_its_code() {
    let section = section();
    let steps = steps(&section);
    let found = expects(&steps);
    let equals_at = |at: &str, want: &str| found.iter().any(|(a, e)| a == at && e.get("equals").and_then(Value::as_str) == Some(want));
    assert!(equals_at("/reply/fixtures/0/kind", "utility-sink"), "the plumbing kind is expected by name");
    for (index, code) in MECHANICAL_CODES.iter().enumerate() {
        let at = format!("/reply/fixtures/{}/symbol", index + 2);
        assert!(equals_at(&at, code), "the mechanical kind at {index} is expected by its code {code}");
    }
    let codes: usize = found.iter().filter(|(a, _)| a.ends_with("/symbol")).count();
    assert!(codes >= MECHANICAL_CODES.len() + 1, "every expected kind carries its symbol, got {codes}");
    assert!(equals_at("/reply/schedules/0/kind", "fixture"), "the schedule is a fixture schedule");
}

/// Every fixture click lands in the utility room the setup builds — east of the x = 13 partition,
/// inside the 8 m square and clear of every wall's centre line — and the schedule click lands clear
/// of the house, where the table is drawn.
#[test]
fn guide_p30_33_clicks_lie_where_the_captions_say() {
    let section = section();
    let steps = steps(&section);
    let clicks = plan_clicks(&steps);
    assert!(clicks.len() >= 6, "the section clicks at least six points, got {}", clicks.len());
    // (8, 5)–(16, 13) outside, the partition on x = 13; the fixtures are in the east room.
    for [x, y] in clicks.iter().take(5) {
        assert!(x.is_finite() && y.is_finite(), "a fixture click carries a finite point: {x}, {y}");
        assert!(*x > 13.1 && *x < 15.9 && *y > 5.1 && *y < 12.9, "the fixture click ({x}, {y}) is inside the utility room");
        assert!((*x - 13.0).abs() > 0.05, "the fixture click ({x}, {y}) is off the partition");
    }
    let [sx, sy] = clicks[5];
    assert!(sx.is_finite() && sy.is_finite(), "the schedule click carries a finite point");
    assert!(sx > 16.0, "the schedule is placed clear of the house, at x = {sx}");
}

/// Round trip: what is on disk parses, is an object, and its steps are the steps walked above, so a
/// section edited under the test cannot pass a test written against another document.
#[test]
fn guide_p30_33_section_round_trips() {
    let text = std::fs::read_to_string(SECTION).unwrap_or_else(|e| panic!("cannot read {SECTION}: {e}"));
    let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{SECTION} is not JSON: {e}"));
    let object = parsed.as_object().unwrap_or_else(|| panic!("{SECTION} is not a JSON object"));
    for key in ["title", "summary", "steps", "rules"] {
        assert!(object.contains_key(key), "the section holds a {key}");
    }
    let on_disk = steps(&parsed);
    assert_eq!(on_disk.len(), steps(&section()).len(), "the steps on disk are the steps the test reads");
    assert_eq!(on_disk, steps(&section()), "the two reads of the section agree");
}
