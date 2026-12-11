//! Guide section 09 (ceilings): the `tray` picture is taken from a view that shows the tray. The gable roof hides
//! the tray from the default 3D view, so the section proves the view with a `see` step on the tray (a pick at its
//! projected centre strikes it) directly before the shot. Reads only the section's JSON; the replay itself is
//! `guide_sections`.
use serde_json::{Value, json};

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/09-ceilings/section.json");

/// The section's steps; panics when the file is missing or is not a section.
fn steps() -> Vec<Value> {
    steps_at(SECTION)
}

/// Reads `path` and returns its section's `steps` list. Panics when the file cannot be read, is not JSON, or
/// lacks a `steps` array (the documented "fails when the file is missing / is not a section" contract).
fn steps_at(path: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
    steps_from_json(&text).unwrap_or_else(|| panic!("{path} is not a section (not JSON, or no `steps` list)"))
}

/// Parses `json` into the section's `steps` list without panicking: None when `json` is not valid JSON, is not a
/// JSON object, or carries no `steps` array. The hostile-input cases `steps_at` must survive, made pure so they
/// are testable.
fn steps_from_json(json: &str) -> Option<Vec<Value>> {
    let section: Value = serde_json::from_str(json).ok()?;
    section.get("steps").and_then(Value::as_array).cloned()
}

/// Whether the step only reads state (so it does not change what the shot shows): an `expect` step, an `inspect`
/// step, or an `arch.inspect` run.
fn only_reads(step: &Value) -> bool {
    step.get("expect").is_some() || step.get("inspect").is_some() || step.get("run").and_then(Value::as_str) == Some("arch.inspect")
}

/// The nearest step before the shot named `shot` that does *not* merely read state; None when `shot` is absent,
/// is the first step, or only read steps precede it. Pure (no panic) so its degenerate-input behaviour is testable.
fn nearest_step_before<'a>(steps: &'a [Value], shot: &'a str) -> Option<&'a Value> {
    steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some(shot)).and_then(|at| steps[..at].iter().rev().find(|s| !only_reads(s)))
}

/// The nearest non-read step before the shot named `shot`, panicking when there is no shot or no preceding
/// non-read step. Thin wrapper over `nearest_step_before`, kept for the green section test.
fn step_before_shot(steps: &[Value], shot: &str) -> Value {
    match nearest_step_before(steps, shot) {
        Some(v) => v.clone(),
        None => panic!("section 09 has no shot named `{shot}`, or nothing before it"),
    }
}

#[test]
fn section_09_sees_the_tray_before_its_picture() {
    let step = step_before_shot(&steps(), "tray");
    let target = step.get("see").and_then(Value::as_str);
    assert!(target.is_some_and(|t| t.starts_with("tr")), "the step before the `tray` shot must be a `see` step on the tray (`tr…`), not {step}");
}

/// Hostile input to `steps_from_json`: empty, malformed, non-object, and missing or non-array `steps`
/// all return `None`; a valid empty `steps` array returns `Some(vec![])`.
#[test]
fn steps_from_json_none_for_empty_malformed_and_incomplete() {
    assert_eq!(steps_from_json(""), None);
    assert_eq!(steps_from_json("not json"), None);
    assert_eq!(steps_from_json("[1, 2, 3]"), None);
    assert_eq!(steps_from_json("42"), None);
    assert_eq!(steps_from_json("{}"), None);
    assert_eq!(steps_from_json(r#"{"steps": 42}"#), None);
    assert_eq!(steps_from_json(r#"{"steps": null}"#), None);
    assert_eq!(steps_from_json(r#"{"steps": []}"#), Some(vec![]));
    assert_eq!(steps_from_json(r#"{"steps": [{"a": 1}, {"b": 2}]}"#), Some(vec![json!({"a": 1}), json!({"b": 2})]));
}

/// `nearest_step_before` returns `None` when the shot is absent, is the first step, or every
/// preceding step only reads state.
#[test]
fn nearest_step_before_none_when_shot_missing_or_first_or_all_reads() {
    let empty: Vec<Value> = vec![];
    assert_eq!(nearest_step_before(&empty, "tray"), None);

    let no_shot: Vec<Value> = vec![json!({"see": "tr0"})];
    assert_eq!(nearest_step_before(&no_shot, "nonexistent"), None);

    let shot_first: Vec<Value> = vec![json!({"shot": "tray"}), json!({"see": "tr0"})];
    assert_eq!(nearest_step_before(&shot_first, "tray"), None);

    let reads_then_shot: Vec<Value> =
        vec![json!({"expect": {"at": "/x"}}), json!({"inspect": true}), json!({"run": "arch.inspect", "params": {}}), json!({"shot": "tray"})];
    assert_eq!(nearest_step_before(&reads_then_shot, "tray"), None);
}

/// `nearest_step_before` returns the nearest non-read step before the shot, and only `arch.inspect`
/// runs count as read-only among run steps.
#[test]
fn nearest_step_before_finds_nearest_non_read_step() {
    // Read, then non-read, then shot: finds the non-read.
    let steps1: Vec<Value> = vec![json!({"expect": {"at": "/x"}}), json!({"see": "tr0"}), json!({"shot": "tray"})];
    assert_eq!(nearest_step_before(&steps1, "tray"), Some(&json!({"see": "tr0"})));

    // Two non-reads before the shot: returns the closest one.
    let steps2: Vec<Value> = vec![json!({"run": "wall", "params": {}}), json!({"see": "tr0"}), json!({"shot": "tray"})];
    assert_eq!(nearest_step_before(&steps2, "tray"), Some(&json!({"see": "tr0"})));

    // A run other than arch.inspect is not read-only.
    let steps3: Vec<Value> = vec![json!({"run": "wall", "params": {}}), json!({"shot": "tray"})];
    assert_eq!(nearest_step_before(&steps3, "tray"), Some(&json!({"run": "wall", "params": {}})));

    // A null step is not read-only.
    let steps4: Vec<Value> = vec![Value::Null, json!({"shot": "tray"})];
    assert_eq!(nearest_step_before(&steps4, "tray"), Some(&Value::Null));

    // arch.inspect between two non-reads: the nearest non-read wins over the read.
    let steps5: Vec<Value> = vec![json!({"run": "wall", "params": {}}), json!({"run": "arch.inspect", "params": {}}), json!({"shot": "tray"})];
    assert_eq!(nearest_step_before(&steps5, "tray"), Some(&json!({"run": "wall", "params": {}})));
}

/// Invariant: `only_reads` is true for expect / inspect / arch.inspect and false for every other
/// step shape, including null and empty objects.
#[test]
fn only_reads_classifies_read_and_write_steps() {
    assert!(only_reads(&json!({"expect": {"at": "/x"}})));
    assert!(only_reads(&json!({"inspect": true})));
    assert!(only_reads(&json!({"run": "arch.inspect", "params": {}})));

    assert!(!only_reads(&json!({"run": "wall", "params": {}})));
    assert!(!only_reads(&json!({"run": "roomdetect"})));
    assert!(!only_reads(&json!({"run": null})));
    assert!(!only_reads(&json!({"shot": "tray", "caption": "x"})));
    assert!(!only_reads(&json!({"see": "tr0"})));
    assert!(!only_reads(&json!({"key": "Enter"})));
    assert!(!only_reads(&json!({"click": [500, 845]})));
    assert!(!only_reads(&json!({"text": "0.5"})));
    assert!(!only_reads(&json!({"plan": [12, 5]})));
    assert!(!only_reads(&json!({"label": "Tray Ceiling", "say": "x"})));
    assert!(!only_reads(&json!({"scroll": [128, 600], "lines": -30})));
    assert!(!only_reads(&json!({"run": "home.new", "setup": true})));
    assert!(!only_reads(&Value::Null));
    assert!(!only_reads(&json!({})));
}

/// The read-only classification is exact: an `expect` or `inspect` key (even carrying a null value) marks the
/// step as read; a `run` counts only when it is exactly the string `arch.inspect` (case-sensitive, no
/// trimming, no suffix/prefix). Any other shape — `null`, a number, an array, a bare object, or a different
/// `run` — is a write step and is therefore *not* skipped by `nearest_step_before`.
#[test]
fn only_reads_classifies_exactly_and_is_case_sensitive() {
    // `expect` / `inspect` are read even when their values are null or empty objects.
    assert!(only_reads(&json!({"expect": null})));
    assert!(only_reads(&json!({"expect": {}})));
    assert!(only_reads(&json!({"inspect": null})));
    assert!(only_reads(&json!({"inspect": {}})));

    // `run` is read only for the exact string `arch.inspect`.
    assert!(only_reads(&json!({"run": "arch.inspect"})));
    assert!(only_reads(&json!({"run": "arch.inspect", "say": "x"})));
    assert!(!only_reads(&json!({"run": "arch.inspect "})));
    assert!(!only_reads(&json!({"run": " ARCH.inspect"})));
    assert!(!only_reads(&json!({"run": "arch.inspect2"})));
    assert!(!only_reads(&json!({"run": "arch.inspect " })));
    assert!(only_reads(&json!({"run": "arch.inspect", "params": {}})));
    assert!(!only_reads(&json!({"run": null})));
    assert!(!only_reads(&json!({"run": "arch"})));

    // Non-object and empty-object steps are write steps.
    assert!(!only_reads(&json!(null)));
    assert!(!only_reads(&json!(42)));
    assert!(!only_reads(&json!([])));
    assert!(!only_reads(&json!({})));

    // Any read key still makes the step read, regardless of extra keys.
    assert!(only_reads(&json!({"run": "arch.inspect", "see": "tr0"})));
    assert!(only_reads(&json!({"expect": {"at": "/x"}, "see": "tr0"})));
}

/// `nearest_step_before` skips read steps that sit between the shot and the nearest write step, and it uses the
/// *first* occurrence of the shot name as its reference point: a write step that comes after the first shot is
/// never returned.
#[test]
fn nearest_step_before_skips_read_steps_and_stops_at_first_shot() {
    // A read step immediately before the shot is skipped; the earlier write step is returned.
    let steps1: Vec<Value> = vec![json!({"see": "tr0"}), json!({"expect": {"at": "/x"}}), json!({"shot": "tray"})];
    assert_eq!(nearest_step_before(&steps1, "tray"), Some(&json!({"see": "tr0"})));

    // A write step after the first shot is ignored (reference is the first `tray`).
    let steps2: Vec<Value> = vec![json!({"run": "wall", "params": {}}), json!({"shot": "tray"}), json!({"see": "tr0"})];
    assert_eq!(nearest_step_before(&steps2, "tray"), Some(&json!({"run": "wall", "params": {}})));

    // A write step followed by several reads before the shot returns that write step.
    let steps3: Vec<Value> = vec![
        json!({"see": "tr0"}),
        json!({"inspect": true}),
        json!({"expect": {"at": "/x"}}),
        json!({"run": "arch.inspect", "params": {}}),
        json!({"shot": "tray"}),
    ];
    assert_eq!(nearest_step_before(&steps3, "tray"), Some(&json!({"see": "tr0"})));
}

/// The green section test relies on `step_before_shot` returning *the* nearest non-read step before the `tray`
/// shot. The helper panics when the `tray` shot is absent or when only read steps precede it — this is what makes
/// the file "fail when there is no shot named `tray`".
#[test]
fn step_before_shot_panics_without_a_non_read_predecessor_before_tray() {
    // No `tray` shot at all.
    let no_shot: Vec<Value> = vec![json!({"see": "tr0"})];
    assert!(std::panic::catch_unwind(|| step_before_shot(&no_shot, "tray")).is_err());

    // `tray` is the first step: nothing precedes it.
    let first: Vec<Value> = vec![json!({"shot": "tray"})];
    assert!(std::panic::catch_unwind(|| step_before_shot(&first, "tray")).is_err());

    // `tray` is preceded only by read steps.
    let reads_only: Vec<Value> = vec![json!({"expect": {"at": "/x"}}), json!({"shot": "tray"})];
    assert!(std::panic::catch_unwind(|| step_before_shot(&reads_only, "tray")).is_err());
}

/// `steps_at` (and therefore `steps`) panics when the section file cannot be read: this is what makes the file
/// "fail when the file is missing". The path is guaranteed non-existent on this host.
#[test]
fn steps_at_panics_on_a_missing_section_file() {
    let missing = "/nonexistent/cadcraft-guide-09-section-does-not-exist.json";
    assert!(std::panic::catch_unwind(|| steps_at(&missing)).is_err());
}

/// An `arch.inspect` run is read regardless of what non-string keys it carries; only the exact `run`
/// string decides. Huge or nested param values must not flip a read into a write, and a `run` that is
/// not a string (a huge number, an array, null) is a write step.
#[test]
fn only_reads_ignores_param_values_and_rejects_non_string_run() {
    assert!(only_reads(&json!({"run": "arch.inspect", "params": {"n": 9.9e100, "label": "very long", "nested": [[1, 2], 3], "flag": true}})));
    assert!(only_reads(&json!({"run": "arch.inspect", "params": {}})));
    assert!(!only_reads(&json!({"run": 9.9e100})));
    assert!(!only_reads(&json!({"run": ["arch.inspect"]})));
    assert!(!only_reads(&json!({"run": 999999999999.0})));
    assert!(!only_reads(&json!({"run": "arch.insp ect with a very long suffix"})));
}

/// A step whose `shot` is a number or null is *not* a shot step (it has no `as_str` match) and is treated
/// as a write step; only the first `shot` with the exact string names the reference point.
#[test]
fn nearest_step_before_treats_non_string_shot_as_write_and_stops_at_first() {
    let steps: Vec<Value> =
        vec![json!({"shot": 42}), json!({"shot": null}), json!({"shot": "tray"}), json!({"expect": {"at": "/x"}}), json!({"shot": "tray"})];
    // First "tray" is index 2; before it are the 42-step (index 0, write) and the null-step (index 1, write).
    // The nearest non-read is the null-step at index 1.
    assert_eq!(nearest_step_before(&steps, "tray"), Some(&json!({"shot": null})));
    // The later (second) "tray" at index 4 is not the reference: a write step after it is never returned.
    assert_eq!(nearest_step_before(&steps, "nonexistent"), None);
}

/// `steps_from_json` is idempotent on valid input: serialising the steps back and re-parsing returns the
/// same list, in the same order (order is what `nearest_step_before` depends on).
#[test]
fn steps_from_json_round_trip_preserves_steps_in_order() {
    let steps: Vec<Value> = vec![
        json!({"run": "wall", "params": {"points": [[0.0, 0.0], [1.0, 0.0]]}}),
        json!({"expect": {"at": "/reply/walls", "len": 1}}),
        json!({"see": "tr0"}),
        json!({"shot": "tray", "caption": "c"}),
        Value::Null,
        json!({"run": "arch.inspect", "params": {"trays": true}}),
    ];
    let section: Value = json!({"title": "Ceilings", "steps": steps});
    let s = steps_from_json(&section.to_string());
    assert_eq!(s, Some(steps));
}

/// Hostile numeric input: `serde_json` rejects `NaN`/`Inf`/`-Inf` (never valid JSON), so any section
/// that tries to carry a non-finite number is "not a section" and `steps_from_json` returns `None`
/// rather than panicking.
#[test]
fn steps_from_json_rejects_non_finite_numbers() {
    assert_eq!(steps_from_json(r#"{"steps": [NaN]}"#), None);
    assert_eq!(steps_from_json(r#"{"steps": [Infinity]}"#), None);
    assert_eq!(steps_from_json(r#"{"steps": [-Inf]}"#), None);
    assert_eq!(steps_from_json(r#"{"steps": [1e999999999999999999]}"#), None);
}
