#![allow(clippy::unwrap_used)]

use super::*;
use cadcraft_geom::Vec2;

fn layer(material: &str, thickness: f64, function: LayerFunction) -> WallLayer {
    WallLayer { material: material.into(), thickness, function: Some(function), ..WallLayer::default() }
}

fn made(name: &str, layers: Vec<WallLayer>) -> WallType {
    WallType { name: name.into(), layers, reference: RefSide::Right, rules: true, ..WallType::default() }
}

/// Brick, air, boards, studs, drywall: 0.300 m, the studs from 0.140 to 0.280.
fn veneer() -> WallType {
    use LayerFunction::{Air, Board, Finish, Sheathing, Structure};
    made(
        "Veneer",
        vec![
            layer("brick", 0.1, Finish),
            layer("air", 0.025, Air),
            layer("osb", 0.015, Sheathing),
            layer("wood", 0.14, Structure),
            layer("drywall", 0.02, Board),
        ],
    )
}

fn concrete() -> WallType {
    made("Plinth", vec![layer("concrete", 0.35, LayerFunction::Structure)])
}

fn wall(name: &str, thickness: f64) -> Wall {
    Wall { wall_type: name.into(), ..Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), thickness) }
}

fn model() -> ArchModel {
    let mut m = ArchModel::default();
    let pony = WallType { below: Some(BelowPart { wall_type: "Plinth".into(), height: 0.6 }), ..WallType { name: "Pony".into(), ..veneer() } };
    m.types.extend([veneer(), concrete(), pony]);
    m
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_type_adds_up_its_layers() {
    let mut t = veneer();
    assert!(near(t.total(), 0.3) && t.r_total().is_none());
    assert_eq!(t.main(), Some(3));
    let (a, b) = t.main_band();
    assert!(near(a, 0.14) && near(b, 0.28), "{a} {b}");
    assert_eq!(t.boundaries().len(), 6);
    (t.layers[0].r_value, t.layers[3].r_value, t.main_layer) = (Some(0.44), Some(13.0), Some(1));
    assert!(near(t.r_total().unwrap(), 13.44));
    assert_eq!(t.main_band(), (0.0, 0.1));
    // Without a structure the thickest is the main layer, the outer one of two alike.
    let flat = made(
        "Flat",
        vec![layer("a", 0.01, LayerFunction::Board), layer("b", 0.05, LayerFunction::Insulation), layer("c", 0.05, LayerFunction::Finish)],
    );
    assert_eq!(flat.main(), Some(1));
}

#[test]
fn the_words_of_a_type_go_both_ways() {
    for f in LayerFunction::ALL {
        assert_eq!(LayerFunction::from_key(f.key()), Some(f));
    }
    for d in DimensionTo::ALL {
        assert_eq!(DimensionTo::from_key(d.key()), Some(d));
    }
    for r in [RefSide::Left, RefSide::Right, RefSide::Centre] {
        assert_eq!(RefSide::from_key(r.key()), Some(r));
    }
    assert_eq!((LayerFunction::from_key("Structure"), RefSide::from_key("left"), DimensionTo::from_key("")), (None, None, None));
    // Structure is the strongest, air the weakest, and no two are alike.
    let mut by: Vec<LayerFunction> = LayerFunction::ALL.to_vec();
    by.sort_by_key(|f| f.strength());
    assert_eq!((by.first(), by.last()), (Some(&LayerFunction::Air), Some(&LayerFunction::Structure)));
    assert!(by.windows(2).all(|w| w[0].strength() < w[1].strength()));
}

#[test]
fn a_type_that_can_not_be_is_refused_with_the_reason() {
    let refused = |why: &str, change: &dyn Fn(&mut WallType)| {
        let mut t = veneer();
        change(&mut t);
        let e = t.check().unwrap_err();
        assert!(e.contains(why), "`{e}` should say `{why}`");
    };
    refused("at least one layer", &|t| t.layers.clear());
    refused("at most 24", &|t| t.layers = vec![layer("a", 0.01, LayerFunction::Board); MAX_WALL_LAYERS + 1]);
    for bad in [0.0, -0.1, f64::NAN, f64::INFINITY, 1.6, 1e-5] {
        refused("layer 2: `thickness`", &|t| t.layers[1].thickness = bad);
    }
    refused("together", &|t| t.layers[0].thickness = 1.4);
    refused("material", &|t| t.layers[0].material = "  ".into());
    refused("can't be shown", &|t| t.name = "a\nb".into());
    refused("longer", &|t| t.name = "x".repeat(MAX_TYPE_NAME + 1));
    refused("unknown fill", &|t| t.layers[0].fill = Some("BRICKWORKS".into()));
    refused("`line`", &|t| t.layers[0].line = Some(-1.0));
    refused("`rValue`", &|t| t.layers[0].r_value = Some(f64::NAN));
    refused("`mainLayer`", &|t| t.main_layer = Some(0));
    refused("`mainLayer`", &|t| t.main_layer = Some(6));
    refused("2 layers are structure", &|t| t.layers[0].function = Some(LayerFunction::Structure));
    refused("`studSpacing`", &|t| t.stud_spacing = Some(0.0));
    refused("below itself", &|t| t.below = Some(BelowPart { wall_type: "VENEER".into(), height: 1.0 }));
    refused("`below.height`", &|t| t.below = Some(BelowPart { wall_type: "Plinth".into(), height: f64::NAN }));
    veneer().check().unwrap();
}

#[test]
fn a_type_below_has_to_fit_the_one_over_it() {
    let m = model();
    let with =
        |below: &str| WallType { below: Some(BelowPart { wall_type: below.into(), height: 0.6 }), ..WallType { name: "New".into(), ..veneer() } };
    m.check_type(&with("plinth")).unwrap();
    for (below, why) in [
        ("No such", "unknown wall type"),
        ("Glass", "unknown wall type"),
        ("Interior", "thicknesses of their own"),
        ("Pony", "has a type below it itself"),
    ] {
        let e = m.check_type(&with(below)).unwrap_err();
        assert!(e.contains(why), "{below}: {e}");
    }
    let thick = WallType { layers: vec![layer("stone", 0.5, LayerFunction::Structure)], ..with("Plinth") };
    assert!(m.check_type(&thick).unwrap_err().contains("at least as thick"));
    let plinth = WallType { below: Some(BelowPart { wall_type: "Veneer".into(), height: 0.3 }), ..concrete() };
    assert!(m.check_type(&plinth).unwrap_err().contains("is below `Pony`"));
}

#[test]
fn a_wall_follows_the_type_that_rules_it_and_no_other() {
    let m = model();
    let mut w = wall("veneer", 0.2);
    m.follow_type(&mut w);
    assert!(near(w.thickness, 0.3) && w.layers.len() == 5 && w.split.is_none());
    let mut old = wall("Exterior", 0.2);
    m.follow_type(&mut old);
    assert!(near(old.thickness, 0.2) && old.layers.is_empty() && m.layered_parts(&old).is_empty());
    let mut pony = wall("Pony", 0.2);
    m.follow_type(&mut pony);
    let split = pony.split.clone().unwrap();
    assert!(near(pony.thickness, 0.35) && near(split.upper_thickness, 0.3) && near(split.height, 0.6), "{split:?}");
    let parts: Vec<(&str, WallPart)> = m.layered_parts(&pony).iter().map(|p| (p.ty.name.as_str(), p.part)).collect();
    assert_eq!(parts, [("Plinth", WallPart::Below), ("Pony", WallPart::Above)]);
    // Back to a type without one below, and the split the type made is gone.
    pony.wall_type = "Veneer".into();
    pony.split = Some(WallSplit { upper: "Veneer".into(), ..split });
    m.follow_type(&mut pony);
    assert!(pony.split.is_none() && near(pony.thickness, 0.3));
    let divider = Wall { divider: true, ..wall("Veneer", 0.3) };
    assert!(m.wall_ruler(&divider).is_none() && m.layered_parts(&divider).is_empty());
}

#[test]
fn a_wall_that_is_not_as_thick_as_its_type_has_no_layers() {
    let m = model();
    assert_eq!(m.layered_parts(&wall("Veneer", 0.3)).len(), 1);
    assert!(m.layered_parts(&wall("Veneer", 0.25)).is_empty());
    assert!(m.main_layer(&wall("Veneer", 0.25), Side::Right, false).is_none());
}

#[test]
fn the_main_layer_lies_by_the_outer_side() {
    let m = model();
    let w = wall("Veneer", 0.3);
    let (a, b) = m.main_layer(&w, Side::Right, false).unwrap();
    assert!(near(a, -0.01) && near(b, 0.13), "{a} {b}");
    let (a, b) = m.main_layer(&w, Side::Left, false).unwrap();
    assert!(near(a, -0.13) && near(b, 0.01), "{a} {b}");
}

#[test]
fn studs_go_by_the_wall_then_the_type() {
    let mut m = model();
    let t = m.types.iter_mut().find(|t| t.name == "Veneer").unwrap();
    (t.stud, t.stud_spacing) = (Some(LumberSize::parse("2x6").unwrap()), Some(0.6));
    let mut w = wall("Veneer", 0.3);
    let framing = m.framed_wall(&w).framing.clone().unwrap();
    assert_eq!((framing.stud, framing.stud_spacing), (Some(LumberSize::parse("2x6").unwrap()), Some(0.6)));
    w.framing = Some(Box::new(super::super::WallFraming { stud_spacing: Some(0.3), ..Default::default() }));
    let framing = m.framed_wall(&w).framing.clone().unwrap();
    assert_eq!((framing.stud, framing.stud_spacing), (Some(LumberSize::parse("2x6").unwrap()), Some(0.3)));
}

#[test]
fn a_file_says_only_what_was_set_and_reads_back() {
    let t = veneer();
    let text = serde_json::to_string(&t).unwrap();
    for word in ["mainLayer", "dimensionTo", "stud", "below", "fill", "line", "rValue"] {
        assert!(!text.contains(word), "{word}: {text}");
    }
    assert_eq!(serde_json::from_str::<WallType>(&text).unwrap(), t);
    // The types a drawing starts with say nothing new.
    let text = serde_json::to_string(&ArchModel::default().types).unwrap();
    assert!(!text.contains("rules") && !text.contains("function"), "{text}");
}

#[test]
fn what_a_file_says_wrong_is_put_right_once() {
    let mut m = model();
    m.push_wall(wall("Veneer", 0.1));
    m.push_wall(wall("Pony", 0.3));
    let messages = m.validate();
    assert!(messages.iter().any(|t| t.contains("as thick as its type `Veneer`")), "{messages:?}");
    assert!(near(m.walls[0].thickness, 0.3) && near(m.walls[1].thickness, 0.35));
    assert!(m.validate().is_empty());
    // A type below that can not be takes the one over it with it; their walls keep what they have.
    m.types.iter_mut().find(|t| t.name == "Plinth").unwrap().layers[0].thickness = f64::NAN;
    let messages = m.validate();
    assert!(messages.iter().any(|t| t.contains("`Plinth`")) && messages.iter().any(|t| t.contains("`Pony`")), "{messages:?}");
    assert!(m.walls.iter().all(|w| w.thickness.is_finite()) && m.validate().is_empty());
    // What is below ends over the top of the wall: there is none.
    let mut high = model();
    let pony = high.types.iter_mut().find(|t| t.name == "Pony").unwrap();
    pony.below = Some(BelowPart { wall_type: "Plinth".into(), height: 50.0 });
    high.push_wall(Wall { split: Some(WallSplit { height: 50.0, upper: "Pony".into(), upper_thickness: 0.3 }), ..wall("Pony", 0.35) });
    assert!(!high.validate().is_empty());
    assert!(high.walls[0].split.is_none() && near(high.walls[0].thickness, 0.3) && high.validate().is_empty());
    m.types.push(veneer());
    assert!(m.validate().iter().any(|t| t.contains("another type of that name")));
    assert!(m.ruling_type("Veneer").is_some());
}
