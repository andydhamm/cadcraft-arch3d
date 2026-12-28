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
        ("roofplane", json!({"polygon": [[0, 0], [4, 0], [4, 3], [0, 3]], "baseEdge": [[0, 0], [4, 0]]})),
    ] {
        for level in [json!(7), json!(1.5), json!(-1), json!("Attic"), json!(true), json!([0])] {
            let mut s = house();
            let mut p = rest.clone();
            p["level"] = level.clone();
            let e = s.execute(cmd, &p).unwrap_err().to_string();
            let says = if level.is_string() || level.is_number() { format!("unknown level {level}") } else { format!("not {level}") };
            assert!(e.contains("`level`") && e.contains(&says), "{cmd} {level}: {e}");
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
    let roof = json!({"level": 0, "style": "gable", "pitch": 12});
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

/// The ground the roof of the ground floor covers, in square metres.
fn area(s: &Session) -> f64 {
    planes(s).iter().filter(|p| p.is_covering()).map(|p| p.projected_area).sum()
}

/// The underside of the roof of the ground floor over (`x`, `y`).
fn underside(s: &Session, x: f64, y: f64) -> Option<f64> {
    let at = Vec2::new(x, y);
    let over = planes(s).into_iter().filter(|p| p.is_covering() && point_in_polygon(&p.ring, at));
    over.filter_map(|p| cadcraft_arch::ceiling::underside_z_of(&p, at)).reduce(f64::max)
}

/// An outside wall by itself in the garden, or inside the house, has nothing to do with the roof.
#[test]
fn a_garden_wall_does_not_keep_the_roof_from_following() {
    for (garden, storeys) in [([[15, 0], [19, 0]], "beside"), ([[10, 0], [16, 0]], "from the corner")] {
        let start = || {
            let mut s = house();
            go(&mut s, "wall", json!({"points": garden, "thickness": 0.2, "exterior": true, "level": 0}));
            go(&mut s, "roofauto", json!({"level": 0}));
            assert_eq!(covered(&s, 0), WING, "{storeys}");
            s
        };
        let mut s = start();
        let r = go(&mut s, "level.delete", json!({"level": "Upper"}));
        assert_eq!(covered(&s, 0), WHOLE, "deleted, {storeys}: {r}");
        let mut s = start();
        go(&mut s, "level.edit", json!({"level": "Upper", "elevation": 6.0}));
        assert_eq!(covered(&s, 0), WHOLE, "raised, {storeys}");
        let mut s = start();
        let ring: Vec<String> = (4..8).map(|n| cadcraft_doc::arch_handle(cadcraft_doc::ArchId(n)).hex()).collect();
        go(&mut s, "move", json!({"handles": ring, "delta": [4.0, 0.0]}));
        assert_eq!(covered(&s, 0), [true, false, false, false], "moved, {storeys}");
        // One of the walls of the house does keep it: the roof has no outline then.
        let mut s = start();
        let was = planes(&s);
        go(&mut s, "wall.delete", json!({"id": "w1"}));
        assert_eq!(planes(&s), was, "{storeys}");
        go(&mut s, "level.delete", json!({"level": "Upper"}));
        assert_eq!(planes(&s), was, "{storeys}");
    }
}

/// A house copied with its roof past a garden wall has a roof over each; the next change makes one of them.
#[test]
fn the_roofs_of_a_house_and_its_copy_become_one() {
    let mut s = ground(10.0, 3.0);
    go(&mut s, "wall", json!({"points": [[12, 0], [12, 5]], "thickness": 0.2, "exterior": true, "level": 0}));
    go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.0}));
    let house: Vec<String> = (0..4).map(|n| cadcraft_doc::arch_handle(cadcraft_doc::ArchId(n)).hex()).collect();
    go(&mut s, "copy", json!({"handles": house, "delta": [20, 0]}));
    assert!((area(&s) - 2.0 * 10.2 * 8.2).abs() < 1e-6, "{}", area(&s));
    let first = cadcraft_doc::roof_handle(cadcraft_doc::ArchId(0)).hex();
    let with_roof = [house, vec![first]].concat();
    go(&mut s, "copy", json!({"handles": with_roof, "delta": [40, 0]}));
    let total: f64 = 3.0 * 10.2 * 8.2;
    go(&mut s, "wall.edit", json!({"id": "w0", "height": 3.0}));
    assert!((area(&s) - total).abs() < 1e-6, "{} of {total}", area(&s));
    assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
}

/// The deck of a flat roof with a parapet lies within the walls round it, so no wall of the storey stands over it.
#[test]
fn a_roof_with_a_parapet_goes_under_a_storey_of_the_same_size() {
    let flat = json!({"level": 0, "style": "flat", "parapetHeight": 0.4});
    let mut s = ground(10.0, 3.0);
    go(&mut s, "roofauto", flat.clone());
    assert!(area(&s) > 70.0);
    let r = ring(&mut s, [0.0, 0.0, 10.0, 8.0], "Upper", 2.7);
    assert!(planes(&s).is_empty(), "{r}");
    let e = s.execute("roofauto", &flat).unwrap_err().to_string();
    assert!(e.contains("higher storey stands on all of this level"), "{e}");
    // A second building on the level has its roof all the same.
    ring(&mut s, [14.0, 0.0, 20.0, 8.0], "Level 1", 2.7);
    go(&mut s, "roofauto", flat);
    assert!(planes(&s).iter().flat_map(|p| &p.ring).all(|p| p.x > 13.0), "{:?}", planes(&s));
}

/// A storey that stands out over the lower one on all sides has none of its walls over the lower roof.
#[test]
fn a_storey_that_stands_out_all_round_takes_the_place_of_the_roof() {
    for (by, style) in [(1.0, "hip"), (1.0, "gable"), (0.3, "hip"), (0.3, "flat")] {
        let mut s = ground(10.0, 3.0);
        go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.0}));
        let r = ring(&mut s, [-by, -by, 10.0 + by, 8.0 + by], "Upper", 2.7);
        assert!(planes(&s).is_empty(), "{by} {style}: {r}");
        // High over the roof it is in nobody's way.
        go(&mut s, "level.edit", json!({"level": "Upper", "elevation": 9.0}));
        go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.0}));
        assert!((area(&s) - 10.2 * 8.2).abs() < 1e-6, "{by} {style}");
    }
}

/// An eave that goes on in line with the wall of the storey takes an overhang and a height of its own.
#[test]
fn an_eave_in_line_with_the_storey_has_its_own_overhang() {
    let ell = [[0, 0], [12, 0], [12, 9], [6, 9], [6, 5], [0, 5]];
    for (own, reach) in [(json!({"overhang": 0.8}), 0.8), (json!({"overhang": 0.0, "eaveHeight": 3.2}), 0.0)] {
        let mut s = Session::new();
        go(&mut s, "new", json!({"metric": true}));
        go(&mut s, "wall", json!({"points": ell, "closed": true, "thickness": 0.2, "exterior": true, "height": 2.7}));
        go(&mut s, "level", json!({"name": "Upper", "elevation": 3.0}));
        ring(&mut s, [0.0, 0.0, 6.0, 5.0], "Upper", 2.7);
        let mut p = json!({"id": "w0"});
        p.as_object_mut().unwrap().extend(own.as_object().unwrap().clone());
        go(&mut s, "wall.roof", p);
        go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.4}));
        let low = |f: &dyn Fn(&Vec2) -> f64| planes(&s).iter().flat_map(|p| p.ring.clone()).map(|p| f(&p)).fold(f64::INFINITY, f64::min);
        assert!((low(&|p| p.y) + 0.1 + reach).abs() < 2e-3, "{own}: {}", low(&|p| p.y));
        assert!((low(&|p| -p.x) + 12.5).abs() < 1e-6, "{own}: the others keep the roof's");
        assert!(!planes(&s).iter().any(|p| point_in_polygon(&p.ring, Vec2::new(5.9, 2.0))), "{own}");
    }
}

/// Between two storeys, and in the court of one, the only sides of its own that a part has are its short ones.
#[test]
fn the_part_between_two_storeys_has_a_roof_in_every_style() {
    let link = |s: &mut Session| {
        ring(s, [0.0, 0.0, 5.0, 8.0], "Upper", 2.7);
        ring(s, [9.0, 0.0, 14.0, 8.0], "Upper", 2.7)
    };
    let court = |s: &mut Session| {
        let u = [[0, 0], [14, 0], [14, 8], [9, 8], [9, 3], [5, 3], [5, 8], [0, 8]];
        go(s, "wall", json!({"points": u, "closed": true, "thickness": 0.2, "exterior": true, "level": "Upper"}))
    };
    type Draw<'a> = &'a dyn Fn(&mut Session) -> Value;
    let cases: [(&str, Draw, f64, f64); 2] = [("link", &link, 3.8 * 8.2, 0.0), ("court", &court, 3.8 * 5.0, 3.1)];
    for (name, draw, want, back) in cases {
        for style in ["gable", "gambrel", "halfHip", "dutchGable", "hip", "shed"] {
            let mut s = ground(14.0, 3.0);
            go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.0}));
            let r = draw(&mut s);
            assert!((area(&s) - want).abs() < 1e-6, "{name} {style}: {} of {want} m²: {r}", area(&s));
            go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.0}));
            assert!((area(&s) - want).abs() < 1e-6, "{name} {style}: asked for");
            // It rises from its open side.
            let (low, high) = (underside(&s, 7.0, 7.9), underside(&s, 7.0, back + 1.0));
            assert!(low.zip(high).is_some_and(|(l, h)| style == "shed" || h > l + 0.1), "{name} {style}: {low:?} {high:?}");
        }
    }
    // Walls that are told to be gables are the only sides here too.
    let mut s = ground(14.0, 3.0);
    link(&mut s);
    for w in ["w0", "w2"] {
        go(&mut s, "wall.roof", json!({"id": w, "roof": "gable"}));
    }
    go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.0}));
    assert!((area(&s) - 3.8 * 8.2).abs() < 1e-6);
}

/// A house of a ground floor and storeys on it, `Upper` at 3 m, their corners turned by `turn` degrees and rounded to
/// `decimals`.
fn stacked(floor: &[[f64; 2]], storeys: &[&[[f64; 2]]], turn: f64, decimals: i32) -> Session {
    let (sin, cos) = turn.to_radians().sin_cos();
    let unit = 10f64.powi(decimals);
    let at = |p: &[f64; 2]| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos].map(|v| if decimals < 12 { (v * unit).round() / unit } else { v });
    let mut s = Session::new();
    go(&mut s, "new", json!({"metric": true}));
    let mut draw = |ring: &[[f64; 2]], level: u32| {
        let points: Vec<[f64; 2]> = ring.iter().map(at).collect();
        go(&mut s, "wall", json!({"points": points, "closed": true, "thickness": 0.2, "exterior": true, "level": level, "height": 2.7}));
        if level == 0 {
            go(&mut s, "level", json!({"name": "Upper", "elevation": 3.0}));
        }
    };
    draw(floor, 0);
    storeys.iter().for_each(|ring| draw(ring, 1));
    s
}

fn corners(x0: f64, y0: f64, x1: f64, y1: f64) -> [[f64; 2]; 4] {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// What is wrong with the roof of the ground floor: floor beside the storeys that it leaves open, places it covers
/// twice, planes far from the house or in the rooms of a storey, and steps between two of its slopes.
fn faults(s: &Session) -> Vec<String> {
    let m = &s.doc().unwrap().arch;
    let own: Vec<Vec<Vec2>> = cadcraft_arch::roof::outer_footprints(m, 0).into_iter().map(|f| f.outer).collect();
    let above: Vec<Vec<Vec2>> = cadcraft_arch::roof::outer_footprints(m, 1).into_iter().map(|f| f.outer).collect();
    let covering: Vec<cadcraft_doc::RoofPlane> = planes(s).into_iter().filter(|p| p.is_covering()).collect();
    let z = |p: &cadcraft_doc::RoofPlane, at: Vec2| cadcraft_arch::ceiling::underside_z_of(p, at).unwrap();
    let near = |ring: &[Vec2], at: Vec2| {
        let edges = ring.iter().zip(ring.iter().cycle().skip(1));
        edges.map(|(a, b)| cadcraft_arch::poly::point_segment_dist(at, *a, *b)).fold(f64::INFINITY, f64::min)
    };
    let within = |rings: &[Vec<Vec2>], at: Vec2, by: f64| rings.iter().any(|r| point_in_polygon(r, at) && near(r, at) > by);
    let bounds = |f: fn(f64, f64) -> f64, from: f64, of: fn(&Vec2) -> f64| own.iter().flatten().map(of).fold(from, f);
    let (x0, x1) = (bounds(f64::min, f64::INFINITY, |p| p.x), bounds(f64::max, f64::NEG_INFINITY, |p| p.x));
    let (y0, y1) = (bounds(f64::min, f64::INFINITY, |p| p.y), bounds(f64::max, f64::NEG_INFINITY, |p| p.y));
    let mut out = Vec::new();
    let far = |p: &Vec2| !p.is_finite() || p.x < x0 - 3.0 || p.x > x1 + 3.0 || p.y < y0 - 3.0 || p.y > y1 + 3.0;
    if covering.iter().flat_map(|p| &p.ring).any(far) {
        out.push("reaches far from the house".to_string());
    }
    const STEP: f64 = 0.31;
    for (i, j) in (0..=((x1 - x0) / STEP) as u32).flat_map(|i| (0..=((y1 - y0) / STEP) as u32).map(move |j| (i, j))) {
        let at = Vec2::new(x0 + 0.043 + f64::from(i) * STEP, y0 + 0.029 + f64::from(j) * STEP);
        if !within(&own, at, 0.12) {
            continue;
        }
        let over = covering.iter().filter(|p| point_in_polygon(&p.ring, at) && near(&p.ring, at) > 0.01).count();
        let beside = !above.iter().any(|r| point_in_polygon(r, at) || near(r, at) < 0.42);
        if beside && !covering.iter().any(|p| point_in_polygon(&p.ring, at)) {
            out.push(format!("open at {at:?}"));
        }
        if over > 1 {
            out.push(format!("twice at {at:?}"));
        }
        // Over the floor of the storey, and lower than its walls by more than the roof is thick.
        let inside = |p: &&cadcraft_doc::RoofPlane| point_in_polygon(&p.ring, at) && (3.04..5.2).contains(&z(p, at));
        if within(&above, at, 0.12) && covering.iter().any(|p| inside(&p)) {
            out.push(format!("in a room at {at:?}"));
        }
    }
    for (i, p) in covering.iter().enumerate() {
        for (a, b) in p.ring.iter().zip(p.ring.iter().cycle().skip(1)).filter(|(a, b)| a.dist(**b) > 0.05) {
            let out_of = (*b - *a).normalized().perp() * -0.02;
            for t in (1..20).map(|k| f64::from(k) / 20.0) {
                let at = *a + (*b - *a) * t;
                for q in covering.iter().enumerate().filter(|(j, q)| *j != i && point_in_polygon(&q.ring, at + out_of)).map(|(_, q)| q) {
                    let ends = [p, q].iter().filter(|p| p.part == cadcraft_doc::arch::PlanePart::Skirt).count();
                    if ends != 1 && (z(p, at) - z(q, at)).abs() > 0.1 {
                        out.push(format!("a step of {:.2} m at {at:?}", (z(p, at) - z(q, at)).abs()));
                    }
                }
            }
        }
    }
    out
}

const L: [[f64; 2]; 6] = [[0.0, 0.0], [12.0, 0.0], [12.0, 6.0], [6.0, 6.0], [6.0, 11.0], [0.0, 11.0]];
const U: [[f64; 2]; 8] = [[0.0, 0.0], [15.0, 0.0], [15.0, 9.0], [10.0, 9.0], [10.0, 5.0], [5.0, 5.0], [5.0, 9.0], [0.0, 9.0]];
const T: [[f64; 2]; 8] = [[4.0, 0.0], [10.0, 0.0], [10.0, 5.0], [14.0, 5.0], [14.0, 10.0], [0.0, 10.0], [0.0, 5.0], [4.0, 5.0]];

/// The storey stands with its corner on the inner corner of the floor.
#[test]
fn a_storey_in_the_inner_corner_keeps_the_roof_round_it() {
    let floor = [[0.0, 0.0], [12.0, 0.0], [12.0, 6.0], [6.0, 6.0], [6.0, 12.0], [0.0, 12.0]];
    for style in ["hip", "gable", "gambrel"] {
        for overhang in [0.0, 0.4] {
            let mut s = stacked(&floor, &[&corners(2.0, 2.0, 6.0, 6.0)], 0.0, 12);
            go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": overhang}));
            let o = 0.1 + overhang;
            let want = (12.0 + 2.0 * o) * (6.0 + 2.0 * o) + (6.0 + 2.0 * o) * 6.0 - 4.2 * 4.2;
            assert!((area(&s) - want).abs() < 1e-3, "{style} {overhang}: {} of {want}", area(&s));
            assert_eq!(faults(&s), Vec::<String>::new(), "{style} {overhang}");
        }
    }
}

/// The corners of a house drawn at an angle are rounded, so walls in one line are a millimetre or two off it.
#[test]
fn a_turned_house_has_the_roof_of_the_straight_one() {
    let cases: [(&[[f64; 2]], [[f64; 2]; 4]); 6] = [
        (&L, corners(0.0, 0.0, 6.0, 6.0)),
        (&L, corners(0.0, 0.0, 12.0, 6.0)),
        (&U, corners(0.0, 5.0, 5.0, 9.0)),
        (&U, corners(0.0, 0.0, 15.0, 5.0)),
        (&T, corners(4.0, 0.0, 10.0, 5.0)),
        (&T, corners(0.0, 5.0, 14.0, 10.0)),
    ];
    for (n, (floor, storey)) in cases.iter().enumerate() {
        for style in ["hip", "gable"] {
            let roofed = |turn: f64, decimals: i32| {
                let mut s = stacked(floor, &[storey], turn, decimals);
                go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.4}));
                s
            };
            let want = area(&roofed(0.0, 12));
            for (turn, decimals) in (0..36).map(|i| 1.3 + 9.7 * f64::from(i)).flat_map(|turn| [(turn, 3), (turn, 4)]) {
                let s = roofed(turn, decimals);
                assert!((area(&s) - want).abs() < 0.05, "{n} {style} {turn}, {decimals} decimals: {} of {want}", area(&s));
                assert_eq!(faults(&s), Vec::<String>::new(), "{n} {style} {turn}, {decimals} decimals");
            }
        }
    }
}

/// Storeys of 3 m and more on whole metres of three floors.
#[test]
fn the_slopes_beside_a_storey_meet_wherever_it_stands() {
    let mut tried = 0;
    for (name, floor) in [("L", &L[..]), ("U", &U[..]), ("T", &T[..])] {
        let on_it = |c: &[[f64; 2]; 4]| {
            let ring: Vec<Vec2> = floor.iter().map(|p| Vec2::new(p[0], p[1])).collect();
            let cells = |from: f64, to: f64| (0..(to - from) as u32).map(move |i| from + 0.5 + f64::from(i));
            cells(c[0][0], c[1][0]).all(|x| cells(c[0][1], c[2][1]).all(|y| point_in_polygon(&ring, Vec2::new(x, y))))
        };
        let span = |most: u32| (0..=most).flat_map(move |a| (a + 3..=most).map(move |b| (f64::from(a), f64::from(b))));
        for ((x0, x1), (y0, y1)) in span(15).flat_map(|x| span(11).map(move |y| (x, y))).step_by(13) {
            let storey = corners(x0, y0, x1, y1);
            if !on_it(&storey) {
                continue;
            }
            for style in ["hip", "gable"] {
                let mut s = stacked(floor, &[&storey], 0.0, 12);
                go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.4}));
                assert_eq!(faults(&s), Vec::<String>::new(), "{name} {style} {storey:?}");
                tried += 1;
            }
        }
    }
    assert!(tried > 100, "{tried}");
}

/// Houses of all kinds of floors and storeys, at any angle, rounded or not, in every style: a floor that has a roof
/// without its storeys has a whole one beside them, also after a storey has moved.
#[test]
fn a_house_has_a_whole_roof_beside_any_storeys() {
    let mut state = 0u64;
    let mut random = |most: u32| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % u64::from(most)) as u32
    };
    let styles = ["hip", "gable", "gambrel", "mansard", "dutchGable", "halfHip", "shed", "flat", "arched", "curved"];
    let block = corners(0.0, 0.0, 14.0, 9.0);
    let mut roofed = 0;
    for n in 0..120 {
        let floor: &[[f64; 2]] = [&L[..], &U[..], &T[..], &block][random(4) as usize];
        let ring: Vec<Vec2> = floor.iter().map(|p| Vec2::new(p[0], p[1])).collect();
        let mut storeys: Vec<[[f64; 2]; 4]> = Vec::new();
        for _ in 0..40 {
            // In half metres, on the floor and clear of the others.
            let [x, y] = [28, 20].map(|most| f64::from(random(most)) / 2.0);
            let [w, d] = [2.0 + f64::from(random(14)) / 2.0, 2.0 + f64::from(random(10)) / 2.0];
            let places = (0..=20).flat_map(|i| (0..=20).map(move |j| (f64::from(i) / 20.0, f64::from(j) / 20.0)));
            let on_it = |(i, j): (f64, f64)| point_in_polygon(&ring, Vec2::new(x + 0.02 + (w - 0.04) * i, y + 0.02 + (d - 0.04) * j));
            let clear = |o: &[[f64; 2]; 4]| x > o[1][0] + 0.9 || x + w < o[0][0] - 0.9 || y > o[2][1] + 0.9 || y + d < o[0][1] - 0.9;
            if storeys.len() < 1 + (n % 2) && places.clone().all(on_it) && storeys.iter().all(clear) {
                storeys.push(corners(x, y, x + w, y + d));
            }
        }
        let (turn, decimals) = (if random(3) == 0 { 0.0 } else { f64::from(random(3600)) / 10.0 }, [3, 4, 12][random(3) as usize]);
        let style = styles[random(10) as usize];
        let roof = json!({"level": 0, "style": style, "overhang": f64::from(random(5)) * 0.2});
        if stacked(floor, &[], turn, decimals).execute("roofauto", &roof).is_err() {
            continue;
        }
        let rings: Vec<&[[f64; 2]]> = storeys.iter().map(|r| &r[..]).collect();
        let mut s = stacked(floor, &rings, turn, decimals);
        let what = format!("{n}: {floor:?} under {storeys:?}, turned {turn}, {decimals} decimals, {roof}");
        if s.execute("roofauto", &roof).is_err_and(|e| !e.to_string().contains("stands on all")) {
            panic!("{what} has none");
        }
        assert_eq!(faults(&s), Vec::<String>::new(), "{what}");
        let first: Vec<String> = (floor.len()..floor.len() + 4).map(|n| cadcraft_doc::arch_handle(cadcraft_doc::ArchId(n as u32)).hex()).collect();
        go(&mut s, "move", json!({"handles": first, "delta": [0.7, 0.0]}));
        if storeys.len() == 1 {
            assert_eq!(faults(&s), Vec::<String>::new(), "{what}, moved");
        }
        roofed += 1;
    }
    assert!(roofed > 80, "{roofed}");
}

/// The front and the sides of the storey stand out past the lower roof, whose ridge is higher than the back wall of it.
#[test]
fn a_storey_that_stands_out_on_three_sides_has_no_roof_in_its_rooms() {
    for back in [6.0, 7.0, 8.0] {
        let mut s = stacked(&corners(0.0, 0.0, 16.0, 14.0), &[&corners(-0.6, -0.6, 16.6, back)], 0.0, 12);
        go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "overhang": 0.4}));
        assert_eq!(faults(&s), Vec::<String>::new(), "{back}");
        assert!(area(&s) > 16.0 * (14.0 - back) && planes(&s).iter().flat_map(|p| &p.ring).all(|p| p.y > back), "{back}: {}", area(&s));
    }
}

/// Tell the four walls of the ground floor to be gables in the south and the north and eaves in the east and the west, so
/// that one slope rises from the east all the way to a storey in the west.
fn ridge_north(s: &mut Session) {
    for (wall, end) in [("w0", "gable"), ("w1", "hip"), ("w2", "gable"), ("w3", "hip")] {
        go(s, "wall.roof", json!({"id": wall, "roof": end}));
    }
}

/// The parts of the scene that close the roof of the ground floor over a storey: the least and the greatest height of
/// each over `x` in `at`.
fn upright(s: &Session, at: std::ops::Range<f32>) -> Vec<(f64, f64)> {
    let scene = cadcraft_arch3d::build(&s.doc().unwrap().arch);
    let here = |m: &&cadcraft_arch3d::mesh::Mesh| {
        m.object == cadcraft_doc::ArchId(0) && m.material.starts_with("wall-roof") && m.positions.iter().all(|p| at.contains(&p[0]))
    };
    let tall = |m: &cadcraft_arch3d::mesh::Mesh| {
        let z = m.positions.iter().map(|p| f64::from(p[2]));
        (z.clone().fold(f64::INFINITY, f64::min), z.fold(f64::NEG_INFINITY, f64::max))
    };
    scene.meshes.iter().filter(here).map(tall).collect()
}

#[test]
fn a_roof_in_two_slopes_or_round_is_closed_over_the_storey_too() {
    for style in ["gambrel", "mansard", "arched", "curved"] {
        let mut s = stacked(&corners(0.0, 0.0, 14.0, 10.0), &[&corners(0.0, 0.0, 6.0, 10.0)], 0.0, 12);
        if style != "mansard" {
            ridge_north(&mut s);
        }
        go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.4}));
        let top = (1..100).filter_map(|i| underside(&s, 6.1 + 1e-6, f64::from(i) / 10.0)).fold(0.0, f64::max);
        assert!(top > 5.8, "{style}: {top}");
        let walls = upright(&s, 6.0..6.3);
        assert!(!walls.is_empty() && walls.iter().all(|(lo, _)| (lo - 5.7).abs() < 1e-3), "{style}: {walls:?}");
        let high = walls.iter().map(|w| w.1).fold(0.0, f64::max);
        assert!((high - top).abs() < 0.05, "{style}: {high} of {top}");
    }
}

/// Where the roof does not end at a storey nothing closes it: not in the plane of its own gable beside a neighbour, and
/// not under its ridge over the wall of a room.
#[test]
fn only_a_roof_that_ends_at_a_storey_is_closed_there() {
    let mut s = ground(9.0, 0.6);
    ring(&mut s, [9.2, 0.0, 15.2, 8.0], "Upper", 2.7);
    go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "overhang": 0, "pitch": 10}));
    assert_eq!((covered(&s, 0)[0], upright(&s, -1.0..20.0)), (true, vec![]), "a neighbour");
    let mut s = ground(10.0, 3.0);
    ring(&mut s, [2.0, 1.5, 8.0, 3.9], "Upper", 1.0);
    go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "overhang": 0.4, "pitch": 12}));
    assert_eq!((covered(&s, 0), upright(&s, -1.0..20.0)), (WHOLE.to_vec(), vec![]), "a room");
}

/// Two storeys flush over one another: over their wall the roof is closed from the top of the upper one, or, when the
/// walls of the lower one end short of it, from there.
#[test]
fn the_higher_of_two_walls_in_line_closes_the_roof() {
    let mut s = ground(20.0, 3.0);
    ring(&mut s, [0.0, 0.0, 6.0, 8.0], "Upper", 2.7);
    go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "pitch": 18, "overhang": 0.4}));
    // One under each of the two slopes.
    let walls = upright(&s, 5.9..6.3);
    assert!(walls.len() == 2 && walls.iter().all(|(lo, _)| (lo - 5.7).abs() < 1e-3), "{walls:?}");
    go(&mut s, "level", json!({"name": "Top", "elevation": 6.0}));
    ring(&mut s, [0.0, 0.0, 6.0, 8.0], "Top", 1.0);
    go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "pitch": 18, "overhang": 0.4}));
    let walls = upright(&s, 5.9..6.3);
    assert!(walls.len() == 2 && walls.iter().all(|(lo, _)| (lo - 7.0).abs() < 1e-3), "{walls:?}");
    for wall in ["w4", "w5", "w6", "w7"] {
        go(&mut s, "wall.edit", json!({"id": wall, "height": 1.3}));
    }
    let walls = upright(&s, 5.9..6.3);
    assert!(walls.len() == 2 && walls.iter().all(|(lo, _)| (lo - 4.3).abs() < 1e-3), "{walls:?}");
}

/// Slopes that show their rafters show them through what stands under them as well.
#[test]
fn what_closes_a_framed_roof_is_not_solid() {
    let mut s = stacked(&corners(0.0, 0.0, 14.0, 10.0), &[&corners(0.0, 0.0, 6.0, 10.0)], 0.0, 12);
    ridge_north(&mut s);
    go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "overhang": 0.4, "pitch": 12}));
    assert_eq!(upright(&s, 6.0..6.3).len(), 1);
    go(&mut s, "framing", json!({"enabled": true, "walls": true, "roofs": true, "show": "house"}));
    assert_eq!(upright(&s, 6.0..6.3), vec![]);
}

/// The eave beside a storey over the inner corner goes on to the wall of the storey, with its board.
#[test]
fn an_eave_goes_on_to_the_storey_over_the_inner_corner() {
    let mut s = stacked(&L, &[&corners(2.0, 6.0, 6.0, 10.0)], 0.0, 12);
    go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.4}));
    let scene = cadcraft_arch3d::build(&s.doc().unwrap().arch);
    let boards = scene.meshes.iter().filter(|m| m.object == cadcraft_doc::ArchId(0) && m.material == "fascia").map(|m| m.bounds());
    let north: Vec<_> = boards.filter(|b| (b.max[1] - 6.5).abs() < 0.05 && b.max[1] - b.min[1] < 0.3).collect();
    let (west, east) = (north.iter().map(|b| b.min[0]).fold(f64::MAX, f64::min), north.iter().map(|b| b.max[0]).fold(f64::MIN, f64::max));
    assert!((west - 6.1).abs() < 0.05 && (east - 12.5).abs() < 0.05, "{west} to {east}");
}

/// `planes` to a hundredth of a millimetre as one number.
fn digest<'a>(planes: impl Iterator<Item = &'a cadcraft_doc::RoofPlane>) -> String {
    let mut text = String::new();
    let mut put = |v: f64| text.push_str(&format!("{} ", (v * 1e5).round() as i64));
    for p in planes {
        p.ring.iter().for_each(|q| [q.x, q.y].into_iter().for_each(&mut put));
        p.base_edge.iter().for_each(|v| put(*v));
        [p.slope, p.eave_z, p.overhang, p.thickness].into_iter().for_each(&mut put);
        p.profile.iter().flat_map(|f| &f.points).flatten().for_each(|v| put(*v));
        put(p.part as u8 as f64);
    }
    format!("{:016x}", text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)))
}

/// A roof over the walls alone that is sound is never touched for a storey: not when it is asked for, nor by any edit.
/// The houses have one to three storeys, huts, parapets and all styles, straight and turned; each line is one, with its
/// commands and after each the digests of the roofs that were sound when no roof ended at a storey.
#[test]
fn a_sound_roof_stays_as_the_walls_alone_make_it() {
    let mut checked = 0;
    for (n, line) in include_str!("../data/roofs_over_walls.jsonl").lines().enumerate() {
        let steps: Vec<(String, Value, std::collections::BTreeMap<u32, String>)> = serde_json::from_str(line).unwrap();
        let mut s = Session::new();
        for (k, (cmd, p, sound)) in steps.iter().enumerate() {
            go(&mut s, cmd, p.clone());
            let m = &s.doc().unwrap().arch;
            for (level, want) in sound {
                let planes = m.roofs.iter().filter(|r| r.level == *level).flat_map(|r| &r.planes);
                assert_eq!(&digest(planes), want, "house {n}, step {k}, {cmd} {p}, level {level}");
                checked += 1;
            }
        }
    }
    assert!(checked > 300, "{checked}");
}

/// A building of any size has its roof when it is the only one, and one beside a house when it is large enough.
#[test]
fn a_hut_has_a_roof() {
    let mut s = Session::new();
    go(&mut s, "new", json!({"metric": true}));
    ring(&mut s, [0.0, 0.0, 2.0, 1.5], "Level 1", 2.4);
    go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "overhang": 0.3}));
    assert!((area(&s) - 2.8 * 2.3).abs() < 1e-6, "{}", area(&s));
    let r = go(&mut s, "wall.edit", json!({"id": "w0", "thickness": 0.25}));
    assert!(r.get("roofsKept").is_none() && !planes(&s).is_empty(), "{r}");
}

/// A storey whose walls are not all there yet is in the way of the roof of its own building alone.
#[test]
fn an_unfinished_storey_leaves_the_other_buildings_their_roof() {
    let mut s = ground(10.0, 3.0);
    ring(&mut s, [20.0, 0.0, 26.0, 4.0], "Level 1", 2.7);
    go(&mut s, "wall", json!({"points": [[0, 0], [6, 0], [6, 8]], "thickness": 0.2, "exterior": true, "level": "Upper"}));
    let r = go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.0}));
    assert!(r["warnings"][0].as_str().is_some_and(|w| w.contains("outside walls of a higher storey")), "{r}");
    assert!(planes(&s).iter().any(|p| point_in_polygon(&p.ring, Vec2::new(23.0, 2.1))));
}

/// The end walls of a gable house stay gable ends beside a storey, wherever it stands and whichever end it leaves.
#[test]
fn the_ends_of_a_gable_roof_stay_gable_ends() {
    let mut tried = 0;
    for (x0, y0) in (0..5).flat_map(|i| (0..4).map(move |j| (2.5 * f64::from(i), 1.5 * f64::from(j)))) {
        for (w, d) in [(4.0, 4.5), (3.0, 3.0), (5.5, 6.0)] {
            if x0 + w > 14.0 || y0 + d > 9.0 {
                continue;
            }
            let mut s = stacked(&corners(0.0, 0.0, 14.0, 9.0), &[&corners(x0, y0, x0 + w, y0 + d)], 0.0, 12);
            let r = go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "overhang": 0.4}));
            let ends = [cadcraft_doc::ArchId(1), cadcraft_doc::ArchId(3)];
            let sloped = planes(&s).iter().any(|p| p.eave_wall.is_some_and(|w| ends.contains(&w)));
            assert!(!sloped || r["warnings"][0].as_str().is_some_and(|w| w.contains("gable ends")), "({x0}, {y0}) {w} by {d}: {r}");
            assert_eq!(faults(&s), Vec::<String>::new(), "({x0}, {y0}) {w} by {d}");
            tried += usize::from(!sloped);
        }
    }
    assert!(tried > 30, "{tried}");
}

/// A wall under the roof gets lower: where the roof of the house alone stays whole, that beside the storey does.
#[test]
fn the_roof_stays_whole_when_a_wall_gets_lower() {
    let floor = corners(0.0, 0.0, 12.0, 9.0);
    for style in ["gable", "hip", "halfHip"] {
        for storey in [corners(0.0, 0.0, 5.0, 5.0), corners(3.0, 3.0, 7.0, 7.0), corners(0.0, 0.0, 5.0, 9.0)] {
            for wall in ["w0", "w1", "w2", "w3"] {
                let lowered = |storeys: &[&[[f64; 2]]]| {
                    let mut s = stacked(&floor, storeys, 0.0, 12);
                    go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.4}));
                    go(&mut s, "wall.edit", json!({"id": wall, "height": 2.4}));
                    faults(&s)
                };
                if lowered(&[]).is_empty() {
                    assert_eq!(lowered(&[&storey]), Vec::<String>::new(), "{style} {storey:?} {wall}");
                }
            }
        }
    }
}

/// A flat roof stays flat round a storey in its middle and beside one at its edge, and keeps its parapet.
#[test]
fn a_parapet_goes_on_beside_a_storey() {
    use cadcraft_doc::arch::PlanePart;
    let roof = json!({"level": 0, "style": "flat", "overhang": 0.0, "parapetHeight": 0.5});
    let part = |s: &Session, part: PlanePart| planes(s).into_iter().filter(|p| p.part == part).collect::<Vec<_>>();
    let ground = |storey: Option<[[f64; 2]; 4]>| {
        let storey: Vec<&[[f64; 2]]> = storey.iter().map(|s| &s[..]).collect();
        let mut s = stacked(&corners(0.0, 0.0, 14.0, 11.0), &storey, 0.0, 12);
        go(&mut s, "roofauto", roof.clone());
        s
    };
    let alone = ground(None);
    let all = |s: &Session, p: PlanePart| part(s, p).iter().map(|p| p.projected_area).sum::<f64>();
    let s = ground(Some(corners(4.0, 3.0, 9.0, 8.0)));
    assert_eq!(part(&s, PlanePart::Parapet), part(&alone, PlanePart::Parapet));
    assert_eq!(part(&s, PlanePart::Cap), part(&alone, PlanePart::Cap));
    assert!((all(&alone, PlanePart::Deck) - all(&s, PlanePart::Deck) - 5.2 * 5.2).abs() < 1e-6, "{}", all(&s, PlanePart::Deck));
    // On a corner it takes the parapet there with it.
    let s = ground(Some(corners(0.0, 0.0, 6.0, 5.0)));
    let gone = all(&alone, PlanePart::Parapet) - all(&s, PlanePart::Parapet);
    assert!((gone - 0.2 * (6.2 + 5.0)).abs() < 1e-6, "{gone}");
    assert!(planes(&s).iter().all(|p| p.part != PlanePart::Slope));
    assert_eq!(faults(&s), Vec::<String>::new());
}

/// The walls under a shed roof reach it on a turned house too, whose corners are rounded.
#[test]
fn the_walls_of_a_turned_house_reach_its_shed_roof() {
    for (turn, decimals) in (0..18).map(|i| 3.7 + 19.3 * f64::from(i)).flat_map(|turn| [(turn, 3), (turn, 4), (turn, 12)]) {
        let mut s = stacked(&corners(0.0, 0.0, 12.0, 8.0), &[&corners(0.0, 0.0, 5.0, 8.0)], turn, decimals);
        go(&mut s, "roofauto", json!({"level": 0, "style": "shed", "overhang": 0.0}));
        let m = &s.doc().unwrap().arch;
        let low = m.roofs[0].planes[0].eave_wall.unwrap().0;
        let high = m.wall(cadcraft_doc::ArchId((low + 2) % 4)).unwrap();
        let top = cadcraft_arch::wall_top::roof_top_polyline(m, high, 0.0, 2.7).unwrap_or_default();
        let best = top.iter().map(|p| p.y).fold(0.0, f64::max);
        assert!((best - 2.7 - 8.1 * m.roofs[0].slope()).abs() < 0.1, "{turn}, {decimals} decimals: {top:?}");
    }
}

/// Where a corner of the storey leaves no room for the overhang, only the eaves next to it get less.
#[test]
fn the_eaves_away_from_a_storey_keep_their_overhang() {
    let mut told = 0;
    for step in 0..60 {
        let x = 3.0 + 0.03 * f64::from(step);
        let mut s = stacked(&U, &[&corners(x, 0.5, x + 4.0, 4.5)], 0.0, 12);
        let r = go(&mut s, "roofauto", json!({"level": 0, "overhang": 1.0}));
        let south = planes(&s).iter().flat_map(|p| p.ring.clone()).map(|p| p.y).fold(f64::INFINITY, f64::min);
        let less = r["warnings"][0].as_str().is_some_and(|w| w.contains("on all sides"));
        assert!((south + 1.1).abs() < 1e-6 || less, "{x}: {south} {r}");
        assert_eq!(faults(&s), Vec::<String>::new(), "{x}");
        told += usize::from(less);
    }
    assert!(told < 6, "{told}");
}

/// The upright wall over a storey is one face: its two halves show no line between them in an elevation.
#[test]
fn an_elevation_shows_no_diagonal_on_the_wall_over_the_storey() {
    for style in ["gable", "gambrel", "arched", "curved"] {
        let mut s = stacked(&corners(0.0, 0.0, 14.0, 10.0), &[&corners(0.0, 0.0, 6.0, 10.0)], 0.0, 12);
        ridge_north(&mut s);
        go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.4}));
        let scene = cadcraft_arch3d::build(&s.doc().unwrap().arch);
        let view = cadcraft_arch3d::hlr::OrthoView::elevation([1.0, 0.0]).unwrap();
        let lines = cadcraft_arch3d::hlr::visible_lines(&scene, &view);
        let askew = lines.iter().find(|l| (l.a[0] - l.b[0]).abs() > 1.0 && (l.a[1] - l.b[1]).abs() > 0.2);
        assert!(askew.is_none(), "{style}: {askew:?}");
    }
}

/// Where a storey stands across the middle of a turned house, both ends of the house have their roof.
#[test]
fn both_ends_of_a_house_beside_a_storey_have_a_roof() {
    let floor = [[512.3, -77.7], [506.86, -92.747], [514.383, -95.467], [519.823, -80.42]];
    let storey = [[511.62, -79.581], [509.58, -85.223], [517.103, -87.943], [519.143, -82.301]];
    for style in ["gable", "hip", "halfHip", "dutchGable", "curved"] {
        let mut s = stacked(&floor, &[&storey], 0.0, 12);
        go(&mut s, "level", json!({"name": "Top", "elevation": 6.0}));
        let top = [[511.62, -79.581], [510.6, -82.402], [518.123, -85.122], [519.143, -82.301]];
        go(&mut s, "wall", json!({"points": top, "closed": true, "thickness": 0.2, "exterior": true, "level": 2, "height": 2.7}));
        go(&mut s, "level.edit", json!({"level": "Level 1", "elevation": 1.0}));
        go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.0}));
        for at in [Vec2::new(515.5, -79.9), Vec2::new(511.5, -90.0)] {
            assert!(planes(&s).iter().any(|p| point_in_polygon(&p.ring, at)), "{style}: no roof over {at:?}");
        }
    }
}

/// What a style cannot do over a wall is refused, with nothing changed, whatever else stands loose on the level.
#[test]
fn a_loose_wall_elsewhere_lets_no_wrong_end_through() {
    for (style, wish) in [("mansard", json!({"roof": "dutchGable"})), ("mansard", json!({"overhang": 0.8})), ("gambrel", json!({"roof": "halfHip"}))]
    {
        let mut s = Session::new();
        go(&mut s, "new", json!({"metric": true}));
        ring(&mut s, [0.0, 0.0, 8.0, 6.0], "Level 1", 2.7);
        ring(&mut s, [5.0, 3.0, 12.0, 9.0], "Level 1", 2.7);
        go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.4}));
        let was = s.doc().unwrap().arch.clone();
        let mut p = wish.clone();
        p["id"] = json!("w0");
        assert!(s.execute("wall.roof", &p).is_err(), "{style} {wish}");
        assert_eq!(s.doc().unwrap().arch.roofs, was.roofs, "{style} {wish}");
        assert_eq!(s.doc().unwrap().arch.walls, was.walls, "{style} {wish}");
    }
}

/// So it is where a higher storey stands on the wall, or on all of the level.
#[test]
fn a_storey_lets_no_wrong_end_through() {
    let floor = corners(0.0, 0.0, 12.0, 9.0);
    for storey in [corners(0.0, 0.0, 12.0, 4.0), floor] {
        for wish in [json!({"id": "w0", "overhang": 0.8}), json!({"id": "w0", "roof": "dutchGable"})] {
            let mut s = stacked(&floor, &[], 0.0, 12);
            go(&mut s, "roofauto", json!({"level": 0, "style": "mansard", "overhang": 0.4}));
            go(&mut s, "wall", json!({"points": storey, "closed": true, "thickness": 0.2, "exterior": true, "level": 1}));
            let was = s.doc().unwrap().arch.clone();
            assert!(s.execute("wall.roof", &wish).is_err(), "{storey:?} {wish}");
            assert_eq!(s.doc().unwrap().arch.walls, was.walls, "{storey:?} {wish}");
            assert_eq!(s.doc().unwrap().arch.roofs, was.roofs, "{storey:?} {wish}");
        }
    }
}

/// No wall under a cut roof stands up over the top of that roof, not even as a spike at a step.
#[test]
fn a_wall_ends_under_the_roof_where_its_top_has_a_step() {
    let floor = [[0.0, 0.0], [-2.155, -15.016], [7.605, -16.417], [9.76, -1.401]];
    let storey = [[-1.139, -7.939], [-1.59, -11.076], [8.17, -12.477], [8.621, -9.34]];
    let mut s = stacked(&floor, &[&storey], 0.0, 12);
    go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "overhang": 0.4}));
    go(&mut s, "wall.edit", json!({"id": "w0", "height": 4.5}));
    let m = &s.doc().unwrap().arch;
    for id in 0..4 {
        let wall = m.wall(cadcraft_doc::ArchId(id)).unwrap();
        let top = cadcraft_arch::wall_top::roof_top_polyline(m, wall, 0.0, wall.height).unwrap_or_default();
        assert!(top.iter().all(|p| p.y < 7.1), "w{id}: {top:?}");
    }
}

/// A roof that a storey over all of its level took the place of comes back when that storey moves off, as it was.
#[test]
fn a_covered_roof_comes_back_when_the_storey_goes() {
    let start = || {
        let mut s = ground(10.0, 3.0);
        go(&mut s, "roofauto", json!({"level": 0, "style": "halfHip", "overhang": 0.3, "pitch": 9}));
        let was = s.doc().unwrap().arch.roofs.clone();
        let r = ring(&mut s, [0.0, 0.0, 10.0, 8.0], "Upper", 2.7);
        assert!(planes(&s).is_empty() && r["roofsRemoved"][0]["id"] == "r0", "{r}");
        (s, was)
    };
    let walls: Vec<String> = (4..8).map(|n| cadcraft_doc::arch_handle(cadcraft_doc::ArchId(n)).hex()).collect();
    let moves: [(&str, Value); 4] = [
        ("move", json!({"handles": walls, "delta": [30.0, 0.0]})),
        ("level.edit", json!({"level": "Upper", "elevation": 12.0})),
        ("level.delete", json!({"level": "Upper"})),
        ("erase", json!({"handles": walls})),
    ];
    for (cmd, p) in moves {
        let (mut s, was) = start();
        let r = go(&mut s, cmd, p);
        assert_eq!(s.doc().unwrap().arch.roofs, was, "{cmd}: {r}");
        assert_eq!(r["roofsRestored"][0]["id"], "r0", "{cmd}: {r}");
        assert!(s.doc().unwrap().arch.covered_roofs.is_empty());
        go(&mut s, "undo", json!({}));
        assert!(planes(&s).is_empty(), "{cmd}");
    }
    // A roof asked for in the meantime takes its place.
    let (mut s, _) = start();
    go(&mut s, "level.edit", json!({"level": "Upper", "elevation": 12.0}));
    go(&mut s, "roofauto", json!({"level": 0, "style": "hip"}));
    assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
}

/// A house whose outside walls stand open keeps its roof when it is moved or mirrored, and the roof goes along.
#[test]
fn a_house_with_an_open_wall_keeps_its_roof_when_it_moves() {
    let house: Vec<String> = [0, 2, 3].map(|n| cadcraft_doc::arch_handle(cadcraft_doc::ArchId(n)).hex()).to_vec();
    let moves = [
        ("move", json!({"handles": house, "delta": [30.0, 0.0]}), 35.0),
        ("mirror", json!({"handles": house, "p1": [-5, 0], "p2": [-5, 1], "erase": true}), -15.0),
    ];
    for (cmd, p, x) in moves {
        let mut s = ground(10.0, 3.0);
        go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.4}));
        let was = area(&s);
        go(&mut s, "wall.delete", json!({"id": "w1"}));
        let r = go(&mut s, cmd, p);
        assert!((area(&s) - was).abs() < 1e-6, "{cmd}: {r}");
        assert!(planes(&s).iter().any(|p| point_in_polygon(&p.ring, Vec2::new(x, 4.1))), "{cmd}: {:?}", planes(&s));
    }
}

/// A roof whose own walls are open stays as it was, and the reply says so.
#[test]
fn a_roof_over_open_walls_is_named_in_the_reply() {
    let mut s = house();
    go(&mut s, "roofauto", json!({"level": 0}));
    let was = planes(&s);
    let kept = |r: &Value| (r["roofsKept"][0]["id"].clone(), r["roofsKept"][0]["why"].as_str().unwrap_or_default().contains("walls under it"));
    let named = (json!("r0"), true);
    assert_eq!(kept(&go(&mut s, "wall.delete", json!({"id": "w1"}))), named);
    assert_eq!(kept(&go(&mut s, "wall.edit", json!({"id": "w0", "height": 3.0}))), named);
    assert_eq!(kept(&go(&mut s, "level.edit", json!({"level": "Upper", "elevation": 3.3}))), named);
    assert_eq!(kept(&go(&mut s, "level.delete", json!({"level": "Upper"}))), named);
    assert_eq!(planes(&s), was);
}

/// A roof that cannot be as asked beside the storey says what it gave up; the ends of the slopes beside this one do not
/// meet, and on the open side of a storey in the middle one slope goes round it in two halves.
#[test]
fn a_roof_that_had_to_give_something_up_says_so() {
    let mut s = stacked(&L, &[&corners(2.0, 6.0, 6.0, 10.0)], 0.0, 12);
    let r = go(&mut s, "roofauto", json!({"level": 0, "overhang": 0.4}));
    assert!(r["warnings"][0].as_str().is_some_and(|w| w.contains("cut off at the higher storey")), "{r}");
    let r = go(&mut s, "wall.edit", json!({"id": "w0", "height": 2.8}));
    assert!(r["roofsFitted"][0]["why"].as_str().is_some_and(|w| w.contains("cut off at the higher storey")), "{r}");
    // One that stays the same is not named again.
    let r = go(&mut s, "wall", json!({"points": [[20, 0], [24, 0]], "thickness": 0.2, "exterior": true, "level": 0}));
    assert!(r.get("roofsFitted").is_none(), "{r}");
    let mut s = stacked(&corners(0.0, 0.0, 12.0, 9.0), &[&corners(4.0, 3.0, 8.0, 6.0)], 0.0, 12);
    for style in ["shed", "flat"] {
        let r = go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": 0.4}));
        assert!(r["warnings"][0].as_str().is_some_and(|w| w.contains("cut off at the higher storey")), "{style}: {r}");
        assert_eq!((planes(&s).len(), faults(&s)), (2, vec![]), "{style}");
        assert!((area(&s) - 13.0 * 10.0 + 4.2 * 3.2).abs() < 1e-6, "{style}: {}", area(&s));
    }
}

/// A corner of the storey within the overhang leaves no room for all of it: the eaves of that part reach less far.
#[test]
fn an_eave_that_has_no_room_for_its_overhang_gets_less() {
    let u = json!([[0, 0], [15, 0], [15, 9], [10.5, 9], [10.5, 5], [4.5, 5], [4.5, 9], [0, 9]]);
    let cut = json!([[0, 0], [12, 0], [12, 5], [8, 9], [0, 9]]);
    let own = [15.2 * 9.2 - 5.8 * 4.0, 12.2 * 9.2 - 8.24];
    for (ground, storey, style, overhang, own) in [(u, [5.0, 4.0, 11.0, 9.0], "gable", 0.3, own[0]), (cut, [2.0, 3.0, 11.0, 6.0], "hip", 0.5, own[1])]
    {
        let mut s = Session::new();
        go(&mut s, "new", json!({"metric": true}));
        go(&mut s, "wall", json!({"points": ground, "closed": true, "thickness": 0.2, "exterior": true}));
        go(&mut s, "level", json!({"name": "Upper", "elevation": 3.0}));
        go(&mut s, "roofauto", json!({"level": 0, "style": style, "overhang": overhang}));
        let r = ring(&mut s, storey, "Upper", 2.7);
        let [x0, y0, x1, y1] = storey;
        let least = own - (x1 - x0 + 0.2) * (y1 - y0 + 0.2);
        assert!(area(&s) > least, "{style}: {} of {least} m²: {r}", area(&s));
        let inside = planes(&s).iter().flat_map(|p| p.ring.clone()).any(|p| p.x > x0 && p.x < x1 && p.y > y0 && p.y < y1);
        assert!(!inside, "{style}: {:?}", planes(&s));
        let west = planes(&s).iter().flat_map(|p| p.ring.clone()).map(|p| p.x).fold(f64::INFINITY, f64::min);
        assert!((-1e-9..overhang).contains(&(-0.1 - west)), "{style}: {west}");
        assert_eq!(faults(&s), Vec::<String>::new(), "{style}");
    }
}

/// The roof of a deep wing is higher than the storey it ends at: an upright wall closes it there.
#[test]
fn a_roof_above_the_storey_it_ends_at_is_closed_there() {
    let up_at = |pitch: f64| {
        let mut s = Session::new();
        go(&mut s, "new", json!({"metric": true}));
        ring(&mut s, [0.0, 0.0, 14.0, 10.0], "0", 2.7);
        go(&mut s, "level", json!({"name": "Upper", "elevation": 3.0}));
        ring(&mut s, [0.0, 0.0, 6.0, 10.0], "Upper", 2.7);
        ridge_north(&mut s);
        go(&mut s, "roofauto", json!({"level": 0, "style": "gable", "overhang": 0.4, "pitch": pitch}));
        let edge = underside(&s, 6.1 + 1e-6, 5.0).unwrap();
        let scene = cadcraft_arch3d::build(&s.doc().unwrap().arch);
        let on_the_line = |m: &&cadcraft_arch3d::mesh::Mesh| {
            m.object == cadcraft_doc::ArchId(0) && m.material.starts_with("wall-roof") && m.positions.iter().all(|p| (6.0..6.3).contains(&p[0]))
        };
        let tall = |m: &cadcraft_arch3d::mesh::Mesh| {
            let z = m.positions.iter().map(|p| f64::from(p[2]));
            (z.clone().fold(f64::INFINITY, f64::min), z.fold(f64::NEG_INFINITY, f64::max))
        };
        (edge, scene.meshes.iter().filter(on_the_line).map(tall).collect::<Vec<_>>())
    };
    for pitch in [6.0, 12.0] {
        let (edge, walls) = up_at(pitch);
        assert!(edge > 5.8, "{pitch}: {edge}");
        assert!(walls.iter().any(|(lo, hi)| (lo - 5.7).abs() < 1e-3 && (hi - edge).abs() < 1e-3), "{pitch}: {edge}, {walls:?}");
    }
    let (edge, walls) = up_at(3.0);
    assert!(edge < 5.7 && walls.is_empty(), "{edge}, {walls:?}");
}

/// Two slopes drawn by hand that do not meet at the ridge: the gable wall runs straight on under the gap.
#[test]
fn a_gable_wall_runs_on_under_a_gap_between_two_slopes() {
    let top = |upper: bool| {
        let mut s = ground(10.0, 3.0);
        for (y0, y1) in [(-0.1, 3.85), (8.1, 4.15)] {
            let points = [[-0.1, y0], [10.1, y0], [10.1, y1], [-0.1, y1]];
            go(
                &mut s,
                "roofplane",
                json!({"polygon": points, "baseEdge": [points[0][0], points[0][1], points[1][0], points[1][1]], "pitch": 6, "level": 0}),
            );
        }
        if upper {
            go(
                &mut s,
                "wall",
                json!({"points": [[-2, 3.7], [12, 3.7], [12, 4.3], [-2, 4.3]], "closed": true, "thickness": 0.1, "exterior": true, "level": "Upper"}),
            );
        }
        let m = &s.doc().unwrap().arch;
        let wall = m.wall(cadcraft_doc::ArchId(1)).unwrap();
        cadcraft_arch::wall_top::roof_top_polyline(m, wall, 0.0, 2.7).unwrap()
    };
    let at_the_ridge = |top: &[Vec2]| top.iter().filter(|p| p.x > 3.5 && p.x < 4.5).map(|p| p.y).fold(f64::INFINITY, f64::min);
    let line = top(false);
    assert!(at_the_ridge(&line) > 4.4, "{line:?}");
    // Under a storey that stands in the gap it does not.
    let line = top(true);
    assert!((at_the_ridge(&line) - 2.7).abs() < 1e-9, "{line:?}");
}

/// Every command that changes walls names the roofs that stayed as they were and those that went.
#[test]
fn the_replies_of_all_wall_commands_name_the_roofs_that_did_not_follow() {
    let mut s = ground(10.0, 3.0);
    go(&mut s, "roofauto", json!({"level": 0}));
    ring(&mut s, [20.0, 0.0, 30.0, 8.0], "Upper", 2.7);
    let ring_of = |from: u32| (from..from + 4).map(|n| cadcraft_doc::arch_handle(cadcraft_doc::ArchId(n)).hex()).collect::<Vec<_>>();
    let gone = |r: &Value| r["roofsRemoved"][0]["id"].as_str() == Some("r0");
    let kept = |r: &Value| r["roofsKept"][0]["id"].as_str() == Some("r0");
    let r = go(&mut s, "copy", json!({"handles": ring_of(4), "delta": [-20.0, 0.0]}));
    assert!(gone(&r) && r["handles"].as_array().is_some_and(|h| h.len() == 4), "{r}");
    go(&mut s, "undo", json!({}));
    let r = go(&mut s, "move", json!({"handles": ring_of(4), "delta": [-20.0, 0.0]}));
    assert!(gone(&r) && planes(&s).is_empty(), "{r}");
    let mut s = house();
    go(&mut s, "roofauto", json!({"level": 0}));
    let one = |n: u32| json!([cadcraft_doc::arch_handle(cadcraft_doc::ArchId(n)).hex()]);
    let r = go(&mut s, "move", json!({"handles": one(5), "delta": [1.0, 0.0]}));
    assert!(kept(&r), "{r}");
    go(&mut s, "undo", json!({}));
    let r = go(&mut s, "wall.edit", json!({"id": "w5", "exterior": false}));
    assert!(kept(&r), "{r}");
    go(&mut s, "undo", json!({}));
    let r = go(&mut s, "erase", json!({"handles": one(5)}));
    assert!(kept(&r), "{r}");
    // Nothing is said of what an earlier command did.
    let r = go(&mut s, "wall", json!({"points": [[6, 0], [6, 8]], "thickness": 0.2, "exterior": true, "level": "Upper"}));
    assert!(r.get("roofsKept").is_none(), "{r}");
}

/// A roof made again keeps its id, so that no other has the same.
#[test]
fn a_roof_made_again_keeps_its_id() {
    let mut s = house();
    for level in [0, 1, 1, 0] {
        go(&mut s, "roofauto", json!({"level": level, "overhang": 0.2}));
    }
    let ids: Vec<(u32, u32)> = s.doc().unwrap().arch.roofs.iter().map(|r| (r.level, r.id.0)).collect();
    assert_eq!(ids, [(0, 0), (1, 1)]);
    go(&mut s, "roof.delete", json!({"id": "r1"}));
    assert_eq!(s.doc().unwrap().arch.roofs.iter().map(|r| r.level).collect::<Vec<_>>(), [0]);
}
