#![allow(clippy::unwrap_used)]

use super::*;
use cadcraft_doc::arch::Wall;

/// Finish 0.1, studs 0.14, drywall 0.02, together 0.26.
fn layers() -> Value {
    json!([
        {"material": "brick", "thickness": 0.1, "function": "finish"},
        {"material": "wood", "thickness": 0.14, "function": "structure"},
        {"material": "drywall", "thickness": 0.02, "function": "board"},
    ])
}

fn go(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e:?}"))
}

/// What the refusal of the command says; it must leave the drawing as it was, with no step to take back.
fn no(s: &mut Session, cmd: &str, p: Value) -> String {
    let before = s.doc().unwrap().arch.clone();
    let e = s.execute(cmd, &p).expect_err(&format!("{cmd} {p} should be refused")).to_string();
    assert!(before == s.doc().unwrap().arch, "{cmd} {p} is refused and still changed the drawing");
    e
}

fn arch(s: &Session) -> ArchModel {
    s.doc().unwrap().arch.clone()
}

/// A house of 6 by 4 m, counter-clockwise, its four walls of the type `Mine`.
fn house(reference: &str) -> Session {
    let mut s = Session::new();
    go(&mut s, "walltype", json!({"name": "Mine", "layers": layers(), "reference": reference}));
    go(&mut s, "wall", json!({"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "type": "Mine", "exterior": true, "height": 2.4}));
    s
}

fn thicker() -> Value {
    let mut l = layers();
    l[0]["thickness"] = json!(0.2);
    l
}

fn ends(m: &ArchModel) -> Vec<[f64; 4]> {
    m.walls.iter().map(|w| [w.start.x, w.start.y, w.end.x, w.end.y]).collect()
}

fn close(a: &[[f64; 4]], b: &[[f64; 4]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.iter().zip(b).all(|(p, q)| (p - q).abs() < 1e-9))
}

#[test]
fn the_side_that_stays_stays_and_one_step_takes_it_back() {
    // 0.1 m more: the lines move by half of it, away from the side that stays.
    for (reference, d) in [("outside", 0.05), ("inside", -0.05), ("center", 0.0)] {
        let mut s = house(reference);
        let before = arch(&s);
        let r = go(&mut s, "walltype.edit", json!({"name": "Mine", "layers": thicker()}));
        assert_eq!((r["walls"].as_array().unwrap().len(), r["grownBothWays"].as_array().unwrap().len()), (4, 0), "{reference}: {r}");
        let after = arch(&s);
        assert!(after.walls.iter().all(|w| (w.thickness - 0.36).abs() < 1e-9), "{reference}");
        let want = [[d, d, 6.0 - d, d], [6.0 - d, d, 6.0 - d, 4.0 - d], [6.0 - d, 4.0 - d, d, 4.0 - d], [d, 4.0 - d, d, d]];
        assert!(close(&ends(&after), &want), "{reference}: {:?}", ends(&after));
        go(&mut s, "undo", json!({}));
        assert!(arch(&s) == before, "{reference}: undo");
        go(&mut s, "redo", json!({}));
        assert!(arch(&s) == after, "{reference}: redo");
    }
}

#[test]
fn curved_walls_and_walls_split_in_height_follow_too() {
    let mut s = Session::new();
    go(&mut s, "walltype", json!({"name": "Mine", "layers": layers(), "reference": "inside"}));
    go(&mut s, "walltype", json!({"name": "Low", "layers": [{"material": "concrete", "thickness": 0.3, "function": "structure"}]}));
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "arc": {"through": [2.0, -1.0]}, "type": "Mine", "height": 2.4}));
    go(&mut s, "wall", json!({"points": [[0, 6], [4, 6]], "type": "Mine", "height": 2.4}));
    go(&mut s, "walltype.edit", json!({"name": "Mine", "below": {"type": "Low", "height": 0.5}}));
    let m = arch(&s);
    for w in &m.walls {
        let split = w.split.as_ref().unwrap();
        assert!((w.thickness - 0.3).abs() < 1e-9 && (split.upper_thickness - 0.26).abs() < 1e-9 && split.upper == "Mine", "{}", w.id);
        assert_eq!(m.layered_parts(w).len(), 2);
    }
    assert!(m.walls[0].curve.is_some());
    go(&mut s, "walltype.edit", json!({"name": "Mine", "below": null}));
    assert!(arch(&s).walls.iter().all(|w| w.split.is_none() && (w.thickness - 0.26).abs() < 1e-9));
}

#[test]
fn a_wall_of_a_type_takes_no_thickness_of_its_own() {
    let mut s = house("outside");
    for (cmd, p) in
        [("wall", json!({"points": [[0, 8], [4, 8]], "type": "Mine", "thickness": 0.3})), ("wall.edit", json!({"id": "w0", "thickness": 0.3}))]
    {
        let e = no(&mut s, cmd, p);
        assert!(e.contains("Mine") && e.contains("0.26"), "{e}");
    }
    // The same thickness says nothing else, and another type sets it free.
    go(&mut s, "wall.edit", json!({"id": "w0", "thickness": 0.26}));
    go(&mut s, "wall.edit", json!({"id": "w0", "type": "Interior", "thickness": 0.12}));
    assert!((arch(&s).walls[0].thickness - 0.12).abs() < 1e-9);
}

#[test]
fn a_type_the_program_has_rules_once_it_is_changed() {
    let mut s = Session::new();
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "type": "Interior", "thickness": 0.2}));
    assert!((arch(&s).walls[0].thickness - 0.2).abs() < 1e-9);
    let r = go(&mut s, "walltype.edit", json!({"name": "interior", "studSpacing": 0.6}));
    assert_eq!(r["type"]["name"], "Interior");
    assert_eq!((r["walls"][0]["id"].as_str(), r["walls"][0]["was"].as_f64()), (Some("w0"), Some(0.2)), "{r}");
    assert!((arch(&s).walls[0].thickness - 0.1).abs() < 1e-9);
}

#[test]
fn a_new_name_goes_everywhere() {
    let mut s = house("outside");
    go(&mut s, "walltype", json!({"name": "Over", "layers": layers(), "below": {"type": "mine", "height": 0.5}}));
    go(&mut s, "wall.edit", json!({"id": "w1", "type": "Exterior", "thickness": 0.3}));
    go(&mut s, "wall.split", json!({"id": "w1", "height": 1.0, "upper": "Mine", "lowerThickness": 0.3}));
    go(&mut s, "walltype.use", json!({"name": "Mine"}));
    go(&mut s, "walltype.edit", json!({"name": "Mine", "newName": "Yours"}));
    let m = arch(&s);
    assert!(m.wall_type("Mine").is_none() && m.walls.iter().filter(|w| w.wall_type == "Yours").count() == 3);
    assert_eq!(m.wall_type("Over").unwrap().below.as_ref().unwrap().wall_type, "Yours");
    assert_eq!(m.walls[1].split.as_ref().map(|s| s.upper.as_str()), Some("Yours"));
    assert_eq!(drawn_type(&m).as_deref(), Some("Yours"));
}

#[test]
fn what_makes_no_sense_is_refused_and_changes_nothing() {
    let mut s = house("outside");
    go(&mut s, "walltype", json!({"name": "Over", "layers": layers(), "below": {"type": "Mine", "height": 0.5}}));
    let with = |k: &str, v: Value| {
        let mut p = json!({"name": "New", "layers": layers()});
        p[k] = v;
        p
    };
    let layer = |k: &str, v: Value| {
        let mut l = layers();
        l[1][k] = v;
        with("layers", l)
    };
    for (cmd, p, says) in [
        ("walltype", json!({}), "`name`"),
        ("walltype", json!({"name": "New"}), "`layers`"),
        ("walltype", with("layers", json!("brick")), "`layers`"),
        ("walltype", with("layers", json!([])), "at least one layer"),
        ("walltype", with("layers", json!([7])), "layer 1"),
        ("walltype", with("name", json!("MINE")), "already"),
        ("walltype", with("name", json!("Glass")), "Glass"),
        ("walltype", with("mainLayer", json!(4)), "`mainLayer`"),
        ("walltype", with("mainLayer", json!(-1)), "`mainLayer`"),
        ("walltype", with("mainLayer", json!(1.5)), "`mainLayer`"),
        ("walltype", with("dimensionTo", json!("stud")), "`dimensionTo`"),
        ("walltype", with("reference", json!("left")), "`reference`"),
        ("walltype", with("studSize", json!("9x99x9")), "`studSize`"),
        ("walltype", with("studSpacing", json!(0)), "`studSpacing`"),
        ("walltype", with("below", json!("Mine")), "`below`"),
        ("walltype", with("below", json!({"type": "Over", "height": 0.5})), "Over"),
        ("walltype", with("thick", json!(0.3)), "thick"),
        ("walltype", layer("thickness", json!(1e300)), "layer 2"),
        ("walltype", layer("thickness", json!("0.1")), "layer 2"),
        ("walltype", layer("function", json!("stud")), "layer 2"),
        ("walltype", layer("material", json!("")), "layer 2"),
        ("walltype", layer("name", json!("a\nb")), "can't be shown"),
        ("walltype", layer("fill", json!("NOPE")), "layer 2"),
        ("walltype", layer("material", json!("item:material:no-such")), "no-such"),
        ("walltype.edit", json!({"name": "Mine"}), "give what to change"),
        ("walltype.edit", json!({"name": "No such", "studSpacing": 0.6}), "No such"),
        ("walltype.edit", json!({"name": "Glass", "studSpacing": 0.6}), "Glass"),
        ("walltype.edit", json!({"name": "Interior", "newName": "Mein"}), "keeps its name"),
        ("walltype.edit", json!({"name": "Mine", "newName": "Over"}), "already"),
        ("walltype.edit", json!({"name": "Mine", "layers": [{"material": "a", "thickness": 0.1, "function": "structure"}]}), "Over"),
        ("wall.split", json!({"id": "w0", "height": 1.0, "upper": "mine"}), "from bottom to top"),
        ("walltype.delete", json!({"name": "Mine"}), "w0, w1, w2, w3"),
        ("walltype.delete", json!({"name": "Interior"}), "Interior"),
        ("walltype.use", json!({"name": "Glass"}), "Glass"),
        ("walltype.use", json!({}), "`name`"),
        ("walltype.add", json!({"item": "material:stone-granite"}), "not a wall type"),
    ] {
        let e = no(&mut s, cmd, p.clone());
        assert!(e.contains(says), "{cmd} {p}: `{e}` should say `{says}`");
    }
}

#[test]
fn a_type_below_another_stays_until_it_is_taken_off() {
    let mut s = Session::new();
    go(&mut s, "walltype", json!({"name": "Low", "layers": layers()}));
    go(&mut s, "walltype", json!({"name": "Over", "layers": layers(), "below": {"type": "Low", "height": 0.5}}));
    assert!(no(&mut s, "walltype.delete", json!({"name": "Low"})).contains("Over"));
    go(&mut s, "walltype.edit", json!({"name": "Over", "below": null}));
    go(&mut s, "walltype.use", json!({"name": "Low"}));
    assert_eq!(go(&mut s, "walltype.delete", json!({"name": "low"}))["deleted"], "Low");
    assert!(drawn_type(&arch(&s)).is_none());
}

#[test]
fn a_material_of_the_library_comes_along_with_its_layer() {
    let mut s = Session::new();
    let mut l = layers();
    l[0]["material"] = json!("item:material:stone-granite");
    let r = go(&mut s, "walltype", json!({"name": "Stone", "layers": l}));
    let m = arch(&s);
    assert!(m.materials.contains_key("material:stone-granite"), "{:?}", m.materials.keys());
    assert_eq!(r["type"]["layers"][0]["material"], "item:material:stone-granite");
    assert!(!r["type"]["layers"][0]["name"].as_str().unwrap().is_empty());
    go(&mut s, "undo", json!({}));
    assert!(arch(&s).materials.is_empty());
}

#[test]
fn copies_and_mirrored_walls_keep_their_layers_outside_out() {
    let mut s = house("outside");
    let handles = |m: &ArchModel| m.walls.iter().filter_map(|w| cadcraft_doc::arch::object_handle("wall", w.id)).map(|h| h.0).collect::<Vec<_>>();
    let all = handles(&arch(&s));
    go(&mut s, "copy", json!({"handles": all, "from": [0, 0], "to": [20, 0]}));
    go(&mut s, "mirror", json!({"handles": all, "p1": [-2, 0], "p2": [-2, 1]}));
    let m = arch(&s);
    assert_eq!(m.walls.len(), 12);
    let rows = cadcraft_arch::wall_layers::wall_layers(&m, false);
    assert_eq!(rows.len(), 12);
    for row in rows {
        // The brick is on the face that is away from the middle of its house.
        let w = m.wall(row.wall).unwrap();
        let of = |w: &Wall| {
            if w.start.x > 10.0 {
                23.0
            } else if w.start.x.min(w.end.x) < -1.0 {
                -7.0
            } else {
                3.0
            }
        };
        let middle = cadcraft_geom::Vec2::new(of(w), 2.0);
        let far = |i: usize| row.rings(i).iter().flatten().map(|p| (*p - middle).x.abs().max((*p - middle).y.abs() + 1.0)).fold(0.0, f64::max);
        assert!(far(0) > far(1) && far(1) > far(2), "{}: {} {} {}", w.id, far(0), far(1), far(2));
    }
}

#[test]
fn outlets_and_doors_keep_their_places() {
    let mut s = house("outside");
    go(&mut s, "wall", json!({"points": [[3, 0], [3, 4]], "type": "Interior", "height": 2.4}));
    for (wall, offset) in [("w0", 1.5), ("w4", 1.0)] {
        go(&mut s, "outlet", json!({"kind": "duplex", "wall": wall, "offset": offset, "side": "left"}));
    }
    go(&mut s, "door", json!({"wall": "w0", "offset": 4.0, "width": 0.9, "height": 2.05}));
    let at = |m: &ArchModel| -> Vec<(f64, f64)> {
        let on = |id: ArchId, u: f64| m.wall(id).map(|w| w.start + (w.end - w.start).normalized() * u).unwrap();
        let along = |id: ArchId, u: f64| (on(id, u).x, on(id, u).y);
        // Along the south wall x says where, along the partition y.
        vec![
            along(m.electrical[0].wall, m.electrical[0].offset),
            along(m.electrical[1].wall, m.electrical[1].offset),
            along(m.openings[0].host, m.openings[0].offset),
        ]
    };
    let was = at(&arch(&s));
    go(&mut s, "walltype.edit", json!({"name": "Mine", "layers": thicker()}));
    let now = at(&arch(&s));
    assert!((was[0].0 - now[0].0).abs() < 1e-9 && (was[1].1 - now[1].1).abs() < 1e-9 && (was[2].0 - now[2].0).abs() < 1e-9, "{was:?} {now:?}");
}

#[test]
fn studs_do_not_go_down_through_a_wall_of_another_kind() {
    let mut s = Session::new();
    go(&mut s, "walltype", json!({"name": "Footing", "layers": [{"material": "concrete", "thickness": 0.3, "function": "structure"}]}));
    go(&mut s, "walltype", json!({"name": "Thick", "layers": [{"material": "wood", "thickness": 0.3, "function": "structure"}]}));
    let framed = |s: &mut Session, below: Value| {
        go(s, "walltype.edit", json!({"name": "Mine", "below": below}));
        go(s, "framing", json!({}))["notFramed"].clone()
    };
    go(&mut s, "walltype", json!({"name": "Mine", "layers": layers()}));
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "type": "Mine", "exterior": true, "height": 2.4}));
    assert_eq!(framed(&mut s, Value::Null), json!([]));
    assert_eq!(framed(&mut s, json!({"type": "Footing", "height": 0.8})), json!([{"id": "w0", "reason": "concrete"}]));
    assert_eq!(framed(&mut s, json!({"type": "Thick", "height": 0.8})), json!([]));
    // Studs that are not where those over them stand.
    let brick =
        json!([{"material": "brick", "thickness": 0.2, "function": "finish"}, {"material": "wood", "thickness": 0.1, "function": "structure"}]);
    go(&mut s, "walltype", json!({"name": "Faced", "layers": brick}));
    assert_eq!(framed(&mut s, json!({"type": "Faced", "height": 0.8})), json!([{"id": "w0", "reason": "below"}]));
}

#[test]
fn a_locked_layer_keeps_its_walls() {
    let mut s = house("outside");
    go(&mut s, "walltype", json!({"name": "Spare", "layers": layers()}));
    go(&mut s, "layer.set", json!({"name": "A-WALL", "locked": true}));
    let e = no(&mut s, "walltype.edit", json!({"name": "Mine", "layers": thicker()}));
    assert!(e.contains("locked"), "{e}");
    go(&mut s, "walltype.edit", json!({"name": "Spare", "layers": thicker()}));
}

#[test]
fn a_saved_drawing_opens_with_its_types() {
    let mut s = house("inside");
    go(&mut s, "walltype", json!({"name": "Over", "layers": thicker(), "mainLayer": 1, "dimensionTo": "mainLayer", "studSize": "2x6"}));
    // What a file holds of the house (check 03 saves and opens a whole drawing).
    let text = serde_json::to_string(&arch(&s)).unwrap();
    let mut back: ArchModel = serde_json::from_str(&text).unwrap();
    assert!(back.validate().is_empty());
    assert_eq!((&back.types, &back.walls), (&arch(&s).types, &arch(&s).walls));
}

/// Layers of one material, that of the wall itself.
fn solid(material: &str) -> Value {
    json!([{"material": material, "thickness": 0.3, "function": "structure"}])
}

#[test]
fn room_dividers_and_retaining_walls_take_no_type() {
    let mut s = house("center");
    for flag in ["divider", "retaining"] {
        let said = no(&mut s, "wall", json!({"points": [[0, 9], [4, 9]], "type": "Mine", flag: true}));
        assert!(said.contains(flag) && said.contains("Mine"), "{said}");
        go(&mut s, "wall", json!({"points": [[0, 9], [4, 9]], flag: true, "thickness": 0.2}));
        let id = wall_label(arch(&s).walls.last().unwrap().id);
        assert!(no(&mut s, "wall.edit", json!({"id": id, "type": "Mine"})).contains(flag));
    }
}

#[test]
fn walls_of_brick_and_stone_have_no_studs() {
    for (material, studs) in [("brick", false), ("Fieldstone", true), ("stone", false), ("CMU block", false), ("concrete", false), ("wood", true)] {
        let mut s = Session::new();
        go(&mut s, "walltype", json!({"name": "Mine", "layers": solid(material)}));
        go(&mut s, "wall", json!({"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "type": "Mine", "exterior": true, "height": 2.4}));
        let m = arch(&s);
        assert_eq!(cadcraft_arch::frame::unframed(&m, &m.walls[0]).is_none(), studs, "{material}");
        // A type that says what studs it has is built of them.
        go(&mut s, "walltype.edit", json!({"name": "Mine", "studSpacing": 0.4}));
        let m = arch(&s);
        assert_eq!(cadcraft_arch::frame::unframed(&m, &m.walls[0]), None, "{material} with studs");
    }
}

#[test]
fn a_basement_keeps_walls_of_a_type_of_its_own() {
    let mut s = Session::new();
    go(&mut s, "walltype", json!({"name": "Stone", "layers": solid("stone")}));
    let level = go(&mut s, "level", json!({"name": "Basement", "elevation": -2.6, "ceilingHeight": 2.4}));
    let house = json!([[0, 0], [6, 0], [6, 4], [0, 4]]);
    go(&mut s, "wall", json!({"points": house, "closed": true, "exterior": true, "height": 2.4}));
    let _ = level;
    let below = arch(&s).levels.iter().position(|l| l.elevation < 0.0).unwrap();
    go(&mut s, "wall", json!({"points": house, "closed": true, "exterior": true, "height": 2.4, "level": below, "type": "Stone"}));
    go(&mut s, "foundation", json!({"kind": "stem"}));
    let m = arch(&s);
    let low: Vec<_> = m.walls.iter().filter(|w| w.base_level as usize == below).map(|w| (w.wall_type.as_str(), w.thickness)).collect();
    assert_eq!(low, vec![("Stone", 0.3); 4]);
}

#[test]
fn a_type_of_the_catalog_whose_name_is_taken_gets_a_number() {
    let dir = std::env::temp_dir().join(format!("cadcraft-walltype-add-{}", std::process::id()));
    let mut s = Session::new();
    s.library = crate::library::Library::with_user_dir(Some(dir.clone()));
    go(&mut s, "walltype", json!({"name": "Low", "layers": solid("brick")}));
    go(&mut s, "walltype", json!({"name": "Pony", "layers": layers(), "below": {"type": "Low", "height": 1.0}}));
    let item = go(&mut s, "library.add", json!({"kind": "wallType", "objects": ["Pony"], "name": "Pony"}));
    let id = item["item"].clone();
    // Another drawing, with another wall of the name.
    go(&mut s, "new", json!({}));
    go(&mut s, "walltype", json!({"name": "Low", "layers": solid("concrete")}));
    let r = go(&mut s, "walltype.add", json!({"item": id}));
    assert_eq!((&r["type"]["name"], &r["added"]), (&json!("Pony"), &json!(["Low (2)", "Pony"])), "{r}");
    let m = arch(&s);
    assert_eq!(m.wall_type("Pony").unwrap().below.as_ref().unwrap().wall_type, "Low (2)");
    assert_eq!(m.wall_type("Low").unwrap().layers[0].material, "concrete");
    // Once more it is the one that is there; a name of one's own must be free.
    assert_eq!(go(&mut s, "walltype.add", json!({"item": id}))["added"], json!([]));
    assert!(no(&mut s, "walltype.add", json!({"item": id, "name": "Low"})).contains("Low"));
    let icon = |s: &mut Session| go(s, "library.icon", json!({"item": id}));
    assert_eq!(icon(&mut s)["drawn"], json!("image"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nothing_is_said_of_studs_that_are_as_the_type_says() {
    let thin = json!([{"material": "wood", "thickness": 0.089, "function": "structure"}]);
    for (size, notes) in [(json!("2x4"), 0), (Value::Null, 1)] {
        let mut s = Session::new();
        go(&mut s, "walltype", json!({"name": "Mine", "layers": thin, "studSize": size}));
        go(&mut s, "wall", json!({"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "type": "Mine", "exterior": true, "height": 2.4}));
        go(&mut s, "framing", json!({"enabled": true, "exteriorStudSize": "2x6"}));
        let m = arch(&s);
        let frame = cadcraft_arch::frame::HouseFrame::make(&m, None);
        assert_eq!(super::super::frame_parts::stud_notes(&m, &frame).len(), notes, "{size}");
    }
}

fn new_type() -> Value {
    json!([
        {"material": "siding", "thickness": 0.015, "function": "finish"}, {"material": "osb", "thickness": 0.012, "function": "sheathing"},
        {"material": "wood", "thickness": 0.14, "function": "structure"}, {"material": "drywall", "thickness": 0.0125, "function": "board"},
    ])
}

#[test]
fn a_type_says_by_its_layers_whether_its_walls_are_outside_ones() {
    use cadcraft_arch::outer_side::outer_side;
    let ring = [[0, 0], [6, 0], [6, 4], [0, 4]];
    for turned in [false, true] {
        let mut s = Session::new();
        go(&mut s, "walltype", json!({"name": "New", "layers": new_type()}));
        // One segment after the other, as the Wall tool draws them.
        for i in 0..4_usize {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let points = if turned { [b, a] } else { [a, b] };
            go(&mut s, "wall", json!({"points": points, "type": "New", "height": 2.4}));
        }
        let m = arch(&s);
        assert!(m.walls.iter().all(|w| w.exterior && outer_side(&m, w) == if turned { Side::Left } else { Side::Right }));
        assert!(cadcraft_arch::roof::level_footprint(&m, 0).is_some());
        go(&mut s, "roomdetect", json!({}));
        go(&mut s, "roofauto", json!({"pitch": 6}));
        go(&mut s, "foundation", json!({"kind": "stem"}));
        assert!(!arch(&s).roofs.is_empty());
    }
    // As thick as one likes, a wall with the same on both sides is a partition; the call goes before the layers.
    let mut s = Session::new();
    let board = json!({"material": "drywall", "thickness": 0.05, "function": "board"});
    go(&mut s, "walltype", json!({"name": "Thick", "layers": [board, {"material": "wood", "thickness": 0.2, "function": "structure"}, board]}));
    go(&mut s, "walltype", json!({"name": "New", "layers": new_type()}));
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "type": "Thick"}));
    go(&mut s, "wall", json!({"points": [[0, 2], [4, 2]], "type": "Thick", "exterior": true}));
    go(&mut s, "wall", json!({"points": [[0, 4], [4, 4]], "type": "New", "exterior": false}));
    assert_eq!(arch(&s).walls.iter().map(|w| w.exterior).collect::<Vec<_>>(), [false, true, false]);
}

#[test]
fn the_reply_names_the_walls_whose_upper_part_changes() {
    let mut s = house("outside");
    go(&mut s, "walltype", json!({"name": "Low", "layers": [{"material": "concrete", "thickness": 0.5, "function": "structure"}]}));
    go(&mut s, "walltype.edit", json!({"name": "Mine", "below": {"type": "Low", "height": 0.8}}));
    let r = go(&mut s, "walltype.edit", json!({"name": "Mine", "layers": thicker()}));
    let rows = r["walls"].as_array().unwrap();
    assert_eq!(rows.len(), 4, "{r}");
    assert!(rows.iter().all(|w| w["was"] == w["thickness"] && w["upperWas"] != w["upperThickness"]), "{r}");
    let r = go(&mut s, "walltype.edit", json!({"name": "Mine", "dimensionTo": "mainLayer"}));
    assert_eq!(r["walls"], json!([]));
}

#[test]
fn the_upper_part_stands_with_its_main_layer_over_that_of_the_lower_one() {
    let mut s = house("outside");
    let low = json!([
        {"material": "brick", "thickness": 0.09, "function": "finish"}, {"material": "air", "thickness": 0.025, "function": "air"},
        {"material": "osb", "thickness": 0.012, "function": "sheathing"}, {"material": "wood", "thickness": 0.14, "function": "structure"},
        {"material": "drywall", "thickness": 0.013, "function": "board"},
    ]);
    go(&mut s, "walltype", json!({"name": "Low", "layers": low}));
    go(&mut s, "walltype.edit", json!({"name": "Mine", "below": {"type": "Low", "height": 0.8}}));
    let m = arch(&s);
    for outer in [Side::Left, Side::Right] {
        let (a, b) = (m.main_layer(&m.walls[0], outer, true).unwrap(), m.main_layer(&m.walls[0], outer, false).unwrap());
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{a:?} {b:?}");
    }
    assert_eq!(go(&mut s, "framing", json!({}))["notFramed"], json!([]));
}

#[test]
fn a_split_made_by_hand_is_not_replaced() {
    let mut s = house("outside");
    go(&mut s, "wall.split", json!({"id": "w0", "height": 1.0, "upper": "glass"}));
    go(&mut s, "walltype", json!({"name": "Low", "layers": [{"material": "concrete", "thickness": 0.5, "function": "structure"}]}));
    go(&mut s, "walltype", json!({"name": "Two", "layers": layers(), "below": {"type": "Low", "height": 0.5}}));
    let why = no(&mut s, "walltype.edit", json!({"name": "Mine", "below": {"type": "Low", "height": 0.5}}));
    assert!(why.contains("w0") && !why.contains("w1"), "{why}");
    assert!(no(&mut s, "wall.edit", json!({"id": "w0", "type": "Two"})).contains("w0"));
    go(&mut s, "wall.split", json!({"id": "w0", "height": null}));
    go(&mut s, "walltype.edit", json!({"name": "Mine", "below": {"type": "Low", "height": 0.5}}));
}

#[test]
fn a_wall_that_becomes_an_outside_one_with_its_type_keeps_the_face_that_is_outside_then() {
    let mut s = Session::new();
    go(&mut s, "walltype", json!({"name": "Mine", "layers": layers(), "reference": "outside"}));
    let ring = json!([[0, 4], [6, 4], [6, 0], [0, 0]]);
    go(&mut s, "wall", json!({"points": ring, "closed": true, "type": "interior", "thickness": 0.1, "height": 2.4}));
    go(&mut s, "wall.edit", json!({"ids": ["w0", "w1", "w2", "w3"], "type": "Mine", "exterior": true}));
    // The outer face of the north wall was at 4.05; 0.26 m thick its line is at 3.92.
    let m = arch(&s);
    assert!((m.walls[0].start.y - 3.92).abs() < 1e-9, "{:?}", ends(&m));
}

#[test]
fn small_refusals_say_what_is_wrong() {
    let dir = std::env::temp_dir().join(format!("cadcraft-walltype-below-{}", std::process::id()));
    let mut s = Session::new();
    s.library = crate::library::Library::with_user_dir(Some(dir.clone()));
    let thin = json!([{"material": "paint", "thickness": 0.0001, "function": "structure"}]);
    assert!(no(&mut s, "walltype", json!({"name": "Film", "layers": thin})).contains("0.0001"));
    go(&mut s, "walltype", json!({"name": "Low", "layers": [{"material": "concrete", "thickness": 0.5, "function": "structure"}]}));
    go(&mut s, "walltype", json!({"name": "Two", "layers": layers(), "below": {"type": "Low", "height": 0.5}}));
    let item = go(&mut s, "library.add", json!({"kind": "wallType", "objects": ["Two"], "name": "Two"}));
    let id = item["item"].clone();
    let why = no(&mut s, "walltype.add", json!({"item": id, "name": "Low"}));
    assert!(why.contains("below") && !why.contains("(2)"), "{why}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn wood_that_sounds_like_masonry_has_studs() {
    let mut s = Session::new();
    for (name, material) in [("A", "timber blocking"), ("B", "blockwork"), ("C", "Concrete 0.2")] {
        go(&mut s, "walltype", json!({"name": name, "layers": [{"material": material, "thickness": 0.14, "function": "structure"}]}));
    }
    let m = arch(&s);
    let laid = |t: &str| m.is_concrete_wall(&Wall { wall_type: t.into(), ..Wall::default() });
    assert_eq!([laid("A"), laid("B"), laid("C")], [false, true, true]);
}

#[test]
fn the_wall_tool_says_which_type_it_draws() {
    let mut s = house("outside");
    go(&mut s, "walltype.use", json!({"name": "Mine"}));
    s.start("wall").unwrap();
    assert!(s.current_prompt().unwrap().message.contains("Mine"));
}
