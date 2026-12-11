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
