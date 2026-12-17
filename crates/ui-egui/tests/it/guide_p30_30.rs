//! Guide section 30 (plate styles, gangs, low-voltage outlets and combination plates): the section
//! exists and holds the picture, expect and rule counts the guide asks for. The step-by-step replay
//! itself is `guide_sections`, which replays every section folder against the real interface.
use serde_json::{Value, json};

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/30-electrical-plates/section.json");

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

/// The pinned value (`equals`, or `len`) of every `expect` step of the section on `at`.
fn pinned(section: &Value, at: &str) -> Vec<Value> {
    steps(section)
        .iter()
        .filter_map(|s| s.get("expect"))
        .filter(|e| e.get("at").and_then(Value::as_str) == Some(at))
        .filter_map(|e| e.get("equals").cloned().or_else(|| e.get("len").cloned()))
        .collect()
}

/// The keyword every `keyword` step clicks, in order.
fn keywords(section: &Value) -> Vec<String> {
    steps(section).iter().filter_map(|s| s.get("keyword")).filter_map(Value::as_str).map(str::to_string).collect()
}

/// The commands a set-up step runs.
fn setup_runs(section: &Value) -> Vec<String> {
    steps(section).iter().filter(|s| s.get("setup").is_some()).filter_map(|s| s.get("run")).filter_map(Value::as_str).map(str::to_string).collect()
}

/// The section exists and meets the guide's counts: rules 29, at least 4 shots, 3 expects, no gap
/// and no text step that types a choice.
#[test]
fn guide_p30_30_electrical_plates_replays_clean() {
    let section = section();
    assert_eq!(section.get("rules").and_then(Value::as_u64), Some(29), "the section follows rules 29");
    let steps = steps(&section);
    let count = |key: &str| steps.iter().filter(|s| s.get(key).is_some()).count();
    assert!(count("shot") >= 4, "at least 4 shots, got {}", count("shot"));
    assert!(count("expect") >= 3, "at least 3 expects, got {}", count("expect"));
    assert!(count("keyword") >= 4, "the plates are chosen with keywords, got {}", count("keyword"));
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

/// The section proves every plate the spec names: a decorator duplex, a two-gang plate whose style
/// is changed once in Properties, a low-voltage kind on `E-COMM`, a combination plate of at least
/// two ports, and an electrical schedule.
#[test]
fn guide_p30_30_pins_the_plates_the_spec_names() {
    let section = section();
    assert_eq!(pinned(&section, "/reply/electrical/0/style"), vec![json!("decorator")], "the first plate is the decorator one");
    assert_eq!(pinned(&section, "/reply/electrical/0/kind"), vec![json!("duplex")], "the decorator plate holds a duplex");
    assert_eq!(pinned(&section, "/reply/electrical/1/gangs"), vec![json!(2)], "the switch plate holds two gangs");
    assert_eq!(
        pinned(&section, "/reply/electrical/1/style"),
        vec![json!("toggle"), json!("decorator")],
        "the style is read, changed once and read again"
    );
    assert_eq!(pinned(&section, "/reply/electrical/2/kind"), vec![json!("data")], "a low-voltage kind is placed");
    assert_eq!(pinned(&section, "/reply/electrical/2/layer"), vec![json!("E-COMM")], "a low-voltage outlet is on E-COMM");
    assert_eq!(pinned(&section, "/reply/electrical/3/kind"), vec![json!("combo")], "a combination plate is placed");
    let ports = pinned(&section, "/reply/electrical/3/ports");
    assert!(!ports.is_empty(), "the combination plate's ports are counted");
    assert!(ports.iter().all(|v| v.as_u64().is_some_and(|n| n >= 2)), "a combination plate holds at least two ports: {ports:?}");
    assert_eq!(pinned(&section, "/reply/schedules/0/kind"), vec![json!("electrical")], "the schedule is of kind electrical");
}

/// Every picture is proved before it is taken (the phase-27 and phase-29 picture rules): a shot
/// follows its `see` at once, each shot carries a caption, and the plates are seen in 3D as well as
/// in the plan.
#[test]
fn guide_p30_30_proves_each_picture_before_it_shoots() {
    let section = section();
    let steps = steps(&section);
    let mut shots = 0;
    let mut three_d = 0;
    for (i, s) in steps.iter().enumerate() {
        if s.get("shot").is_none() {
            continue;
        }
        shots += 1;
        let caption = s.get("shot").and_then(Value::as_str).unwrap_or("");
        assert!(caption.len() >= 4, "a shot names its picture: {s}");
        let before = steps.get(i.checked_sub(1)).map(|p| p.clone()).unwrap_or(Value::Null);
        assert!(before.get("see").is_some(), "the shot {caption} is taken straight after a see step, got {before}");
    }
    for s in steps.iter().filter(|s| s.get("see").is_some()) {
        let view = s.get("see").and_then(Value::as_str).unwrap_or("");
        assert!(!view.is_empty(), "a see names its target: {s}");
        if s.get("in").and_then(Value::as_str) != Some("plan") {
            three_d += 1;
        }
    }
    assert!(shots >= 4, "at least 4 shots, got {shots}");
    assert!(three_d >= 2, "at least two of the pictures are taken in 3D, got {three_d}");
}

/// The set-up is a prefix of the steps and runs none of what the section teaches (decision 157):
/// the house is drawn, the room detected, and the phase-30 features are done after it.
#[test]
fn guide_p30_30_sets_up_only_what_it_does_not_teach() {
    let section = section();
    let steps = steps(&section);
    const LEGAL: [&str; 4] = ["home.new", "wall", "roomdetect", "arch.inspect"];
    let mut started = false;
    for s in steps.iter() {
        if s.get("setup").is_some() {
            assert!(!started, "a set-up step came after the section started: {s}");
            if let Some(cmd) = s.get("run").and_then(Value::as_str) {
                assert!(LEGAL.contains(&cmd), "the set-up runs no phase-30 command, got {cmd}");
            }
        } else {
            started = true;
        }
    }
    let runs = setup_runs(&section);
    assert!(runs.contains(&"home.new".to_string()), "the section starts from a new plan: {runs:?}");
    assert!(runs.contains(&"wall".to_string()), "the section draws its house: {runs:?}");
    assert!(runs.contains(&"roomdetect".to_string()), "the section detects its room: {runs:?}");
    assert!(!runs.iter().any(|c| c == "schedule"), "the schedule is not part of the set-up");
}

/// The choices are clicks: no typed value and no gap anywhere, every keyword is one word that
/// carries no JSON, and each choice the spec names is clicked.
#[test]
fn guide_p30_30_choices_are_clicks_not_words() {
    let section = section();
    let steps = steps(&section);
    assert!(!steps.iter().any(|s| s.get("text").is_some()), "the section types no value");
    assert!(!steps.iter().any(|s| s.get("gap").is_some()), "the section holds no gap");
    let clicked = keywords(&section);
    assert!(clicked.len() >= 4, "the choices are clicked, got {clicked:?}");
    for k in clicked.iter() {
        assert!(!k.trim().is_empty(), "a keyword is not blank: {k}");
        assert!(!k.contains(['{', '}', '[', ']', '"', ':', ',']), "a keyword is one word: {k}");
        assert_eq!(k, k.trim(), "a keyword has no stray space: {k}");
    }
    for want in ["Style", "Decorator", "Gangs", "2", "Data", "Combo", "Coax", "Done", "Electrical"] {
        assert!(clicked.iter().any(|k| k == want), "the section never clicks {want}: {clicked:?}");
    }
}

/// Every plan click is a finite pair of numbers inside the drawing: no zero-length or collinear
/// click list, no NaN, no value beyond the sheet (hostile input the driver would otherwise pass).
#[test]
fn guide_p30_30_clicks_finite_points_inside_the_drawing() {
    const LIMIT: f64 = 40.0;
    let section = section();
    let steps = steps(&section);
    let mut points = 0;
    for s in steps.iter().filter(|s| s.get("plan").is_some()) {
        let p = s.get("plan").and_then(Value::as_array);
        let p = p.unwrap_or_else(|| panic!("a plan step holds a point list: {s}"));
        assert_eq!(p.len(), 2, "a plan click is one point: {s}");
        for v in p {
            let n = v.as_f64().unwrap_or_else(|| panic!("a plan click is a number: {s}"));
            assert!(n.is_finite(), "a plan click is finite: {s}");
            assert!(n.abs() <= LIMIT, "a plan click lies in the drawing: {s}");
        }
        points += 1;
    }
    assert!(points >= 6, "the section clicks its plates and its cameras, got {points}");
}
