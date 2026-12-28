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
