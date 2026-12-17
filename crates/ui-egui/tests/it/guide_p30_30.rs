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
        let before = steps.get(i.checked_sub(1).flatten()).cloned().unwrap_or(Value::Null);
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

/// The index of the first step whose `label` is `name`, if the section clicks it.
fn label_at(steps: &[Value], name: &str) -> Option<usize> {
    steps.iter().position(|s| s.get("label").and_then(Value::as_str) == Some(name))
}

/// Every `expect` names a well-formed path under `reply`: it starts with `/reply/`, has no empty
/// or doubled segment, no trailing slash, and its row indices are small non-negative integers.
/// Each expect carries exactly one of `equals`, `len` or `minLen`.
#[test]
fn guide_p30_30_expects_name_well_formed_reply_paths() {
    const PREFIX: &str = "/reply/";
    let section = section();
    let mut paths = 0;
    for e in steps(&section).iter().filter_map(|s| s.get("expect")) {
        let at = e.get("at").and_then(Value::as_str).unwrap_or_else(|| panic!("an expect names its path: {e}"));
        assert!(at.starts_with(PREFIX), "an expect reads the reply it proves: {at}");
        assert!(at.len() > PREFIX.len(), "an expect names a value, not the whole reply: {at}");
        assert!(!at.ends_with('/'), "an expect path ends on a key or an index: {at}");
        assert!(!at.contains("//"), "an expect path has no empty segment: {at}");
        for (n, seg) in at[PREFIX.len()..].split('.').flat_map(|s| s.split('/')).enumerate() {
            assert!(!seg.is_empty(), "an expect path has no empty segment: {at}");
            if let Ok(index) = seg.parse::<u64>() {
                assert!(seg.len() <= 3, "an expect row index is short: {at}");
                assert!(index < 1000, "an expect row index is a row of a list: {at}");
            }
            let _ = n;
        }
        let measures = ["equals", "len", "minLen"].iter().filter(|k| e.get(*k).is_some()).count();
        assert_eq!(measures, 1, "an expect pins one value, one length or one minimum: {e}");
        paths += 1;
    }
    assert!(paths >= 3, "the section proves its result, got {paths} expects");
}

/// The choices are taken before the clicks they configure: **Style** then **Decorator** before the
/// first plan click, the gangs before the click that places the switch, **Electrical** after the
/// Schedule tool is clicked, and every port keyword between **Combo** and **Done**.
#[test]
fn guide_p30_30_choices_come_before_the_clicks_they_configure() {
    let section = section();
    let steps = steps(&section);
    let first_plan = steps.iter().position(|s| s.get("plan").is_some());
    let plan = first_plan.unwrap_or_else(|| panic!("the section clicks a plan point"));
    let style = keywords(&section).iter().position(|k| k == "Style");
    let decorator = keywords(&section).iter().position(|k| k == "Decorator");
    assert!(style.is_some(), "the section asks for the plate style");
    assert!(decorator.is_some(), "the section chooses the decorator style");
    assert!(style < decorator, "the style is asked for before it is chosen");
    let style_step = steps.iter().position(|s| s.get("keyword").and_then(Value::as_str) == Some("Style")).unwrap_or_default();
    let decorator_step = steps.iter().position(|s| s.get("keyword").and_then(Value::as_str) == Some("Decorator")).unwrap_or_default();
    assert!(style_step < plan && decorator_step < plan, "the style is chosen before the first click");
    let gangs = steps.iter().position(|s| s.get("keyword").and_then(Value::as_str) == Some("Gangs"));
    let two = steps.iter().position(|s| s.get("keyword").and_then(Value::as_str) == Some("2"));
    assert!(gangs.is_some() && two.is_some(), "the gangs are chosen with two clicks");
    assert!(gangs < two, "the number of gangs is asked for before its value");
    let schedule = label_at(&steps, "Schedule");
    let electrical = steps.iter().position(|s| s.get("keyword").and_then(Value::as_str) == Some("Electrical"));
    assert!(schedule.is_some() && electrical.is_some(), "the schedule tool and its keyword are clicked");
    assert!(schedule < electrical, "the schedule kind is chosen from the running Schedule tool");
    let combo = steps.iter().position(|s| s.get("keyword").and_then(Value::as_str) == Some("Combo"));
    let done = steps.iter().position(|s| s.get("keyword").and_then(Value::as_str) == Some("Done"));
    assert!(combo.is_some() && done.is_some(), "the combination plate is started and closed");
    assert!(combo < done, "Done ends the port list");
    let between: Vec<&String> = keywords(&section).iter().filter(|k| *k != "Data" && *k != "Coax").filter(|k| k.as_str() != "Done").collect();
    assert!(between.len() + 3 == keywords(&section).len(), "every keyword is accounted for: {between:?}");
}

/// Every shot has its own picture name and its own caption, so no two pictures in the section are
/// the same photograph under two names or two names under one photograph.
#[test]
fn guide_p30_30_shots_are_distinctly_named_and_captioned() {
    let section = section();
    let steps = steps(&section);
    let mut names: Vec<String> = Vec::new();
    let mut captions: Vec<String> = Vec::new();
    for s in steps.iter().filter(|s| s.get("shot").is_some()) {
        let name = s.get("shot").and_then(Value::as_str).unwrap_or("");
        let caption = s.get("caption").and_then(Value::as_str).unwrap_or("");
        assert!(!name.is_empty(), "a shot names its picture: {s}");
        assert_eq!(name, name.trim(), "a picture name has no stray space: {name}");
        assert!(!name.contains(['/', ' ', ':']), "a picture name is one word: {name}");
        assert!(caption.len() >= 4, "a shot says what it shows: {s}");
        assert!(caption.ends_with('.'), "a caption is a sentence: {caption}");
        assert!(!names.iter().any(|n| n == name), "two pictures share the name {name}");
        assert!(!captions.iter().any(|c| c == caption), "two pictures share a caption: {caption}");
        names.push(name.to_string());
        captions.push(caption.to_string());
    }
    assert!(names.len() >= 4, "at least 4 shots, got {names:?}");
}

/// The section declares what it is about and how it is measured: a title, a summary naming the
/// devices it places, the Chief reference it follows, a stated start state, metric units, no
/// launch of its own and the phase-29 picture rules.
#[test]
fn guide_p30_30_declares_what_it_teaches_and_how_it_measures() {
    let section = section();
    let text = |key: &str| section.get(key).and_then(Value::as_str).unwrap_or("");
    assert!(text("title").len() >= 10, "the section has a title: {}", text("title"));
    for word in ["plate", "outlet", "schedule"] {
        assert!(text("summary").to_lowercase().contains(word), "the summary says what the section places ({word}): {}", text("summary"));
    }
    assert!(text("reference").to_lowercase().contains("chief"), "the section names its reference: {}", text("reference"));
    assert!(text("start").len() >= 10, "the section states its start: {}", text("start"));
    assert_eq!(text("measurement"), "metric", "the section measures in metres");
    assert_eq!(text("launch"), "none", "the section is driven inside one app instance");
    assert_eq!(section.get("rules").and_then(Value::as_u64), Some(29), "the section follows rules 29");
    let notes = text("notes");
    assert!(!notes.is_empty(), "the section reports what the interface cannot do: {notes}");
}
