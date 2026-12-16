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
