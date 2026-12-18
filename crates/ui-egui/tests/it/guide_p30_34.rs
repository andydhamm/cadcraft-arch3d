//! Guide section 34 (your own items) must exist and follow the guide's shape; the guide harness
//! (`tests/guide_sections.rs`) replays its steps against the real interface.

use std::fs;
use std::path::Path;

fn section() -> Option<serde_json::Value> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/guide/sections/34-your-own-items/section.json");
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

fn count(steps: &[serde_json::Value], key: &str) -> usize {
    steps.iter().filter(|s| s.get(key).is_some()).count()
}

#[test]
fn guide_p30_34_your_own_items_replays_clean() {
    let j = section().expect("section 34-your-own-items/section.json is missing or not JSON");
    let steps = j.get("steps").and_then(serde_json::Value::as_array).expect("steps array");
    assert!(count(steps, "shot") >= 4, "section 34 needs at least 4 shots");
    assert!(count(steps, "expect") >= 3, "section 34 needs at least 3 expects");
    assert!(count(steps, "gap") == 0, "section 34 holds no gap");
    assert!(count(steps, "text") == 0, "section 34 types no choice");
    assert_eq!(j.get("rules").and_then(serde_json::Value::as_u64), Some(29));
    for s in steps {
        let local = s.get("label").and_then(serde_json::Value::as_str).is_some_and(|l| l.to_lowercase().contains("folder"));
        assert!(!local, "local folders need a file dialog: {s}");
    }
}

/// The section as a value, or a null value when the file is missing or does not parse, so a test
/// names the claim it could not check instead of dying on a load error.
fn section_or_null() -> serde_json::Value {
    section().unwrap_or(serde_json::Value::Null)
}

/// The steps of the section; empty when the file is missing or holds no `steps`.
fn step_list(section: &serde_json::Value) -> Vec<serde_json::Value> {
    section.get("steps").and_then(serde_json::Value::as_array).cloned().unwrap_or_default()
}

/// The guide step keys a step may carry, and the one it carries here.
fn action(step: &serde_json::Value) -> Option<(&'static str, serde_json::Value)> {
    const STEP_KEYS: [&str; 14] =
        ["run", "key", "label", "plan", "click", "scroll", "text", "control", "inspect", "keyword", "see", "shot", "expect", "restart"];
    STEP_KEYS.iter().find_map(|k| step.get(*k).map(|v| (*k, v.clone())))
}

/// The steps marked `"setup": true`.
fn setup_steps(steps: &[serde_json::Value]) -> Vec<serde_json::Value> {
    steps.iter().filter(|s| s.get("setup").and_then(serde_json::Value::as_bool) == Some(true)).cloned().collect()
}

/// The command ids of the steps that run one.
fn run_ids(steps: &[serde_json::Value]) -> Vec<String> {
    steps.iter().filter_map(|s| s.get("run").and_then(serde_json::Value::as_str).map(str::to_string)).collect()
}

/// The JSON path an `expect` step reads.
fn expect_path(step: &serde_json::Value) -> String {
    step.get("at").and_then(serde_json::Value::as_str).unwrap_or_default().to_string()
}

/// The set-up is the one the section's own `start` text describes: a new metric plan, the 8 m
/// square house, one detected room and one bare base cabinet. Nothing of the feature itself is
/// done in the set-up (DESIGN decision 157).
#[test]
fn guide_p30_34_setup_runs_only_what_its_start_names() {
    let section = section_or_null();
    assert_eq!(section.get("measurement").and_then(serde_json::Value::as_str), Some("metric"), "section 34 is a metric section");
    let steps = step_list(&section);
    let setup = setup_steps(&steps);
    assert!(!setup.is_empty(), "section 34 marks its set-up steps with `\"setup\": true`");
    let want: Vec<String> = ["home.new", "wall", "roomdetect", "cabinet"].map(|s| s.to_string()).to_vec();
    assert_eq!(run_ids(&setup), want, "the set-up runs the four commands its `start` names, in order, and nothing else");

    let wall = steps.iter().find(|s| s.get("run").and_then(serde_json::Value::as_str) == Some("wall"));
    assert!(wall.is_some(), "section 34 draws its house with a `wall` step");
    let params = wall.and_then(|s| s.get("params")).cloned().unwrap_or(serde_json::Value::Null);
    assert_eq!(params.get("exterior").and_then(serde_json::Value::as_bool), Some(true), "the four walls are exterior, as the `start` text says");
    assert_eq!(params.get("closed").and_then(serde_json::Value::as_bool), Some(true), "the wall run closes");
    let thickness = params.get("thickness").and_then(serde_json::Value::as_f64).unwrap_or(f64::NAN);
    assert!((thickness - 0.2).abs() < 1e-9, "the walls are 0.2 m thick, so the inside of the house is 8.1 to 15.9 m and 5.1 to 12.9 m: {thickness}");

    let points = params.get("points").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    assert_eq!(points.len(), 4, "the house is a run of four points: four walls");
    let mut xs: Vec<f64> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    for (i, p) in points.iter().enumerate() {
        assert!(p.as_array().is_some_and(|a| a.len() == 2), "point {i} of the wall run is a pair of numbers");
        let x = p.get(0).and_then(serde_json::Value::as_f64).unwrap_or(f64::NAN);
        let y = p.get(1).and_then(serde_json::Value::as_f64).unwrap_or(f64::NAN);
        assert!(x.is_finite() && y.is_finite(), "point {i} of the wall run is a finite number pair, not a word: [x, y]");
        xs.push(x);
        ys.push(y);
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    xs.dedup();
    ys.dedup();
    assert_eq!(xs.len(), 2, "the run is an axis-aligned square with two distinct x values (coincident or collinear points do not give two)");
    assert_eq!(ys.len(), 2, "the run is an axis-aligned square with two distinct y values");
    let side_x = xs[1] - xs[0];
    let side_y = ys[1] - ys[0];
    assert!((side_x - 8.0).abs() < 1e-9, "the square is 8 m east-west, as the `start` text says: {side_x}");
    assert!((side_y - 8.0).abs() < 1e-9, "the square is 8 m north-south, as the `start` text says: {side_y}");

    let cabinet = steps.iter().find(|s| s.get("run").and_then(serde_json::Value::as_str) == Some("cabinet"));
    assert!(cabinet.is_some(), "section 34 places one base cabinet in its set-up");
    let cab = cabinet.and_then(|s| s.get("params")).cloned().unwrap_or(serde_json::Value::Null);
    assert_eq!(cab.get("kind").and_then(serde_json::Value::as_str), Some("base"), "the set-up cabinet is a base cabinet");
    for key in ["pull", "knob", "hardware", "hinge", "hinges", "handle", "handles"] {
        assert!(cab.get(key).is_none(), "the set-up cabinet carries no `{key}`: the section puts the pull on it itself");
    }
}

/// The four claims the spec makes about what the section builds, each read out of the command's
/// own reply.
#[test]
fn guide_p30_34_expects_every_claim_the_spec_names() {
    let section = section_or_null();
    let steps = step_list(&section);
    let expects: Vec<serde_json::Value> = steps.iter().filter(|s| s.get("expect").is_some()).cloned().collect();
    assert!(expects.len() >= 3, "section 34 has at least 3 expects");
    for (i, step) in expects.iter().enumerate() {
        let path = expect_path(step);
        assert!(path.starts_with("/reply"), "expect {i} reads `{path}`, which is not a path into the command's reply");
        assert!(
            ["equals", "contains", "minLen"].iter().any(|k| step.get(*k).is_some()),
            "expect {i} on `{path}` states no claim (equals, contains or minLen)"
        );
    }
    assert!(
        expects.iter().any(|s| expect_path(s).contains("surfaces") && s.get("contains").and_then(serde_json::Value::as_str) == Some("item:user:")),
        "section 34 expects a painted surface whose material starts `item:user:`"
    );
    assert!(
        expects.iter().any(|s| expect_path(s).contains("electrical") && s.get("equals").and_then(serde_json::Value::as_str) == Some("decorator")),
        "section 34 expects a device of style `decorator`"
    );
    assert!(
        expects.iter().any(|s| {
            let gangs = s.get("equals");
            expect_path(s).contains("electrical")
                && gangs.is_some_and(serde_json::Value::is_number)
                && gangs.and_then(serde_json::Value::as_u64).is_some_and(|n| n == 2)
        }),
        "section 34 expects a two-gang plate, and the count is the number 2, not the word \"2\""
    );
    assert!(
        expects.iter().any(|s| expect_path(s).contains("cabinets") && s.get("contains").and_then(serde_json::Value::as_str) == Some("user:")),
        "section 34 expects a pull that came from the user catalog"
    );
    assert!(
        expects.iter().any(|s| expect_path(s).contains("items") && s.get("minLen").and_then(serde_json::Value::as_u64) == Some(3)),
        "section 34 expects the user catalog to hold at least three items"
    );
}

/// Every picture follows a step that proves its subject (DESIGN decision 144): a shot after a plan
/// click has a `see` between them, and every `see` names a key a pick can strike.
#[test]
fn guide_p30_34_every_picture_follows_a_proved_subject() {
    let section = section_or_null();
    let steps = step_list(&section);
    assert!(!steps.is_empty(), "section 34 has steps to check");
    let mut from = 0usize;
    let mut shots = 0usize;
    for (i, step) in steps.iter().enumerate() {
        if step.get("shot").is_none() {
            continue;
        }
        let name = step.get("shot").and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
        let window = &steps[from..=i];
        let last_plan = window.iter().rposition(|s| s.get("plan").is_some());
        let proved = match last_plan {
            None => true,
            Some(p) => window[p + 1..].iter().any(|s| s.get("see").is_some()),
        };
        assert!(proved, "the shot `{name}` comes after a plan click with no `see` between them: a picture follows a step that proves its subject");
        from = i + 1;
        shots += 1;
    }
    assert!(shots >= 4, "section 34 has at least 4 shots");
    let sees: Vec<String> = steps.iter().filter_map(|s| s.get("see").and_then(serde_json::Value::as_str).map(str::to_string)).collect();
    assert!(sees.iter().any(|t| t.starts_with("wall/")), "the painted surface is proved by a `see` of the wall face");
    assert!(sees.iter().any(|t| t == "el0"), "the plate is proved by a `see` of the device");
    assert!(sees.iter().any(|t| t == "cb0"), "the cabinet's pulls are proved by a `see` of the cabinet");
    for t in &sees {
        assert!(!t.is_empty(), "a `see` target is not empty");
        assert!(!t.contains(char::is_whitespace), "a `see` target names one object or surface, with no spaces: {t}");
        assert!(
            t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.')),
            "a `see` target is an object or surface key, not a caption: {t}"
        );
    }
}

/// The section copies one item of each kind, edits the copy and saves it, and says nothing about
/// the Trash (the spec leaves that out when the panel has no controls for it).
#[test]
fn guide_p30_34_copies_edits_and_saves_one_of_each_kind() {
    let section = section_or_null();
    let steps = step_list(&section);
    let labels: Vec<String> = steps.iter().filter_map(|s| s.get("label").and_then(serde_json::Value::as_str).map(str::to_string)).collect();
    let copies: Vec<usize> = labels.iter().enumerate().filter(|(_, l)| *l == "Copy to User Catalog").map(|(i, _)| i).collect();
    assert_eq!(copies.len(), 3, "section 34 copies one material, one outlet and one pull");
    let edits = labels.iter().filter(|l| l.starts_with("Edit ")).count();
    assert_eq!(edits, 3, "each copy is edited in the library's own form");
    let saves = labels.iter().filter(|l| *l == "Save").count();
    assert_eq!(saves, 3, "each copy is saved");

    for (n, copy) in copies.iter().enumerate() {
        let edit = labels[*copy + 1..].iter().position(|l| l.starts_with("Edit ")).map(|p| *copy + 1 + p);
        assert!(edit.is_some(), "copy {n} is followed by an edit form, not only a click on the item");
        let save = labels[edit.unwrap_or(*copy + 1)..].iter().position(|l| *l == "Save").map(|p| edit.unwrap_or(*copy + 1) + p);
        assert!(save.is_some(), "copy {n} is followed by a Save, so the change is kept");
        let next = copies.get(n + 1).copied();
        match next {
            Some(limit) => assert!(save.is_some_and(|s| s < limit), "copy {n} is edited and saved before the next copy is made"),
            None => assert!(save.is_some(), "the last copy is saved"),
        }
    }

    for step in &steps {
        if let Some(say) = step.get("say").and_then(serde_json::Value::as_str) {
            assert!(!say.to_lowercase().contains("trash"), "the section leaves the Trash out and says nothing about it: {say}");
        }
        if let Some(run) = step.get("run").and_then(serde_json::Value::as_str) {
            assert!(
                run != "library.delete" && run != "library.trash" && run != "library.restore",
                "the section leaves the delete and restore out: {run}"
            );
        }
    }
}

/// Every step carries a value of the shape its key needs: no empty name, no word where a number is
/// read, no `plan` point that is not a finite number inside the drawing.
#[test]
fn guide_p30_34_every_step_carries_a_well_typed_value() {
    let section = section_or_null();
    assert!(section.get("steps").is_some(), "section 34 has a `steps` array");
    let steps = step_list(&section);
    assert!(!steps.is_empty(), "section 34 has steps to check");
    let mut problems: Vec<String> = Vec::new();
    let mut shot_names: Vec<String> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let at = format!("step {i}");
        if !step.is_object() {
            problems.push(format!("{at}: not a JSON object: {step}"));
            continue;
        }
        let (key, value) = match action(step) {
            Some(kv) => kv,
            None => {
                problems.push(format!("{at}: carries no guide step key: {step}"));
                continue;
            }
        };
        match key {
            "run" => {
                let id = value.as_str().unwrap_or_default();
                if id.is_empty() {
                    problems.push(format!("{at}: `run` names no command"));
                } else if !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_') {
                    problems.push(format!("{at}: `run` id `{id}` is a lower-case command id"));
                }
                if let Some(p) = step.get("params") {
                    if !p.is_object() {
                        problems.push(format!("{at}: `run` {id} takes an object of params, got {p}"));
                    }
                }
            }
            "key" | "label" | "see" => {
                if value.as_str().map(str::trim).unwrap_or_default().is_empty() {
                    problems.push(format!("{at}: `{key}` names nothing"));
                }
            }
            "scroll" => {
                if value.as_str().map(str::trim).unwrap_or_default().is_empty() {
                    problems.push(format!("{at}: `scroll` names no panel"));
                }
                if step.get("to").and_then(serde_json::Value::as_str).map(str::trim).unwrap_or_default().is_empty() {
                    problems.push(format!("{at}: `scroll` names nothing to scroll to"));
                }
            }
            "plan" => match value.as_array() {
                None => problems.push(format!("{at}: `plan` takes a pair of numbers [x, y]")),
                Some(pair) if pair.len() != 2 => problems.push(format!("{at}: `plan` takes two numbers, got {}", pair.len())),
                Some(pair) => {
                    for (n, v) in pair.iter().enumerate() {
                        let num = v.as_f64().unwrap_or(f64::NAN);
                        if !num.is_finite() {
                            problems.push(format!("{at}: `plan` point {n} is not a finite number (no NaN, no word)"));
                        } else if num.abs() > 1.0e4 {
                            problems.push(format!("{at}: `plan` point {n} at {num} is far outside the drawing"));
                        }
                    }
                }
            },
            "expect" => {
                let path = expect_path(step);
                if !path.starts_with("/reply") {
                    problems.push(format!("{at}: `expect` reads `{path}`, which is not a path into the command's reply"));
                }
                if !["equals", "contains", "minLen"].iter().any(|k| step.get(*k).is_some()) {
                    problems.push(format!("{at}: `expect` on `{path}` states no claim"));
                }
            }
            "shot" => {
                let name = value.as_str().unwrap_or_default();
                if name.trim().is_empty() {
                    problems.push(format!("{at}: `shot` names no picture"));
                } else {
                    shot_names.push(name.to_string());
                }
                if step.get("caption").and_then(serde_json::Value::as_str).map(str::trim).unwrap_or_default().is_empty() {
                    problems.push(format!("{at}: the shot `{name}` has no caption"));
                }
            }
            _ => {}
        }
    }
    assert!(problems.is_empty(), "section 34's steps carry malformed values:\n{}", problems.join("\n"));
    assert!(!shot_names.is_empty(), "section 34 takes at least one picture");
    let mut names = shot_names.clone();
    names.sort();
    let before = names.len();
    names.dedup();
    assert_eq!(names.len(), before, "no two pictures of section 34 share a name");
}
