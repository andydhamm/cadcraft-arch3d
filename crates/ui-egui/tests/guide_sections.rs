//! The scripted user guide. Every `docs/arch3d/guide/sections/<nn-slug>/section.json` is one
//! guide section: the words the reader sees and the steps that prove them, replayed here against
//! the real interface through the UI script runner. The format and the rules are in
//! `docs/arch3d/guide/README.md`.
//!
//! `CADCRAFT_GUIDE_ONLY=<nn-slug>` runs one section. `CADCRAFT_GUIDE_OUT=<dir>` also renders and
//! writes each section's pictures and `result.json` to `<dir>/<nn-slug>/`.
#[path = "support/ui_runner.rs"]
mod ui_runner;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The sections directory from this crate.
const SECTIONS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections");

/// The keys a step may carry besides its kind.
const STEP_KEYS: [&str; 10] = ["params", "button", "index", "lines", "profile", "say", "gap", "setup", "caption", "note"];
/// The step kinds the runner replays.
const RUNNER_KINDS: [&str; 11] = ["run", "control", "inspect", "click", "plan", "scroll", "key", "text", "label", "shot", "restart"];
/// The keys of a section file.
const SECTION_KEYS: [&str; 8] = ["title", "summary", "reference", "start", "launch", "measurement", "steps", "notes"];

/// What a section must hold at least.
const MIN_INTERFACE_ACTIONS: usize = 3;
const MIN_SHOTS: usize = 3;
const MIN_EXPECTS: usize = 3;

/// A step's kind: the one runner kind or `expect` among its keys.
fn kind_of(step: &Value) -> Result<&'static str, String> {
    let map = step.as_object().ok_or("a step must be an object")?;
    let mut kinds = RUNNER_KINDS.iter().chain(["expect"].iter()).filter(|k| map.contains_key(**k));
    let kind = kinds.next().ok_or_else(|| format!("no step kind in {step}"))?;
    if let Some(other) = kinds.next() {
        return Err(format!("a step has one kind, this has {kind:?} and {other:?}: {step}"));
    }
    if let Some(key) = map.keys().find(|k| k.as_str() != *kind && !STEP_KEYS.contains(&k.as_str())) {
        return Err(format!("unknown key {key:?} in {step}"));
    }
    Ok(kind)
}

fn text_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).map_or("", str::trim)
}

/// A step that only reads: it changes nothing the reader does, so it needs no words.
fn is_probe(step: &Value, kind: &str) -> bool {
    match kind {
        "inspect" => true,
        "run" | "control" => {
            let id = text_of(step, kind);
            id.ends_with(".inspect") || id == "workspace.catalog" || (id == "workspace" && step.get("params").is_none_or(|p| p == &json!({})))
        }
        _ => false,
    }
}

/// A lower-case file-name stem: letters, digits and dashes.
fn is_stem(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The rule breaks of a section file, each one a sentence. Empty when it follows the rules.
fn rule_breaks(section: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(map) = section.as_object() else {
        return vec!["the section is not a JSON object".into()];
    };
    for key in map.keys().filter(|k| !SECTION_KEYS.contains(&k.as_str())) {
        out.push(format!("unknown section key {key:?}"));
    }
    for (key, least) in [("title", 4), ("summary", 40), ("reference", 8)] {
        if text_of(section, key).chars().count() < least {
            out.push(format!("{key:?} is missing or under {least} characters"));
        }
    }
    let empty = Vec::new();
    let steps = section.get("steps").and_then(Value::as_array).unwrap_or(&empty);
    let (mut actions, mut shots, mut expects) = (0, Vec::new(), 0);
    let (mut in_setup, mut any_setup, mut last_ran) = (true, false, false);
    for (i, step) in steps.iter().enumerate() {
        let kind = match kind_of(step) {
            Ok(kind) => kind,
            Err(e) => {
                out.push(format!("step {i}: {e}"));
                continue;
            }
        };
        let setup = step.get("setup") == Some(&Value::Bool(true));
        if setup && !in_setup {
            out.push(format!("step {i}: \"setup\" steps come first, before anything the reader does"));
        }
        in_setup &= setup;
        any_setup |= setup;
        let say = text_of(step, "say").chars().count();
        let gap = text_of(step, "gap").chars().count();
        match kind {
            "expect" => {
                expects += 1;
                if !last_ran {
                    out.push(format!("step {i}: \"expect\" checks the step before it, and there is none"));
                }
                continue;
            }
            "shot" => {
                let name = text_of(step, "shot");
                if !is_stem(name) {
                    out.push(format!("step {i}: a shot name is lower-case letters, digits and dashes with no extension, not {name:?}"));
                }
                if shots.iter().any(|s: &String| s == name) {
                    out.push(format!("step {i}: the shot name {name:?} is used twice"));
                }
                if text_of(step, "caption").chars().count() < 12 {
                    out.push(format!("step {i}: the shot {name:?} needs a \"caption\" of at least 12 characters"));
                }
                shots.push(name.to_owned());
            }
            _ if setup || is_probe(step, kind) => {}
            "label" | "plan" | "click" | "text" => {
                actions += 1;
                if say < 12 {
                    out.push(format!("step {i}: tell the reader what to do in \"say\" (at least 12 characters): {step}"));
                }
            }
            "run" | "control" => {
                if say < 12 || gap < 20 {
                    out.push(format!(
                        "step {i}: a command the reader cannot reach from the interface needs \"say\" and a \"gap\" (at least 20 characters) saying what the interface lacks: {step}"
                    ));
                }
            }
            _ => {}
        }
        last_ran = true;
    }
    if any_setup && text_of(section, "start").chars().count() < 20 {
        out.push("a section with \"setup\" steps says in \"start\" what the reader begins with (at least 20 characters)".into());
    }
    if actions < MIN_INTERFACE_ACTIONS {
        out.push(format!("{actions} interface actions (label, plan, click, text) outside setup; a section needs at least {MIN_INTERFACE_ACTIONS}"));
    }
    if shots.len() < MIN_SHOTS {
        out.push(format!("{} shots; a section needs at least {MIN_SHOTS}", shots.len()));
    }
    if expects < MIN_EXPECTS {
        out.push(format!("{expects} expect steps; a section needs at least {MIN_EXPECTS}"));
    }
    out
}

/// Why `expect` does not hold for `result` (one step's result), or None when it holds.
fn expect_break(expect: &Value, result: &Value) -> Option<String> {
    let Some(map) = expect.as_object() else {
        return Some("expect must be an object".into());
    };
    let at = map.get("at").and_then(Value::as_str).unwrap_or("");
    let found = result.pointer(at);
    let mut tests = 0;
    for (op, want) in map.iter().filter(|(k, _)| k.as_str() != "at") {
        tests += 1;
        let size = found.and_then(|v| v.as_array().map(Vec::len).or_else(|| v.as_object().map(|o| o.len())));
        let holds = match op.as_str() {
            "exists" => want.as_bool() == Some(found.is_some_and(|v| !v.is_null())),
            "equals" => match (found.and_then(Value::as_f64), want.as_f64()) {
                (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * b.abs().max(1.0),
                _ => found == Some(want),
            },
            "len" => size.map(|n| n as u64) == want.as_u64(),
            "minLen" => size.zip(want.as_u64()).is_some_and(|(n, w)| n as u64 >= w),
            "min" => found.and_then(Value::as_f64).zip(want.as_f64()).is_some_and(|(a, b)| a >= b),
            "max" => found.and_then(Value::as_f64).zip(want.as_f64()).is_some_and(|(a, b)| a <= b),
            "contains" => match found {
                Some(Value::String(s)) => want.as_str().is_some_and(|w| s.contains(w)),
                Some(Value::Array(a)) => a.contains(want),
                _ => false,
            },
            other => return Some(format!("unknown expect test {other:?} (exists, equals, len, minLen, min, max, contains)")),
        };
        if !holds {
            let got = found.map_or("nothing".to_owned(), |v| {
                let text = v.to_string();
                if text.len() > 600 { format!("{}...", text.chars().take(600).collect::<String>()) } else { text }
            });
            return Some(format!("expected {op} {want} at {at:?}, found {got}"));
        }
    }
    (tests == 0).then(|| "expect has no test".to_owned())
}

/// Replays `section`; the breaks: a step the app refused, or an expectation that does not hold.
/// With `out`, renders and writes the shots and `result.json` there.
fn replay_breaks(section: &Value, out: Option<&Path>) -> Vec<String> {
    let empty = Vec::new();
    let steps = section.get("steps").and_then(Value::as_array).unwrap_or(&empty);
    // What the runner replays, each with its index in the section; a shot only when rendering.
    let mut sent: Vec<(usize, Value)> = Vec::new();
    // Each expect with the place in `sent` of the step it checks.
    let mut expects: Vec<(usize, Option<usize>)> = Vec::new();
    let mut last = None;
    for (i, step) in steps.iter().enumerate() {
        match kind_of(step) {
            Ok("expect") => expects.push((i, last)),
            Ok("shot") => {
                if out.is_some() {
                    let mut shot = step.clone();
                    shot["shot"] = json!(format!("{}.png", text_of(step, "shot")));
                    sent.push((i, shot));
                }
            }
            Ok(_) => {
                last = Some(sent.len());
                sent.push((i, step.clone()));
            }
            Err(_) => {}
        }
    }
    let mut script = json!({"size": [1600, 900], "render": out.is_some(), "steps": sent.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>()});
    for key in ["launch", "measurement"] {
        if let Some(v) = section.get(key) {
            script[key] = v.clone();
        }
    }
    let result = match ui_runner::run_script(&script, out) {
        Ok(result) => result,
        Err(e) => return vec![format!("the script did not run: {e}")],
    };
    if let Some(dir) = out {
        let named: Vec<Value> =
            sent.iter().zip(result["steps"].as_array().unwrap_or(&empty)).map(|((i, _), r)| json!({"step": i, "result": r})).collect();
        std::fs::write(dir.join("result.json"), serde_json::to_vec_pretty(&named).unwrap_or_default()).expect("write result.json");
    }
    let results = result["steps"].as_array().cloned().unwrap_or_default();
    let mut breaks = Vec::new();
    for ((i, step), res) in sent.iter().zip(&results) {
        if res["ok"] != true {
            breaks.push(format!("step {i} {step} was refused: {}", res["error"]));
        }
    }
    for (i, target) in expects {
        let Some(res) = target.and_then(|t| results.get(t)) else {
            continue;
        };
        if let Some(why) = expect_break(&steps[i]["expect"], res) {
            breaks.push(format!("step {i}: {why}"));
        }
    }
    breaks
}

/// The section directories, in name order.
fn section_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> =
        std::fs::read_dir(SECTIONS).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    dirs.sort();
    dirs
}

fn dir_name(dir: &Path) -> String {
    dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned()
}

/// A section directory is two digits, a dash and a stem: `03-doors`.
fn is_section_name(name: &str) -> bool {
    name.len() > 3 && name.as_bytes()[..2].iter().all(u8::is_ascii_digit) && name.as_bytes()[2] == b'-' && is_stem(&name[3..])
}

fn read_section(dir: &Path) -> Result<Value, String> {
    let path = dir.join("section.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read section.json: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("section.json is not JSON: {e}"))
}

#[test]
fn every_guide_section_follows_the_rules_and_replays_clean() {
    let only = std::env::var("CADCRAFT_GUIDE_ONLY").ok();
    let out = std::env::var_os("CADCRAFT_GUIDE_OUT").map(PathBuf::from);
    let dirs = section_dirs();
    assert!(!dirs.is_empty(), "no guide sections under {SECTIONS}");
    let mut failures = Vec::new();
    let mut titles: Vec<(String, String)> = Vec::new();
    let mut ran = 0;
    for dir in &dirs {
        let name = dir_name(dir);
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        ran += 1;
        let mut breaks = Vec::new();
        if !is_section_name(&name) {
            breaks.push("the directory name is two digits, a dash and lower-case words joined by dashes".to_owned());
        }
        match read_section(dir) {
            Err(e) => breaks.push(e),
            Ok(section) => {
                let title = text_of(&section, "title").to_owned();
                if let Some((other, _)) = titles.iter().find(|(_, t)| *t == title && !title.is_empty()) {
                    breaks.push(format!("the title {title:?} is also the title of {other}"));
                }
                titles.push((name.clone(), title));
                breaks.extend(rule_breaks(&section));
                let shots = out.as_ref().map(|o| o.join(&name));
                if let Some(dir) = &shots {
                    std::fs::create_dir_all(dir).expect("the output directory can be made");
                }
                breaks.extend(replay_breaks(&section, shots.as_deref()));
            }
        }
        failures.extend(breaks.into_iter().map(|b| format!("{name}: {b}")));
    }
    assert!(ran > 0, "no section is named {only:?}");
    assert!(failures.is_empty(), "{} guide problem(s):\n{}", failures.len(), failures.join("\n"));
}

/// A section that follows every rule, for the rule tests to break one way at a time.
fn sound() -> Value {
    json!({
        "title": "A sound section",
        "summary": "Forty characters of summary text are needed here.",
        "reference": "Chief Architect X18 Reference Manual, Walls",
        "steps": [
            {"label": "New Home Plan", "say": "Click **New Home Plan**."},
            {"plan": [8, 5], "say": "Click the first corner."},
            {"plan": [16, 5], "say": "Click the second corner."},
            {"key": "Escape"},
            {"label": "Door", "say": "Click **Door** in the tool set."},
            {"shot": "one", "caption": "The first wall, drawn."},
            {"run": "arch.inspect", "params": {"walls": true}},
            {"expect": {"at": "/reply/walls", "len": 1}},
            {"expect": {"at": "/ok", "equals": true}},
            {"shot": "two", "caption": "The second picture."},
            {"inspect": true},
            {"expect": {"at": "/reply/workspaceView/name", "equals": "Home Design"}},
            {"shot": "three", "caption": "The third picture."}
        ]
    })
}

#[test]
fn a_sound_section_breaks_no_rule() {
    assert_eq!(rule_breaks(&sound()), Vec::<String>::new());
}

#[test]
fn a_command_outside_setup_needs_a_gap_note() {
    let mut s = sound();
    s["steps"].as_array_mut().unwrap().push(json!({"run": "roofauto", "params": {}, "say": "Run the roof command."}));
    let breaks = rule_breaks(&s);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("\"gap\""), "{breaks:?}");
    let last = s["steps"].as_array().unwrap().len() - 1;
    s["steps"][last]["gap"] = json!("The Roof group has no gable choice.");
    assert_eq!(rule_breaks(&s), Vec::<String>::new());
}

#[test]
fn setup_steps_come_first_and_need_a_start_line() {
    let mut s = sound();
    s["steps"].as_array_mut().unwrap().insert(0, json!({"run": "home.new", "setup": true}));
    assert!(rule_breaks(&s).iter().any(|b| b.contains("\"start\"")), "{:?}", rule_breaks(&s));
    s["start"] = json!("Start from a new home plan.");
    assert_eq!(rule_breaks(&s), Vec::<String>::new());
    s["steps"].as_array_mut().unwrap().push(json!({"run": "wall", "setup": true}));
    assert!(rule_breaks(&s).iter().any(|b| b.contains("come first")), "{:?}", rule_breaks(&s));
}

#[test]
fn a_thin_section_is_refused() {
    let s = json!({"title": "Thin", "summary": "short", "steps": [{"label": "Door", "say": "Click the Door tool."}, {"frobnicate": 1}, {"shot": "Bad Name.png"}]});
    let breaks = rule_breaks(&s).join("\n");
    for needle in ["\"summary\"", "\"reference\"", "no step kind", "shot name", "interface actions", "shots;", "expect steps"] {
        assert!(breaks.contains(needle), "missing {needle:?} in:\n{breaks}");
    }
}

#[test]
fn hostile_sections_never_panic() {
    for s in [json!(null), json!([]), json!({"steps": 7}), json!({"steps": [null, 1, "x", {}, {"expect": 3}, {"shot": 9}, {"plan": "no"}]})] {
        let _ = rule_breaks(&s);
        let _ = replay_breaks(&s, None);
    }
}

#[test]
fn expectations_compare_as_the_readme_says() {
    let res = json!({"ok": true, "reply": {"walls": [{"id": "w0", "length": 8.0}], "name": "Home Design", "n": 3}});
    for good in [
        json!({"at": "/reply/walls", "len": 1}),
        json!({"at": "/reply/walls", "minLen": 1}),
        json!({"at": "/reply/walls/0/length", "equals": 8}),
        json!({"at": "/reply/walls/0/length", "min": 7.9, "max": 8.1}),
        json!({"at": "/reply/name", "contains": "Home"}),
        json!({"at": "/reply/missing", "exists": false}),
        json!({"at": "/reply/n", "exists": true}),
    ] {
        assert_eq!(expect_break(&good, &res), None, "{good}");
    }
    for bad in [
        json!({"at": "/reply/walls", "len": 2}),
        json!({"at": "/reply/name", "equals": "Drafting"}),
        json!({"at": "/reply/n", "min": 4}),
        json!({"at": "/reply/n"}),
        json!({"at": "/reply/n", "near": 3}),
        json!(7),
    ] {
        assert!(expect_break(&bad, &res).is_some(), "{bad}");
    }
}

#[test]
fn section_names_are_two_digits_and_a_stem() {
    assert!(is_section_name("01-first-floor-plan"));
    for bad in ["", "1-walls", "01_walls", "01-Walls", "walls", "01-"] {
        assert!(!is_section_name(bad), "{bad}");
    }
}

/// The sections folder holds one folder per section and each folder holds exactly its `section.json`: a stray
/// file there (a probe, a scratch copy, a file named like a section) is a section that was never written.
#[test]
fn the_sections_folder_holds_only_section_folders() {
    let mut wrong = Vec::new();
    for entry in std::fs::read_dir(SECTIONS).expect("the sections folder").filter_map(|e| e.ok()) {
        let path = entry.path();
        let name = dir_name(&path);
        if !path.is_dir() {
            wrong.push(format!("{name}: not a folder"));
            continue;
        }
        let inside: Vec<String> =
            std::fs::read_dir(&path).map(|d| d.filter_map(|e| e.ok()).map(|e| dir_name(&e.path())).collect()).unwrap_or_default();
        if inside != ["section.json"] {
            wrong.push(format!("{name}: holds {inside:?}, expected only section.json"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
