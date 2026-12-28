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

const WHOLE: [bool; 4] = [true; 4];
const WING: [bool; 4] = [false, false, true, true];

fn go(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// A ring of outside walls from (`x0`, `y0`) to (`x1`, `y1`) on `level`.
fn ring(s: &mut Session, [x0, y0, x1, y1]: [f64; 4], level: &str, height: f64) -> Value {
    let points = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    go(s, "wall", json!({"points": points, "closed": true, "thickness": 0.2, "exterior": true, "level": level, "height": height}))
}

/// A ground floor from x = 0 to `east`, 8 m deep, and a level `Upper` at `z` without walls.
fn ground(east: f64, z: f64) -> Session {
    let mut s = Session::new();
    go(&mut s, "new", json!({"metric": true}));
    ring(&mut s, [0.0, 0.0, east, 8.0], "Level 1", 2.7);
    go(&mut s, "level", json!({"name": "Upper", "elevation": z}));
    s
}

fn planes(s: &Session) -> Vec<cadcraft_doc::RoofPlane> {
    s.doc().unwrap().arch.roofs.iter().filter(|r| r.level == 0).flat_map(|r| r.planes.clone()).collect()
}

/// The walls of a room under the roof are no storey on the level, whether they are there before the roof or after it.
#[test]
fn a_room_under_the_roof_does_not_open_it() {
    let roof = json!({"level": 0, "style": "gable", "pitchRise": 12});
    let mut alone = ground(10.0, 3.0);
    go(&mut alone, "roofauto", roof.clone());
    for first in [true, false] {
        let mut s = ground(10.0, 3.0);
        if first {
            ring(&mut s, [1.0, 2.5, 9.0, 5.5], "Upper", 1.2);
        }
        go(&mut s, "roofauto", roof.clone());
        if !first {
            ring(&mut s, [1.0, 2.5, 9.0, 5.5], "Upper", 1.2);
        }
        assert_eq!(planes(&s), planes(&alone), "walls first: {first}");
        // Walls that come out of the roof do.
        let id = |n: u32| format!("w{n}");
        go(&mut s, "wall.edit", json!({"ids": (4..8).map(id).collect::<Vec<_>>(), "height": 4.5}));
        assert!(!planes(&s).iter().any(|p| point_in_polygon(&p.ring, Vec2::new(5.0, 4.3))), "walls first: {first}");
    }
}

/// A building beside the level's whose floor lies a step higher has a wall in common with it and stands on none of it.
#[test]
fn a_neighbour_with_a_higher_floor_is_no_storey_on_the_level() {
    for style in ["hip", "gable"] {
        let mut alone = ground(6.0, 0.3);
        go(&mut alone, "roofauto", json!({"level": 0, "overhang": 0.5, "style": style}));
        for step in [0.01, 0.3, 1.0] {
            let mut s = ground(6.0, step);
            ring(&mut s, [6.0, 0.0, 12.0, 8.0], "Upper", 2.7);
            go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.5, "style": style}));
            assert_eq!(planes(&s), planes(&alone), "{style}, {step} m higher");
        }
    }
    // One that is higher than the whole roof ends it: the roof would stick into its wall.
    let mut s = ground(6.0, 0.3);
    ring(&mut s, [6.0, 0.0, 12.0, 8.0], "Upper", 6.0);
    go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.5}));
    assert!(planes(&s).iter().flat_map(|p| &p.ring).all(|p| p.x < 5.9 + 1e-6));
}

/// A storey that stands high over the roof leaves it whole.
#[test]
fn a_roof_goes_on_under_a_storey_far_above_it() {
    let mut s = ground(10.0, 6.0);
    ring(&mut s, [0.0, 0.0, 6.0, 8.0], "Upper", 2.7);
    go(&mut s, "roofauto", json!({"level": 0}));
    assert_eq!(covered(&s, 0), WHOLE);
}

#[test]
fn the_roof_follows_when_the_level_of_the_storey_goes_or_moves() {
    let start = || {
        let mut s = house();
        go(&mut s, "roofauto", json!({"level": 0}));
        assert_eq!(covered(&s, 0), WING);
        s
    };
    let mut s = start();
    go(&mut s, "level.delete", json!({"level": "Upper"}));
    assert_eq!(covered(&s, 0), WHOLE, "deleted");
    go(&mut s, "undo", json!({}));
    assert_eq!(covered(&s, 0), WING, "in one step with the level");
    let mut s = start();
    go(&mut s, "level.edit", json!({"level": "Upper", "elevation": -3.0}));
    assert_eq!(covered(&s, 0), WHOLE, "below the ground floor");
    go(&mut s, "level.edit", json!({"level": "Upper", "elevation": 3.0}));
    assert_eq!(covered(&s, 0), WING, "and back");
    // The roof of a level that moves goes with it.
    go(&mut s, "level.edit", json!({"level": "Level 1", "elevation": 0.2}));
    assert!(planes(&s).iter().all(|p| (p.eave_z - 2.9).abs() < 1e-9), "{:?}", planes(&s));
}

/// With a wall of the storey gone or moved off, how far it reaches is not known: the roof stays as it was.
#[test]
fn a_storey_with_an_open_outline_leaves_the_roof_as_it_was() {
    let mut s = house();
    go(&mut s, "roofauto", json!({"level": 0}));
    let was = planes(&s);
    let r = go(&mut s, "wall.delete", json!({"id": "w5"}));
    assert_eq!(planes(&s), was, "one wall deleted");
    assert!(r["roofsKept"][0]["why"].as_str().is_some_and(|w| w.contains("higher storey")), "{r}");
    assert!(s.log.iter().any(|l| l.contains("r0") && l.contains("higher storey")), "{:?}", s.log);
    // Nor does an edit of the ground floor take it through what still stands.
    go(&mut s, "wall", json!({"points": [[20, 0], [24, 0]], "thickness": 0.2, "exterior": true}));
    assert_eq!(planes(&s), was, "a wall drawn on the ground floor");
    go(&mut s, "undo", json!({}));
    go(&mut s, "wall.delete", json!({"id": "w4"}));
    assert_eq!(planes(&s), was, "two walls deleted");
    // Asked for, such a roof is refused.
    let e = s.execute("roofauto", &json!({"level": 0})).unwrap_err().to_string();
    assert!(e.contains("outside walls of a higher storey"), "{e}");

    let mut s = house();
    go(&mut s, "roofauto", json!({"level": 0}));
    let wall = cadcraft_doc::arch_handle(cadcraft_doc::ArchId(5)).hex();
    go(&mut s, "move", json!({"handles": [wall], "delta": [1.0, 0.0]}));
    assert_eq!(planes(&s), was, "one wall moved");
    go(&mut s, "wall", json!({"points": [[6, 0], [6, 8]], "thickness": 0.2, "exterior": true, "level": "Upper"}));
    assert_eq!(covered(&s, 0), WING, "closed again");
}

/// A wall that encloses nothing is no storey. With outside walls inside it a storey has no outline, for its own roof or
/// for one below it, and the lower roof does not go through it for that.
#[test]
fn a_wall_too_many_on_the_level_above() {
    let mut s = ground(10.0, 3.0);
    go(&mut s, "wall", json!({"points": [[3, 1], [3, 7]], "thickness": 0.2, "exterior": true, "level": "Upper"}));
    go(&mut s, "roofauto", json!({"level": 0}));
    assert_eq!(covered(&s, 0), WHOLE);
    let mut s = house();
    go(&mut s, "wall", json!({"points": [[1, 1], [4, 1], [4, 5]], "thickness": 0.2, "exterior": true, "level": "Upper"}));
    let e = s.execute("roofauto", &json!({"level": 0})).unwrap_err().to_string();
    assert!(e.contains("outside walls of a higher storey"), "{e}");
    go(&mut s, "wall.edit", json!({"ids": ["w8", "w9"], "exterior": false}));
    go(&mut s, "roofauto", json!({"level": 0}));
    assert_eq!(covered(&s, 0), WING);
}

/// A roof that a full storey takes the place of goes, and the command that drew the storey says so.
#[test]
fn a_roof_that_goes_is_named_in_the_reply() {
    let mut s = ground(10.0, 3.0);
    go(&mut s, "roofauto", json!({"level": 0, "style": "mansard", "gutters": true}));
    let r = ring(&mut s, [0.0, 0.0, 10.0, 8.0], "Upper", 2.7);
    assert!(planes(&s).is_empty());
    assert_eq!((r["roofsRebuilt"].as_u64(), r["roofsRemoved"][0]["id"].as_str()), (Some(0), Some("r0")), "{r}");
    assert!(r["roofsRemoved"][0]["why"].as_str().is_some_and(|w| w.contains("higher storey stands on all of this level")), "{r}");
    assert!(s.log.iter().any(|l| l.contains("Level 1") && l.contains("higher storey stands on all")), "{:?}", s.log);
    go(&mut s, "undo", json!({}));
    assert_eq!(covered(&s, 0), WHOLE);
    // Nothing is said when nothing happens.
    let r = ring(&mut s, [20.0, 0.0, 30.0, 8.0], "Upper", 2.7);
    assert!(r.get("roofsRemoved").is_none() && r.get("roofsKept").is_none(), "{r}");
}
