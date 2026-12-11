//! Guide section 15 paints oak from the Library by clicks and sees both surfaces.

use serde_json::Value;

const SECTION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections/15-materials-and-finishes/section.json");

/// The target of the last step before the shot `name` that is neither an `expect` nor an `inspect`,
/// if that step is a `see`.
fn seen_before<'a>(steps: &'a [Value], name: &str) -> Option<&'a str> {
    let shot = steps.iter().position(|s| s.get("shot").and_then(Value::as_str) == Some(name))?;
    let step = steps.get(..shot)?.iter().rev().find(|s| {
        let read = s.get("inspect").is_some() || s.get("run").and_then(Value::as_str).is_some_and(|id| id.ends_with(".inspect"));
        !read && s.get("expect").is_none()
    })?;
    step.get("see").and_then(Value::as_str)
}

#[test]
fn section_15_paints_from_the_library_and_sees_both_surfaces() {
    let text = std::fs::read_to_string(SECTION);
    assert!(text.is_ok(), "{SECTION} cannot be read");
    let json: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
    let steps = json.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
    let labels: Vec<&str> = steps.iter().filter_map(|s| s.get("label").and_then(Value::as_str)).collect();
    assert!(!labels.contains(&"Room"), "the Room tool is not part of painting");
    assert!(labels.contains(&"Oak"), "oak is picked from the Library by its tile");
    for typed in steps.iter().filter_map(|s| s.get("text").and_then(Value::as_str)) {
        assert!(!["material", "/", "item:"].iter().any(|p| typed.contains(p)), "typed an id: {typed}");
    }
    assert!(seen_before(&steps, "wall-painted").is_some_and(|t| t.starts_with("wall/")), "the wall is seen first");
    assert!(seen_before(&steps, "floor-finish").is_some_and(|t| t.starts_with("room/")), "the floor is seen first");
    let oak = steps.iter().filter(|s| s.pointer("/expect/equals").and_then(Value::as_str) == Some("item:material-oak")).count();
    assert!(oak >= 2, "both painted surfaces are expected to carry the oak, found {oak}");
}
