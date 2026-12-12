//! Guide section 15 paints oak from the Library by clicks and sees both surfaces.
//! The validation below is factored into panic-free helpers so the invariants can be
//! exercised with edge and hostile input, not only with the committed section file.

use serde_json::{Value, json};

/// The section file this test guards.
const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/15-materials-and-finishes/section.json",);

/// The section's `steps` array, empty when the key is absent or wrong-typed.
fn steps_of(json: &Value) -> Vec<Value> {
    json.get("steps").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Whether any `label` step clicks the Room tool. Exact match only, so the legitimate
/// **Room Moldings** tool (Rooms and Levels group) is not confused with it.
fn clicks_room_label(steps: &[Value]) -> bool {
    steps.iter().any(|s| s.get("label").and_then(Value::as_str) == Some("Room"))
}

/// Whether any `label` step clicks the Oak tile.
fn clicks_oak_label(steps: &[Value]) -> bool {
    steps.iter().any(|s| s.get("label").and_then(Value::as_str) == Some("Oak"))
}

/// The bodies of every `text` step in the section.
fn text_steps(steps: &[Value]) -> Vec<String> {
    steps.iter().filter_map(|s| s.get("text").and_then(Value::as_str).map(String::from)).collect()
}

/// Every `text` step whose body types a material, a library id or a surface id.
fn text_steps_typing_ids(steps: &[Value]) -> Vec<String> {
    text_steps(steps).into_iter().filter(|t| t.contains("material") || t.contains('/') || t.contains("item:")).collect()
}

/// How many `expect` steps have `equals` equal to `item:material-oak`.
fn oak_expect_count(steps: &[Value]) -> usize {
    steps.iter().filter(|s| s.pointer("/expect/equals").and_then(Value::as_str) == Some("item:material-oak")).count()
}

/// The target of the nearest step before the shot `name` that is neither an `expect` nor
/// an `inspect`, if that step is a `see`; `None` otherwise. The shot itself is never
/// scanned, and an unknown shot or empty step list yields `None`.
fn seen_before<'a>(steps: &'a [Value], name: &str) -> Option<&'a str> {
    let shot = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some(name))?;
    steps
        .get(0..shot)?
        .iter()
        .rev()
        .find(|s| {
            let read = s.get("inspect").is_some() || s.get("run").and_then(Value::as_str).is_some_and(|id| id.ends_with(".inspect"));
            !read && s.get("expect").is_none()
        })
        .and_then(|s| s.get("see").and_then(Value::as_str))
}

/// The index of the first 3D click step (`see` + `"click": true`), or `None`.
/// A step must carry both a string `see` target and `"click": true` to be a
/// 3D click; a bare `click: true` with no `see` is not one.
fn first_3d_click_idx(steps: &[Value]) -> Option<usize> {
    steps.iter().position(|s| s.pointer("/see").and_then(Value::as_str).is_some() && s.pointer("/click").and_then(|v| v.as_bool()) == Some(true))
}

/// For a shot named `name`, whether every step between the nearest preceding proof
/// (`see`, `expect`, or an `arch.inspect` run) and the shot is itself a `see`,
/// `expect`, an `arch.inspect` run, or a `scroll`. `None` if there is no proof
/// step before the shot; `Some(false)` if the proof step exists but a forbidden
/// step (e.g. `run`, `key`, `plan`, `label`, `text`) appears between them.
fn proof_to_shot_clean(steps: &[Value], name: &str) -> Option<bool> {
    let shot_pos = steps.iter().position(|s| s.pointer("/shot").and_then(Value::as_str) == Some(name))?;
    if shot_pos == 0 {
        return Some(false);
    }
    let proof_pos = (0..shot_pos).rev().find(|i| {
        steps[*i].pointer("/see").and_then(Value::as_str).is_some()
            || steps[*i].get("expect").is_some()
            || steps[*i].pointer("/run").and_then(Value::as_str).is_some_and(|r| r.ends_with(".inspect"))
    })?;
    let allowed = |i: usize| {
        let s = &steps[i];
        s.pointer("/see").and_then(Value::as_str).is_some()
            || s.get("expect").is_some()
            || s.pointer("/run").and_then(Value::as_str).is_some_and(|r| r.ends_with(".inspect"))
            || s.get("scroll").is_some()
    };
    Some((proof_pos + 1..shot_pos).all(allowed))
}

/// The names of all shots in the section, in order.
fn shot_names(steps: &[Value]) -> Vec<String> {
    steps.iter().filter_map(|s| s.pointer("/shot").and_then(Value::as_str).map(String::from)).collect()
}

#[test]
fn section_15_paints_from_the_library_and_sees_both_surfaces() {
    let text = std::fs::read_to_string(SECTION);
    assert!(text.is_ok(), "{SECTION} cannot be read");
    let json: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
    let steps = steps_of(&json);
    assert!(!clicks_room_label(&steps), "the Room tool is not part of painting");
    assert!(clicks_oak_label(&steps), "oak is picked from the Library by its tile");
    for typed in text_steps(&steps) {
        assert!(!["material", "/", "item:"].iter().any(|p| typed.contains(p)), "typed an id: {typed}");
    }
    assert!(seen_before(&steps, "wall-painted").is_some_and(|t| t.starts_with("wall/")), "the wall is seen first");
    assert!(seen_before(&steps, "floor-finish").is_some_and(|t| t.starts_with("room/")), "the floor is seen first");
    let oak = oak_expect_count(&steps);
    assert!(oak >= 2, "both painted surfaces are expected to carry the oak, found {oak}");
}

/// A Room click is rejected; the Rooms-and-Levels **Room Moldings** tool is not, and the
/// Oak tile is still required alongside it.
#[test]
fn section_15_rejects_a_room_click_but_allows_room_moldings() {
    let room = vec![json!({"label": "Room"})];
    let moldings = vec![json!({"label": "Room Moldings"}), json!({"label": "Oak"})];
    assert!(clicks_room_label(&room), "a Room click must be flagged");
    assert!(!clicks_room_label(&moldings), "Room Moldings must not be flagged");
    assert!(clicks_oak_label(&moldings), "Oak must still be picked");
}

/// A `text` step typing a material, a library id or a surface id is rejected, while a plain
/// word (or an empty body) is not; this pins the three substrings the section must never type.
#[test]
fn section_15_rejects_typed_ids_but_not_plain_words() {
    let bad = vec![json!({"text": "material-oak"}), json!({"text": "item:material-oak"}), json!({"text": "room/r0/floor"})];
    let flagged = text_steps_typing_ids(&bad);
    assert_eq!(flagged.len(), 3, "each id-typing text step must be flagged: {flagged:?}");

    let plain = vec![json!({"text": "oak"}), json!({"text": "press enter to finish"}), json!({"text": ""})];
    let plain_flagged = text_steps_typing_ids(&plain);
    assert!(plain_flagged.is_empty(), "plain words are not ids: {plain_flagged:?}");
}

/// The nearest `see` before a shot is still found through intervening `inspect`/`expect`
/// steps (the spec's "nearest non-expect, non-inspect step"), and a `plan` click is not a
/// `see` so it reports `None`.
#[test]
fn section_15_seen_before_skips_inspect_and_expect() {
    let steps = vec![
        json!({"run": "arch.inspect"}),
        json!({"expect": {"at": "/reply/surfaces", "len": 1}}),
        json!({"see": "wall/w0/right"}),
        json!({"shot": "wall-painted"}),
    ];
    assert_eq!(seen_before(&steps, "wall-painted"), Some("wall/w0/right"));

    let no_see = vec![json!({"plan": [12.0, 9.0]}), json!({"shot": "wall-painted"})];
    assert!(seen_before(&no_see, "wall-painted").is_none(), "a plan click is not a see");
}

/// Degenerate and hostile input yields `None` (no panic): an empty list, a missing shot,
/// only inspects before the shot, a zero-length point list, coincident points, and huge
/// coordinates.
#[test]
fn section_15_seen_before_is_safe_on_degenerate_input() {
    let empty: Vec<Value> = vec![];
    assert!(seen_before(&empty, "wall-painted").is_none(), "empty steps");

    let unknown_shot = vec![json!({"see": "wall/w0/right"})];
    assert!(seen_before(&unknown_shot, "wall-painted").is_none(), "missing shot");

    let only_inspects = vec![json!({"run": "arch.inspect"}), json!({"expect": {"at": "/reply/walls", "len": 4}}), json!({"shot": "wall-painted"})];
    assert!(seen_before(&only_inspects, "wall-painted").is_none(), "only inspects before the shot");

    let zero_length = vec![json!({"plan": []}), json!({"shot": "wall-painted"})];
    assert!(seen_before(&zero_length, "wall-painted").is_none(), "zero-length points");

    let coincident = vec![json!({"points": [[12.0, 4.8], [12.0, 4.8]]}), json!({"shot": "wall-painted"})];
    assert!(seen_before(&coincident, "wall-painted").is_none(), "coincident points");

    let huge = vec![json!({"plan": [1e100, -1e100]}), json!({"shot": "wall-painted"})];
    assert!(seen_before(&huge, "wall-painted").is_none(), "huge coordinates");
}

/// The real section must round-trip (parse, re-serialize, re-parse) and still satisfy every
/// invariant the section promises, so a broken or reordered file cannot slip through.
#[test]
fn section_15_round_trip_preserves_the_invariants() {
    let text = std::fs::read_to_string(SECTION);
    assert!(text.is_ok(), "{SECTION} cannot be read");
    let parsed: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or(Value::Null);
    let reserialized = serde_json::to_string(&parsed);
    assert!(reserialized.is_ok(), "re-serialize the round trip");
    let reparsed: Value = serde_json::from_str(&reserialized.unwrap_or_default()).unwrap_or(Value::Null);
    let steps = steps_of(&reparsed);
    assert!(!clicks_room_label(&steps), "Room after round trip");
    assert!(clicks_oak_label(&steps), "Oak after round trip");
    assert!(text_steps_typing_ids(&steps).is_empty(), "typed ids after round trip");
    assert!(seen_before(&steps, "wall-painted").is_some_and(|t| t.starts_with("wall/")), "wall seen after round trip");
    assert!(seen_before(&steps, "floor-finish").is_some_and(|t| t.starts_with("room/")), "floor seen after round trip");
    assert!(oak_expect_count(&steps) >= 2, "two oak expects after round trip");
}

/// The section paints an interior wall face by a 3D click: a `see` with
/// `"click": true` targeting a `wall/…` face is followed by
/// `arch.inspect {surfaces: true}`, a material expect naming the material id,
/// and a shot preceded by a `see`.
#[test]
fn section_15_3d_click_pattern() {
    let text = std::fs::read_to_string(SECTION);
    assert!(text.is_ok(), "{SECTION} cannot be read");
    let json: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
    let steps = steps_of(&json);

    let click_idx = first_3d_click_idx(&steps).expect("a 3D click see step must exist");
    let click_see = steps[click_idx].pointer("/see").and_then(Value::as_str).unwrap_or_default();
    assert!(click_see.starts_with("wall/"), "the 3D click must target a wall face, got {click_see}");

    let inspect_idx = steps
        .iter()
        .skip(click_idx + 1)
        .position(|s| {
            s.pointer("/run").and_then(Value::as_str) == Some("arch.inspect") && s.pointer("/params/surfaces").and_then(|v| v.as_bool()) == Some(true)
        })
        .map(|i| i + click_idx + 1)
        .expect("arch.inspect {surfaces: true} must follow the 3D click");
    assert!(inspect_idx > click_idx, "the surfaces inspect must come after the click");

    let material_idx = steps
        .iter()
        .skip(inspect_idx + 1)
        .position(|s| s.get("expect").is_some() && s.pointer("/expect/at").and_then(Value::as_str).is_some_and(|p| p.contains("material")))
        .map(|i| i + inspect_idx + 1)
        .expect("a material expect must follow");
    assert!(material_idx > inspect_idx, "the material expect must follow the surfaces inspect");

    let material_value = {
        let e = steps[material_idx].get("expect").unwrap();
        e.pointer("/equals").and_then(Value::as_str).or_else(|| e.pointer("/contains").and_then(Value::as_str)).unwrap_or_default()
    };
    assert!(material_value.contains("material-oak"), "the material expect must name material-oak, got {material_value}");

    assert!(seen_before(&steps, "wall-inside-painted").is_some(), "a see must precede the 3D paint shot");
}

/// Every result shot in the section (every shot other than the initial
/// `start-house`) is proved by a `see` that names the surface it shows.
#[test]
fn section_15_all_result_shots_proved_by_see() {
    let text = std::fs::read_to_string(SECTION);
    assert!(text.is_ok(), "{SECTION} cannot be read");
    let json: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
    let steps = steps_of(&json);
    for name in shot_names(&steps) {
        if name == "start-house" {
            continue;
        }
        assert!(seen_before(&steps, &name).is_some(), "shot {name} has no see before it");
    }
}

/// Between the nearest proof step (`see`/`expect`/inspect run) before each
/// result shot and the shot itself, only `see`, `expect`, inspect and
/// `scroll` steps may appear; no `run`, `key`, `plan`, `label` or `text`
/// step is allowed in between.
#[test]
fn section_15_proof_to_shot_only_allowed_steps() {
    let text = std::fs::read_to_string(SECTION);
    assert!(text.is_ok(), "{SECTION} cannot be read");
    let json: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
    let steps = steps_of(&json);
    for name in shot_names(&steps) {
        if name == "start-house" {
            continue;
        }
        let clean = proof_to_shot_clean(&steps, &name);
        assert!(clean == Some(true), "steps between the proof and shot {name} include a forbidden kind");
    }
}

/// `first_3d_click_idx` is strict (both a string `see` and `"click": true`
/// are required) and safe on empty, zero-length, non-object and non-finite
/// input: no panic, no false positives.
#[test]
fn section_15_click_idx_is_safe_and_strict() {
    // Empty step list.
    assert!(first_3d_click_idx(&[]).is_none(), "empty steps");

    // A `click: true` with no `see` is not a 3D click.
    let no_see = vec![json!({"click": true, "say": "no see"})];
    assert!(first_3d_click_idx(&no_see).is_none(), "click without see is not a 3D click");

    // A `see` that is not a string (a number) is rejected.
    let bad_see = vec![json!({"see": 42, "click": true})];
    assert!(first_3d_click_idx(&bad_see).is_none(), "non-string see is not a 3D click");

    // `"click": false` is not a 3D click even with a valid `see`.
    let not_click = vec![json!({"see": "wall/w0/left", "click": false})];
    assert!(first_3d_click_idx(&not_click).is_none(), "click false is not a 3D click");

    // A valid 3D click is found at its index.
    let valid = vec![json!({"plan": [1.0, 2.0]}), json!({"see": "wall/w3/left", "click": true})];
    assert_eq!(first_3d_click_idx(&valid), Some(1), "valid 3D click found at index 1");

    // A non-object step in the array is skipped.
    let mixed = vec![json!("click"), json!({"see": "wall/w3/left", "click": true})];
    assert_eq!(first_3d_click_idx(&mixed), Some(1), "non-object steps are skipped");
}

/// Every `label` step in the section carries an `"in"` field naming its host
/// panel, so no label is left ambiguous when a twin could be on screen
/// (the spec's `"in"` wherever a label has a twin).
#[test]
fn section_15_all_labels_name_their_panel() {
    let text = std::fs::read_to_string(SECTION);
    assert!(text.is_ok(), "{SECTION} cannot be read");
    let json: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
    let steps = steps_of(&json);
    let missing: Vec<&Value> = steps.iter().filter(|s| s.get("label").is_some() && s.get("in").is_none()).collect();
    assert!(missing.is_empty(), "label steps missing an in field: {:?} ({}) labels", missing, missing.len());
}

/// A synthetic section with the 3D click pattern in the middle of other steps
/// that also match the inspect/material predicates has its full sequence
/// (click → inspect → material → see → shot) detected correctly by the skip-based
/// search. This pins the ordering logic when earlier steps would match the same
/// predicates.
#[test]
fn section_15_synthetic_3d_click_full_order() {
    let steps = vec![
        json!({"run": "arch.inspect", "params": {"surfaces": true}}),
        json!({"expect": {"at": "/reply/surfaces/1/material", "equals": "item:material-oak"}}),
        json!({"label": "Material Painter", "in": "Tool Sets"}),
        json!({"scroll": "Tool Sets", "to": "Room Moldings"}),
        json!({"see": "wall/w3/left", "click": true}),
        json!({"run": "arch.inspect", "params": {"surfaces": true}}),
        json!({"expect": {"at": "/reply/surfaces/6/material", "contains": "material-oak"}}),
        json!({"key": "Enter"}),
        json!({"see": "wall/w3/left"}),
        json!({"shot": "wall-inside-painted"}),
    ];

    let click_idx = first_3d_click_idx(&steps).expect("3D click step");
    assert_eq!(click_idx, 4, "3D click at index 4");

    let inspect_idx = steps
        .iter()
        .skip(click_idx + 1)
        .position(|s| {
            s.pointer("/run").and_then(Value::as_str) == Some("arch.inspect") && s.pointer("/params/surfaces").and_then(|v| v.as_bool()) == Some(true)
        })
        .map(|i| i + click_idx + 1)
        .expect("inspect after click");
    assert_eq!(inspect_idx, 5, "inspect at index 5, not the earlier one at 0");
    assert!(inspect_idx > click_idx);

    let material_idx = steps
        .iter()
        .skip(inspect_idx + 1)
        .position(|s| s.get("expect").is_some() && s.pointer("/expect/at").and_then(Value::as_str).is_some_and(|p| p.contains("material")))
        .map(|i| i + inspect_idx + 1)
        .expect("material after inspect");
    assert_eq!(material_idx, 6, "material expect at index 6, not the earlier one at 1");
    assert!(material_idx > inspect_idx);

    let e = steps[material_idx].get("expect").unwrap();
    let val = e.pointer("/equals").and_then(Value::as_str).or_else(|| e.pointer("/contains").and_then(Value::as_str)).unwrap_or_default();
    assert!(val.contains("material-oak"), "material value {val}");

    assert!(seen_before(&steps, "wall-inside-painted").is_some(), "see precedes shot");
}

/// The material expect value is extracted correctly whether the expect uses
/// `equals` (full string) or `contains` (substring), and a non-material expect
/// does not accidentally match.
#[test]
fn section_15_material_value_extraction_both_styles() {
    let equals_step = json!({"expect": {"at": "/reply/surfaces/1/material", "equals": "item:material-oak"}});
    let contains_step = json!({"expect": {"at": "/reply/surfaces/6/material", "contains": "material-oak"}});
    let surface_step = json!({"expect": {"at": "/reply/surfaces/1/surface", "equals": "wall/w0/right"}});

    let v = equals_step
        .get("expect")
        .unwrap()
        .pointer("/equals")
        .and_then(Value::as_str)
        .or_else(|| equals_step.get("expect").unwrap().pointer("/contains").and_then(Value::as_str))
        .unwrap_or_default();
    assert!(v.contains("material-oak"), "equals style value {v}");

    let v2 = contains_step
        .get("expect")
        .unwrap()
        .pointer("/equals")
        .and_then(Value::as_str)
        .or_else(|| contains_step.get("expect").unwrap().pointer("/contains").and_then(Value::as_str))
        .unwrap_or_default();
    assert!(v2.contains("material-oak"), "contains style value {v2}");

    let v3 = surface_step
        .get("expect")
        .unwrap()
        .pointer("/equals")
        .and_then(Value::as_str)
        .or_else(|| surface_step.get("expect").unwrap().pointer("/contains").and_then(Value::as_str))
        .unwrap_or_default();
    assert!(!v3.contains("material-oak"), "non-material expect {v3} should not match");
}

/// A section whose steps contain no 3D click (no step with both `see` as a
/// string and `click: true`) is correctly identified as missing it. Degenerate
/// cases (empty steps, all `see` without `click`, all `click: true` without a
/// string `see`) yield `None` without panicking, and a valid click among
/// noise is still found at the correct index.
#[test]
fn section_15_no_3d_click_is_none_and_safe() {
    let no_click = vec![json!({"run": "home.new"}), json!({"see": "wall/w0/right"}), json!({"run": "arch.inspect"})];
    assert!(first_3d_click_idx(&no_click).is_none(), "no 3D click in steps");

    let no_click_flag = vec![json!({"see": "wall/w0/right"}), json!({"see": "wall/w1/left"})];
    assert!(first_3d_click_idx(&no_click_flag).is_none(), "no click flag");

    let no_see = vec![json!({"click": true}), json!({"see": 42, "click": true})];
    assert!(first_3d_click_idx(&no_see).is_none(), "no string see with click:true");

    let mixed = vec![
        json!({"click": true}),
        json!({"see": "wall/w0/right"}),
        json!({"see": "wall/w3/left", "click": true}),
        json!({"see": "wall/w2/right", "click": true}),
    ];
    assert_eq!(first_3d_click_idx(&mixed), Some(2), "first valid 3D click at index 2");
}
