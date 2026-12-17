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
    let gangs = pinned(&section, "/reply/electrical/1/gangs");
    assert!(gangs.len() >= 2, "the gangs count is read before and after the style change: {gangs:?}");
    assert!(gangs.iter().all(|v| v.as_u64() == Some(2)), "the switch plate holds two gangs and keeps them across the style change: {gangs:?}");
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
        let before = i.checked_sub(1).and_then(|j| steps.get(j)).cloned().unwrap_or(Value::Null);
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
    const CHOICES: [&str; 10] = ["Style", "Decorator", "Gangs", "2", "Data", "Combo", "Coax", "Done", "metal", "Electrical"];
    let all = keywords(&section);
    let accounted = all.iter().filter(|k| CHOICES.contains(&k.as_str())).count();
    assert_eq!(accounted, all.len(), "every keyword is one of the choices the section teaches: {all:?}");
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

/// The devices the section places are read from the reply by index, with no gap: a decorator duplex
/// at 0, a two-gang switch at 1, a low-voltage kind at 2 and the combination plate at 3, and each
/// named kind is proved in that order.
#[test]
fn guide_p30_30_devices_are_reported_by_index_without_gaps() {
    const PREFIX: &str = "/reply/electrical/";
    let section = section();
    let mut indices: Vec<u64> = Vec::new();
    let mut kinds: Vec<String> = Vec::new();
    for e in steps(&section).iter().filter_map(|s| s.get("expect")) {
        let at = e.get("at").and_then(Value::as_str).unwrap_or("");
        let Some(rest) = at.strip_prefix(PREFIX) else { continue };
        let mut parts = rest.split('/');
        if let Some(index) = parts.next().and_then(|s| s.parse::<u64>().ok()) {
            indices.push(index);
        }
        if parts.next() == Some("kind") {
            if let Some(kind) = e.get("equals").and_then(Value::as_str) {
                kinds.push(kind.to_string());
            }
        }
    }
    indices.sort_unstable();
    indices.dedup();
    assert!(!indices.is_empty(), "the section reads its devices out of the reply");
    assert_eq!(indices, vec![0, 1, 2, 3], "the four devices are reported at indices 0 to 3: {indices:?}");
    assert_eq!(kinds, vec!["duplex", "data", "combo"], "the three named kinds are proved in order: {kinds:?}");
}

/// Every plan click is a finite point on the drawing: inside the 8 m square house at (8,5)–(16,13)
/// plus the room the schedule is placed in, and at least four of the clicks land on an inner wall
/// face (x = 8.1, x = 15.9, y = 5.1 or y = 12.9) so a plate is placed against a wall and not in
/// empty space.
#[test]
fn guide_p30_30_plan_clicks_stay_on_the_house_and_on_its_inner_faces() {
    let section = section();
    let steps = steps(&section);
    const TOL: f64 = 0.05;
    const LO: (f64, f64) = (7.9, 4.9);
    const HI: (f64, f64) = (17.9, 13.1);
    let on_face = |x: f64, y: f64| {
        let near = |a: f64, b: f64| (a - b).abs() < TOL;
        near(x, 8.1) || near(x, 15.9) || near(y, 5.1) || near(y, 12.9)
    };
    let mut points = 0;
    let mut faces = 0;
    for s in steps.iter().filter(|s| s.get("plan").is_some()) {
        let p = s.get("plan").and_then(Value::as_array).unwrap_or_else(|| panic!("a plan step holds a point: {s}"));
        assert_eq!(p.len(), 2, "a plan click is one point: {s}");
        let x = p[0].as_f64().unwrap_or_else(|| panic!("a plan click's x is a number: {s}"));
        let y = p[1].as_f64().unwrap_or_else(|| panic!("a plan click's y is a number: {s}"));
        assert!(x.is_finite() && y.is_finite(), "a plan click is finite: {s}");
        assert!(x >= LO.0 && x <= HI.0 && y >= LO.1 && y <= HI.1, "a plan click is on the drawing: {s}");
        if on_face(x, y) {
            faces += 1;
        }
        points += 1;
    }
    assert!(points >= 6, "the section clicks its devices, its cameras and its schedule: {points}");
    assert!(faces >= 4, "at least four clicks land on an inner wall face: {faces}");
}

/// The section paints and schedules what it placed, in that order: the combination plate exists
/// before it is painted with **metal**, the surface report proves the paint, and the electrical
/// schedule is taken last. No header holds a placeholder.
#[test]
fn guide_p30_30_paints_and_schedules_what_it_placed() {
    let section = section();
    let steps = steps(&section);
    let position = |kw: &str| steps.iter().position(|s| s.get("keyword").and_then(Value::as_str) == Some(kw)).unwrap_or(usize::MAX);
    let combo = position("Combo");
    let metal = position("metal");
    let electrical = position("Electrical");
    assert!(combo != usize::MAX, "the section places a combination plate");
    assert!(metal != usize::MAX, "the section paints a plate with metal");
    assert!(electrical != usize::MAX, "the section schedules the devices");
    assert!(combo < metal, "the plate is painted after it is placed: {combo} < {metal}");
    assert!(metal < electrical, "the schedule reads the painted plate: {metal} < {electrical}");
    let surfaces = steps.iter().filter_map(|s| s.get("expect")).filter(|e| e.get("at").and_then(Value::as_str) == Some("/reply/surfaces")).count();
    assert!(surfaces >= 1, "the paint is proved by the surface report");
    for key in ["title", "summary", "reference", "start", "notes"] {
        let text = section.get(key).and_then(Value::as_str).unwrap_or("");
        assert!(!text.contains("TODO") && !text.contains("FIXME") && !text.contains("..."), "the {key} holds no placeholder: {text}");
    }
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

/// Every `see` names an object the section placed, and names it the way its picture is taken: a plan
/// picture proves the wall a plate is on (`w0` to `w3`), a 3D picture proves the device itself
/// (`el0` to `el3`). This is the fault the section reports in its notes: `plan.see` cannot name an
/// electrical device, so the plates are proved in 3D and their walls in the plan.
#[test]
fn guide_p30_30_sees_name_a_wall_in_the_plan_and_a_device_in_3d() {
    let section = section();
    let steps = steps(&section);
    let mut plan_walls: Vec<u64> = Vec::new();
    let mut devices: Vec<u64> = Vec::new();
    for s in steps.iter().filter(|s| s.get("see").is_some()) {
        let target = s.get("see").and_then(Value::as_str).unwrap_or("");
        assert!(!target.is_empty(), "a see names its target: {s}");
        let head: String = target.chars().take_while(|c: &char| !c.is_ascii_digit()).collect();
        // the kind is the letters, the index the digits that follow them (`w3` -> `w`, `3`).
        let tail: String = target.chars().skip_while(|c: &char| !c.is_ascii_digit()).collect();
        assert!(!head.is_empty() && !tail.is_empty(), "a see names a kind and an index: {target}");
        let index: u64 = tail.parse().unwrap_or_else(|_| panic!("a see's index is a number: {target}"));
        assert!(index < 4, "the section places four devices at most: {target}");
        if s.get("in").and_then(Value::as_str) == Some("plan") {
            assert_eq!(head, "w", "a plan picture proves the wall a plate is on: {target}");
            plan_walls.push(index);
        } else {
            assert_eq!(head, "el", "a 3D picture proves the device itself: {target}");
            devices.push(index);
        }
    }
    let mut walls = plan_walls.clone();
    walls.sort_unstable();
    walls.dedup();
    assert!(walls.len() >= 2, "at least two different walls are proved in the plan: {walls:?}");
    let mut seen = devices.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, vec![1, 3], "the switch and the combination plate are seen in 3D: {seen:?}");
}

/// Each saved camera is placed by exactly two clicks — an eye in the room and a target on the
/// device — that are not the same point (a coincident eye and target leaves the camera with no
/// direction), and each camera is finished with two Enter steps (save, then finish saving).
#[test]
fn guide_p30_30_saves_each_camera_with_two_distinct_clicks() {
    let section = section();
    let steps = steps(&section);
    let cameras: Vec<usize> =
        steps.iter().enumerate().filter(|(_, s)| s.get("label").and_then(Value::as_str) == Some("Camera")).map(|(i, _)| i).collect();
    assert!(cameras.len() >= 2, "the section saves at least two cameras: {cameras:?}");
    for i in cameras {
        let mut clicks: Vec<(f64, f64)> = Vec::new();
        let mut enters = 0;
        for s in steps.iter().skip(i + 1) {
            if s.get("plan").is_some() {
                let p = s.get("plan").and_then(Value::as_array).unwrap_or_else(|| panic!("a plan step holds a point: {s}"));
                assert_eq!(p.len(), 2, "a plan click is one point: {s}");
                let x = p[0].as_f64().unwrap_or_else(|| panic!("a plan click's x is a number: {s}"));
                let y = p[1].as_f64().unwrap_or_else(|| panic!("a plan click's y is a number: {s}"));
                clicks.push((x, y));
            }
            if s.get("key").and_then(Value::as_str) == Some("Enter") {
                enters += 1;
            }
            if clicks.len() == 2 && enters == 2 {
                break;
            }
        }
        assert_eq!(clicks.len(), 2, "a camera takes an eye and a target: {clicks:?}");
        assert_eq!(enters, 2, "a camera is saved and its tool finished with two Enters: {enters}");
        let apart = ((clicks[0].0 - clicks[1].0).powi(2) + (clicks[0].1 - clicks[1].1).powi(2)).sqrt();
        assert!(apart > 0.5, "the eye and the target are not the same point: {clicks:?}");
        assert!((8.0..=16.0).contains(&clicks[0].0) && (5.0..=13.0).contains(&clicks[0].1), "the camera stands inside the house: {clicks:?}");
    }
}

/// Every keyword is clicked while its tool is running: a **Tool Sets** label starts a tool and the
/// Enter that ends the tool ends its keywords, so no choice is clicked when nothing asks for it.
#[test]
fn guide_p30_30_every_keyword_is_clicked_by_a_running_tool() {
    let section = section();
    let steps = steps(&section);
    let mut running = false;
    let mut clicked = 0;
    for s in steps.iter() {
        if s.get("label").and_then(Value::as_str).is_some() && s.get("in").and_then(Value::as_str) == Some("Tool Sets") {
            running = true;
            continue;
        }
        if s.get("key").and_then(Value::as_str) == Some("Enter") {
            running = false;
            continue;
        }
        if s.get("keyword").is_some() {
            assert!(running, "a keyword is clicked while its tool runs: {s}");
            clicked += 1;
        }
    }
    assert!(clicked >= 4, "the choices are clicked from running tools: {clicked}");
}

/// Every plate lands on a wall face rather than in empty space, and not on one wall only: the south
/// face (y 5.1), the east face (x 15.9), the north face (y 12.9) and the west face (x 8.1) of the
/// 8 m square house at (8,5)–(16,13) are each clicked at least once.
#[test]
fn guide_p30_30_clicks_all_four_inner_faces_of_the_house() {
    const TOL: f64 = 0.05;
    let section = section();
    let steps = steps(&section);
    let near = |a: f64, b: f64| (a - b).abs() < TOL;
    // south y 5.1, east x 15.9, north y 12.9, west x 8.1
    let mut faces = [0usize; 4];
    let mut on_face = 0;
    for s in steps.iter().filter(|s| s.get("plan").is_some()) {
        let p = s.get("plan").and_then(Value::as_array).unwrap_or_else(|| panic!("a plan step holds a point: {s}"));
        assert_eq!(p.len(), 2, "a plan click is one point: {s}");
        let x = p[0].as_f64().unwrap_or_else(|| panic!("a plan click's x is a number: {s}"));
        let y = p[1].as_f64().unwrap_or_else(|| panic!("a plan click's y is a number: {s}"));
        for (hit, face) in [(near(y, 5.1), 0), (near(x, 15.9), 1), (near(y, 12.9), 2), (near(x, 8.1), 3)] {
            if hit {
                faces[face] += 1;
                on_face += 1;
            }
        }
    }
    assert!(on_face >= 4, "at least four clicks land on an inner wall face: {on_face}");
    for (face, hits) in ["south", "east", "north", "west"].iter().zip(faces) {
        assert!(hits >= 1, "no plate is placed on the {face} face: {faces:?}");
    }
}

/// Splits a `see` target into the kind of letters that open it and the digits that close it, and
/// checks the two halves spell the target back. A wall (`w3`) and a device (`el1`) are read the
/// same way; this is the parse the first round of this file got wrong for a wall target.
fn split_target(target: &str) -> (String, u64) {
    let head: String = target.chars().take_while(|c: &char| !c.is_ascii_digit()).collect();
    let tail: String = target.chars().skip_while(|c: &char| !c.is_ascii_digit()).collect();
    assert!(!head.is_empty(), "a see names a kind and an index: {target}");
    assert!(!tail.is_empty(), "a see names a kind and an index: {target}");
    let index: u64 = tail.parse().unwrap_or_else(|_| panic!("a see's index is a number: {target}"));
    assert_eq!(format!("{head}{index}"), target, "a see's kind and index put its target back");
    (head, index)
}

/// Whether an `expect` step pins the string `value` at `at`.
fn pins_at(step: &Value, at: &str, value: &str) -> bool {
    step.get("expect")
        .and_then(|e| e.get("at").and_then(Value::as_str) == Some(at).then_some(e))
        .and_then(|e| e.get("equals").and_then(Value::as_str))
        == Some(value)
}

/// Every `see` target is a kind of letters and an index of digits that spell it back, so a plan wall
/// (`w0` to `w3`) and a device (`el0` to `el3`) are read the same way and no target carries a stray
/// character. Regression test for the parse that read a wall's index from its whole name.
#[test]
fn guide_p30_30_see_targets_split_into_a_kind_and_an_index() {
    let section = section();
    let steps = steps(&section);
    let mut targets = 0;
    for s in steps.iter().filter(|s| s.get("see").is_some()) {
        let target = s.get("see").and_then(Value::as_str).unwrap_or("");
        assert!(!target.is_empty(), "a see names its target: {s}");
        let (head, index) = split_target(target);
        assert!(head.chars().all(|c| c.is_ascii_alphabetic()), "a see's kind is letters: {target}");
        assert!(["w", "el"].contains(&head.as_str()), "a see names a wall or a device: {target}");
        assert!(index < 4, "the section places four devices and draws four walls at most: {target}");
        targets += 1;
    }
    assert!(targets >= 4, "every picture of the section proves its subject, got {targets} sees");
}

/// The Properties edit is a round trip on one device: the Style list is opened where it shows
/// **toggle**, **decorator** is chosen from it, only then is the device read again — and the gangs
/// the Switch tool set are read again with the change and are not edited by it.
#[test]
fn guide_p30_30_the_properties_style_change_is_a_round_trip_on_one_device() {
    let section = section();
    let steps = steps(&section);
    let read_toggle = steps
        .iter()
        .position(|s| pins_at(s, "/reply/electrical/1/style", "toggle"))
        .unwrap_or_else(|| panic!("the section reads the switch's style before it changes it"));
    let read_decorator = steps
        .iter()
        .position(|s| pins_at(s, "/reply/electrical/1/style", "decorator"))
        .unwrap_or_else(|| panic!("the section reads the switch's style after it changes it"));
    assert!(read_toggle < read_decorator, "the style is read before and after the change");
    let between = &steps[read_toggle..read_decorator];
    let open = between.iter().position(|s| s.get("label").and_then(Value::as_str) == Some("toggle"));
    let choose = between.iter().position(|s| s.get("label").and_then(Value::as_str) == Some("decorator"));
    assert!(open.is_some() && choose.is_some(), "the Style list is opened and decorator is chosen: {between:?}");
    assert!(open < choose, "the list is opened where it shows toggle before decorator is chosen");
    let gangs = between
        .iter()
        .chain(steps[read_decorator..].iter())
        .filter_map(|s| s.get("expect"))
        .filter(|e| e.get("at").and_then(Value::as_str) == Some("/reply/electrical/1/gangs"))
        .count();
    assert!(gangs >= 1, "the changed device's gangs are read from the reply: {gangs}");
}

/// The combination plate's ports are the ports the section clicks: every port keyword between
/// **Combo** and **Done** is one port, there are at least two of them (the spec's minimum), and the
/// length the section pins on `/reply/electrical/3/ports` is that count.
#[test]
fn guide_p30_30_the_port_keywords_count_matches_the_pinned_port_count() {
    let section = section();
    let steps = steps(&section);
    let keyword = |i: usize| steps.get(i).and_then(|s| s.get("keyword")).and_then(Value::as_str).map(str::to_string);
    let combo = steps
        .iter()
        .position(|s| s.get("keyword").and_then(Value::as_str) == Some("Combo"))
        .unwrap_or_else(|| panic!("the section starts a combination plate"));
    let done = steps
        .iter()
        .position(|s| s.get("keyword").and_then(Value::as_str) == Some("Done"))
        .unwrap_or_else(|| panic!("the section closes the port list"));
    assert!(combo < done, "Done comes after the plate is started: {combo} < {done}");
    let ports: Vec<String> = (combo + 1..done).filter_map(keyword).collect();
    assert!(ports.len() >= 2, "the spec asks for at least two ports, got {ports:?}");
    for p in ports.iter() {
        assert_ne!(p, "Done", "Done ends the list and is not a port: {ports:?}");
    }
    let counts: Vec<u64> = steps
        .iter()
        .filter_map(|s| s.get("expect"))
        .filter(|e| e.get("at").and_then(Value::as_str) == Some("/reply/electrical/3/ports"))
        .filter_map(|e| e.get("len").and_then(Value::as_u64))
        .collect();
    assert!(!counts.is_empty(), "the combination plate's ports are counted in the reply");
    for count in counts {
        assert_eq!(count, ports.len() as u64, "the ports clicked are the ports reported: {ports:?}");
    }
}
