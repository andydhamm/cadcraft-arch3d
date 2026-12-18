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

/// The body of an `expect` step. The section writes the JSON path and the claim inside the
/// `expect` value; a step may also carry them beside the key. Both shapes are read the same way,
/// so one section file need not choose.
fn expect_body(step: &serde_json::Value) -> serde_json::Value {
    match step.get("expect") {
        Some(body) if body.is_object() => body.clone(),
        _ => step.clone(),
    }
}

/// The JSON path an `expect` step reads, from either shape.
fn expect_path(step: &serde_json::Value) -> String {
    expect_body(step).get("at").and_then(serde_json::Value::as_str).unwrap_or_default().to_string()
}

/// The claim an `expect` step states, if it states one.
fn expect_claim(step: &serde_json::Value) -> Option<(&'static str, serde_json::Value)> {
    ["equals", "contains", "minLen"].iter().find_map(|k| expect_body(step).get(*k).map(|v| (*k, v.clone())))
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
        assert!(expect_claim(step).is_some(), "expect {i} on `{path}` states no claim (equals, contains or minLen)");
    }
    let says = |s: &serde_json::Value, needle: &str, key: &str, want: &str| {
        expect_path(s).contains(needle) && expect_claim(s).is_some_and(|(k, v)| k == key && v.as_str() == Some(want))
    };
    assert!(
        expects.iter().any(|s| says(s, "surfaces", "contains", "item:user:")),
        "section 34 expects a painted surface whose material starts `item:user:`"
    );
    assert!(expects.iter().any(|s| says(s, "electrical", "equals", "decorator")), "section 34 expects a device of style `decorator`");
    assert!(
        expects.iter().any(|s| {
            let claim = expect_claim(s);
            expect_path(s).contains("electrical")
                && claim.is_some_and(|(k, v)| k == "equals" && v.is_number())
                && claim.is_some_and(|(_, v)| v.as_u64() == Some(2))
        }),
        "section 34 expects a two-gang plate, and the count is the number 2, not the word \"2\""
    );
    assert!(expects.iter().any(|s| says(s, "cabinets", "contains", "user:")), "section 34 expects a pull that came from the user catalog");
    assert!(
        expects.iter().any(|s| expect_path(s).contains("items") && expect_claim(s).is_some_and(|(k, v)| k == "minLen" && v.as_u64() == Some(3))),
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
                if expect_claim(step).is_none() {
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

/// An `expect` reads a path into a command's reply and states a claim whose value has the type its
/// key needs: `contains` a string, `equals` a value a reply carries, `minLen` a whole number
/// above zero. A word where a count is read, an empty path or a zero length proves nothing.
#[test]
fn guide_p30_34_expects_state_claims_of_the_type_their_key_needs() {
    let section = section_or_null();
    let steps = step_list(&section);
    let expects: Vec<serde_json::Value> = steps.iter().filter(|s| s.get("expect").is_some()).cloned().collect();
    assert!(!expects.is_empty(), "section 34 states at least one claim");
    let mut problems: Vec<String> = Vec::new();
    for (i, step) in expects.iter().enumerate() {
        let path = expect_path(step);
        if path.trim().is_empty() {
            problems.push(format!("expect {i}: names no JSON path"));
            continue;
        }
        if !path.starts_with("/reply") || path.contains(char::is_whitespace) {
            problems.push(format!("expect {i}: `{path}` is not a path into the command's reply"));
        }
        match expect_claim(step) {
            None => problems.push(format!("expect {i} on `{path}` states no claim")),
            Some(("contains", v)) => {
                if v.as_str().map(str::trim).unwrap_or_default().is_empty() {
                    problems.push(format!("expect {i} on `{path}`: `contains` holds an empty string"));
                }
            }
            Some(("equals", v)) => {
                if !v.is_string() && !v.is_number() && !v.is_boolean() {
                    problems.push(format!("expect {i} on `{path}`: `equals` is not a value a reply carries ({v})"));
                }
                if v.is_number() && !v.as_f64().is_some_and(f64::is_finite) {
                    problems.push(format!("expect {i} on `{path}`: `equals` is not a finite number ({v})"));
                }
            }
            Some(("minLen", v)) => match v.as_u64() {
                None => problems.push(format!("expect {i} on `{path}`: `minLen` is not a whole number ({v})")),
                Some(0) => problems.push(format!("expect {i} on `{path}`: a length of 0 holds nothing, so the section proves nothing")),
                Some(_) => {}
            },
            Some((k, v)) => problems.push(format!("expect {i}: `{k}` is not a claim key ({v})")),
        }
    }
    assert!(problems.is_empty(), "section 34's expects carry claims a reader cannot judge:\n{}", problems.join("\n"));
}

/// The spec copies one item of each of the three kinds it names, in that order, and each copy is
/// made from its own Library category. The section also stays inside the catalog it can drive.
#[test]
fn guide_p30_34_the_three_copies_are_of_the_three_kinds_the_spec_names() {
    let section = section_or_null();
    let steps = step_list(&section);
    let labels: Vec<String> = steps.iter().filter_map(|s| s.get("label").and_then(serde_json::Value::as_str).map(str::to_string)).collect();
    let at = |want: &str, from: usize| labels[from..].iter().position(|l| l == want).map(|p| from + p);

    let mut from = 0usize;
    for (n, cat) in ["Materials", "Lighting and electrical", "Cabinet parts"].iter().enumerate() {
        let cat_at = at(cat, from);
        assert!(cat_at.is_some(), "the {}th copy is made from the `{cat}` category tile, which the section never clicks after copy {}", n + 1, n);
        let copy = at("Copy to User Catalog", cat_at.unwrap_or(from));
        assert!(copy.is_some(), "the `{cat}` category leads to a **Copy to User Catalog** (copy {})", n + 1);
        from = copy.unwrap_or(from) + 1;
    }

    let runs: Vec<&str> = steps.iter().filter_map(|s| s.get("run").and_then(serde_json::Value::as_str)).collect();
    for forbidden in ["library.trash", "library.restore", "library.local", "library.install"] {
        assert!(!runs.iter().any(|r| *r == forbidden), "the section drives only the catalog it can reach from clicks: {forbidden}");
    }
}

/// Every `plan` click lands on the house the section draws: the square is 8 to 16 m east-west and
/// 5 to 13 m north-south with 0.2 m walls, so a click at most 0.35 m beyond an outer face still
/// lies on the house. A click that misses is a step the driver must refuse.
#[test]
fn guide_p30_34_every_plan_click_lands_on_the_house_the_section_draws() {
    let section = section_or_null();
    let steps = step_list(&section);
    let plans: Vec<&serde_json::Value> = steps.iter().filter(|s| s.get("plan").is_some()).collect();
    assert!(!plans.is_empty(), "section 34 clicks the plan");
    assert!(plans.len() >= 3, "section 34 clicks the plan at least once for each thing it places: {}", plans.len());
    let lo_x = 8.0 - 0.35;
    let hi_x = 16.0 + 0.35;
    let lo_y = 5.0 - 0.35;
    let hi_y = 13.0 + 0.35;
    let mut problems: Vec<String> = Vec::new();
    for (i, step) in plans.iter().enumerate() {
        let pair = step.get("plan").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
        if pair.len() != 2 {
            problems.push(format!("plan {i}: not a pair of numbers"));
            continue;
        }
        let x = pair[0].as_f64().unwrap_or(f64::NAN);
        let y = pair[1].as_f64().unwrap_or(f64::NAN);
        if !x.is_finite() || !y.is_finite() {
            problems.push(format!("plan {i}: [{x}, {y}] is not a finite number pair"));
            continue;
        }
        if !(lo_x..=hi_x).contains(&x) || !(lo_y..=hi_y).contains(&y) {
            problems.push(format!("plan {i}: [{x}, {y}] is outside the house and its wall faces"));
        }
    }
    assert!(problems.is_empty(), "section 34's plan clicks miss the house:\n{}", problems.join("\n"));
}

/// An object is proved from a view that can show it (DESIGN decision 144): a `see` of an object id
/// follows a click on a view that shows it, while a surface key (`wall/w0/right`) is proved from
/// the plan view the click painted.
#[test]
fn guide_p30_34_an_object_is_proved_from_a_view_that_shows_it() {
    let section = section_or_null();
    let steps = step_list(&section);
    assert!(!steps.is_empty(), "section 34 has steps to check");
    let mut from = 0usize;
    let mut object_sees = 0usize;
    for (i, step) in steps.iter().enumerate() {
        if step.get("see").is_none() {
            continue;
        }
        let target = step.get("see").and_then(serde_json::Value::as_str).unwrap_or_default();
        from = i + 1;
        if target.contains('/') {
            continue;
        }
        object_sees += 1;
        let window = &steps[..=i];
        let shown = window[from.saturating_sub(1)..].iter().any(|s| s.get("label").and_then(serde_json::Value::as_str) == Some("Floor overview"))
            || window.iter().any(|s| s.get("label").and_then(serde_json::Value::as_str) == Some("Floor overview"));
        assert!(shown, "the `see` of `{target}` comes after no click on a view that shows the object: an object is proved from a view that shows it");
    }
    assert!(object_sees >= 2, "section 34 proves the objects it places, not only their surfaces");
}
