//! The automatic roof of a level: named by its name or its number, over what no higher storey stands on.

use cadcraft_engine::Session;
use cadcraft_geom::{Vec2, point_in_polygon};
use serde_json::{Value, json};

/// A ground floor of 10 by 8 m with a second storey on the 6 m of it in the west.
fn house() -> Session {
    let mut s = Session::new();
    let mut run = |cmd: &str, p: Value| {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    };
    run("new", json!({"metric": true}));
    run("wall", json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "exterior": true}));
    run("level", json!({"name": "Upper", "elevation": 3.0}));
    run("wall", json!({"points": [[0, 0], [6, 0], [6, 8], [0, 8]], "closed": true, "thickness": 0.2, "exterior": true, "level": "Upper"}));
    s
}

fn covered(s: &Session, level: u32) -> Vec<bool> {
    let m = &s.doc().unwrap().arch;
    let over = |x: f64| m.roofs.iter().filter(|r| r.level == level).flat_map(|r| &r.planes).any(|p| point_in_polygon(&p.ring, Vec2::new(x, 4.3)));
    [1.0, 5.9, 6.3, 9.9].map(over).to_vec()
}

#[test]
fn a_level_is_named_by_its_number_or_its_name() {
    for level in [json!(0), json!("Level 1"), json!("level 1 ")] {
        let mut s = house();
        s.execute("roofauto", &json!({ "level": level })).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.iter().map(|r| r.level).collect::<Vec<_>>(), [0], "{level}");
        assert_eq!(covered(&s, 0), [false, false, true, true], "{level}");
    }
    let mut s = house();
    s.execute("roofauto", &json!({ "level": 1 })).unwrap();
    assert_eq!(covered(&s, 1), [true, true, false, false]);
    s.execute("roofauto", &json!({})).unwrap();
    assert_eq!(s.doc().unwrap().arch.roofs.len(), 1, "without a level it is the top one");
}

#[test]
fn a_level_that_is_none_is_refused_and_named() {
    for (cmd, rest) in [
        ("roofauto", json!({})),
        ("niche", json!({"wall": "w0", "offset": 3, "width": 0.6, "height": 0.6, "sill": 1})),
        ("roofplane", json!({"points": [[0, 0], [4, 0], [4, 3], [0, 3]], "base": [[0, 0], [4, 0]]})),
    ] {
        for level in [json!(7), json!(1.5), json!(-1), json!("Attic"), json!(true), json!([0])] {
            let mut s = house();
            let mut p = rest.clone();
            p["level"] = level.clone();
            if cmd == "roofplane" && level == json!(7) {
                continue; // that is the top level there
            }
            let e = s.execute(cmd, &p).unwrap_err().to_string();
            assert!(e.contains(&format!("no level {level}")), "{cmd} {level}: {e}");
            assert!(s.doc().unwrap().arch.roofs.is_empty());
        }
    }
}

#[test]
fn the_roof_of_a_lower_level_follows_the_storey_on_it() {
    let mut s = house();
    s.execute("roofauto", &json!({ "level": 0 })).unwrap();
    // The east wall of the upper storey moves in by 2 m.
    s.execute("wall.delete", &json!({"id": "w5"})).unwrap();
    s.execute("wall.delete", &json!({"id": "w4"})).unwrap();
    s.execute("wall.delete", &json!({"id": "w6"})).unwrap();
    s.execute("wall", &json!({"points": [[0, 0], [4, 0], [4, 8], [0, 8]], "thickness": 0.2, "exterior": true, "level": "Upper"})).unwrap();
    assert_eq!(covered(&s, 0), [false, true, true, true]);
}

#[test]
fn nothing_is_left_to_roof_under_a_storey_of_the_same_size() {
    let mut s = house();
    s.execute("wall", &json!({"points": [[6, 0], [10, 0], [10, 8], [6, 8]], "thickness": 0.2, "exterior": true, "level": "Upper"})).unwrap();
    s.execute("wall.delete", &json!({"id": "w5"})).unwrap();
    let e = s.execute("roofauto", &json!({ "level": "Level 1" })).unwrap_err().to_string();
    assert!(e.contains("higher storey stands on all of this level"), "{e}");
}
