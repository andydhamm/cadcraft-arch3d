//! What an elevation or a section draws lies on layers of its own, which the drawing has: a plan view that shows the
//! plan alone hides all of it, and the sheet that shows it keeps it whatever plan is open.

use cadcraft_doc::arch::{FRAME_LAYERS, LAYER_ELEV_PATTERN, LAYER_SCHEDULE, LAYER_TITLE, view_handle};
use cadcraft_doc::{Drawing, Space};
use cadcraft_engine::Session;
use cadcraft_render::{DisplayList, Options, build_arch, build_plot};
use serde_json::json;

/// A brick house with a roof, furniture and lamps, its elevations and a section, and a sheet of one elevation.
pub(super) fn house() -> Session {
    let mut s = Session::new();
    let mut run = |cmd: &str, p: serde_json::Value| {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    };
    run("new", json!({"metric": true}));
    run("wall", json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "thickness": 0.2, "exterior": true}));
    run("material", json!({"walls": ["w0", "w1", "w2", "w3"], "finish": "brick"}));
    run("door", json!({"wall": "w0", "offset": 2.0}));
    run("window", json!({"wall": "w0", "offset": 5.0}));
    run("roomdetect", json!({}));
    run("cabinet", json!({"kind": "base", "at": [2, 5.5]}));
    run("lightfixture", json!({"type": "Recessed pot light", "at": [4, 3]}));
    run("roofauto", json!({"overhang": 0.5}));
    run("elevation", json!({"side": "south", "name": "Front"}));
    run("section", json!({"from": [-1, 3], "to": [9, 3]}));
    run("elevation", json!({"room": "r0", "side": "north"}));
    run("view.note", json!({"view": "v0", "text": "Brick", "at": [1, 1], "layer": "A-ELEV-NOTE"}));
    run("sheet", json!({"name": "Elevations", "number": "A-1", "title": "Elevations", "views": ["v0"], "scale": 50}));
    run("layout.set", json!({"name": "Model"}));
    s
}

/// What is drawn of the views, which lie below the plan. Their callouts are on the plan and have their handles too.
fn of_views(d: &Drawing) -> usize {
    let handles: Vec<_> = d.arch.views.iter().map(|v| view_handle(v.id)).collect();
    let list = build_arch(d, &Options::default(), false);
    list.prims.iter().filter(|p| handles.contains(&p.handle) && list.points(p).iter().all(|q| q.y < -5.0)).count()
}

pub(super) fn sheet(d: &Drawing) -> DisplayList {
    build_plot(d, &Space::Paper("Elevations".into()), &Options::default())
}

#[test]
fn a_ceiling_plan_hides_all_of_the_elevations_beside_it() {
    let mut s = house();
    assert!(of_views(s.doc().unwrap()) > 100);
    s.execute("planview.open", &json!({"name": "Reflected Ceiling"})).unwrap();
    // The dimensions of a view are on the layer of all dimensions, which that plan hides as well.
    assert_eq!(of_views(s.doc().unwrap()), 0);
    s.execute("planview.open", &json!({"name": "Floor Plan"})).unwrap();
    assert!(of_views(s.doc().unwrap()) > 100, "a plan that shows every layer shows them");
}

#[test]
fn an_elevation_made_while_a_ceiling_plan_is_open_stays_hidden() {
    let mut s = house();
    s.execute("undo", &json!({})).unwrap();
    let d = s.doc_mut().unwrap();
    d.arch.views.clear();
    d.layers.retain(|l| !l.name.starts_with("A-ELEV-") && !l.name.starts_with("A-SECT"));
    s.execute("planview.open", &json!({"name": "Reflected Ceiling"})).unwrap();
    s.execute("elevation", &json!({"side": "east"})).unwrap();
    s.execute("section", &json!({"from": [-1, 3], "to": [9, 3]})).unwrap();
    // The linework of the elevation is on a layer that was there, and hidden, before.
    s.execute("layer.set", &json!({"name": "A-ELEV", "on": false})).unwrap();
    assert_eq!(of_views(s.doc().unwrap()), 0);
}

#[test]
fn the_hatches_of_an_elevation_have_a_layer_to_turn_off() {
    let mut s = house();
    let before = of_views(s.doc().unwrap());
    s.execute("layer.set", &json!({"name": LAYER_ELEV_PATTERN, "on": false})).unwrap();
    let after = of_views(s.doc().unwrap());
    assert!(after > 50 && after + 100 < before, "{before} lines, {after} without the hatches");
}

#[test]
fn an_elevation_on_a_sheet_does_not_change_with_the_plan_that_is_open() {
    let mut s = house();
    let before = sheet(s.doc().unwrap()).prims.len();
    assert!(before > 100);
    for plan in ["Roof Plan", "Electrical", "Reflected Ceiling", "Floor Plan"] {
        s.execute("planview.open", &json!({"name": plan})).unwrap();
        assert_eq!(sheet(s.doc().unwrap()).prims.len(), before, "{plan} is open");
    }
    s.execute("planview.open", &json!({"name": "Roof Plan"})).unwrap();
    s.execute("planview.close", &json!({})).unwrap();
    assert_eq!(sheet(s.doc().unwrap()).prims.len(), before, "no plan is open");
    // One's own choice stays.
    s.execute("layer.set", &json!({"name": LAYER_ELEV_PATTERN, "on": false})).unwrap();
    assert!(sheet(s.doc().unwrap()).prims.len() < before);
}

/// Nothing of the model is drawn on a layer that the drawing lacks: turning every layer off leaves nothing.
#[test]
fn a_plan_view_makes_every_layer_that_the_model_draws_on() {
    let mut s = house();
    s.execute("planview.open", &json!({"name": "Reflected Ceiling"})).unwrap();
    let mut d = s.doc().unwrap().clone();
    d.layers.iter_mut().for_each(|l| l.on = false);
    let left = build_arch(&d, &Options::default(), false);
    assert!(left.prims.is_empty(), "{:?}", left.prims);
}

pub(super) fn layer(s: &Session, name: &str) -> (bool, u8) {
    let l = s.doc().unwrap().layer(name).unwrap_or_else(|| panic!("no layer {name}")).clone();
    (l.on, l.transparency)
}

pub(super) fn go(s: &mut Session, cmd: &str, p: serde_json::Value) {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
}

/// What one turned off or faded oneself is so again when the plan view closes, whatever the view did to it.
#[test]
fn a_plan_view_gives_back_what_it_found() {
    for plan in ["Reflected Ceiling", "Electrical", "Floor Plan", "Working"] {
        let mut s = house();
        go(&mut s, "layer.set", json!({"name": "A-ANNO-DIMS", "on": false}));
        go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
        go(&mut s, "layer.set", json!({"name": "A-ELEV", "transparency": 40}));
        let before = sheet(s.doc().unwrap()).prims.len();
        go(&mut s, "planview.open", json!({"name": plan}));
        assert_eq!(sheet(s.doc().unwrap()).prims.len(), before, "the sheet while {plan} is open");
        // Another view, and the same one again, find what the first one did.
        go(&mut s, "planview.open", json!({"name": "Roof Plan"}));
        go(&mut s, "planview.open", json!({"name": plan}));
        go(&mut s, "planview.close", json!({"name": "Roof Plan"}));
        go(&mut s, "planview.close", json!({}));
        assert_eq!(layer(&s, "A-ANNO-DIMS").0, false, "{plan}");
        assert_eq!(layer(&s, LAYER_ELEV_PATTERN).0, false, "{plan}");
        assert_eq!(layer(&s, "A-ELEV"), (true, 40), "{plan}");
    }
}

/// What one changes while a plan view is open is one's own as well.
#[test]
fn a_layer_set_while_a_plan_view_is_open_stays_so() {
    let mut s = house();
    go(&mut s, "planview.open", json!({"name": "Floor Plan"}));
    go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
    let without = sheet(s.doc().unwrap()).prims.len();
    go(&mut s, "planview.close", json!({}));
    assert!(!layer(&s, LAYER_ELEV_PATTERN).0);
    assert_eq!(sheet(s.doc().unwrap()).prims.len(), without);
}

/// A plan view saved with the layers as they are keeps the hatches off that were off.
#[test]
fn a_captured_plan_view_does_not_print_what_is_turned_off() {
    let mut s = house();
    let all = sheet(s.doc().unwrap()).prims.len();
    go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
    let without = sheet(s.doc().unwrap()).prims.len();
    assert!(without < all);
    go(&mut s, "planview", json!({"name": "Mine", "layers": {"capture": true}}));
    assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Mine"));
    assert_eq!(sheet(s.doc().unwrap()).prims.len(), without);
    // One saved while another plan hides them has them off, and the sheet does not.
    let mut s = house();
    go(&mut s, "planview.open", json!({"name": "Reflected Ceiling"}));
    go(&mut s, "planview", json!({"name": "Mine", "layers": {"capture": true}}));
    assert!(!layer(&s, LAYER_ELEV_PATTERN).0);
    assert_eq!(sheet(s.doc().unwrap()).prims.len(), all);
}

/// What the open plan view found is kept with the drawing.
#[test]
fn the_layers_come_back_in_a_drawing_that_was_saved_with_a_plan_view_open() {
    let mut s = house();
    let all = sheet(s.doc().unwrap()).prims.len();
    go(&mut s, "layer.set", json!({"name": "A-ELEV", "transparency": 40}));
    go(&mut s, "planview.open", json!({"name": "Electrical"}));
    let text = cadcraft_io::write_dxf(s.doc().unwrap());
    let mut s = Session::new();
    s.open_drawing(cadcraft_io::read_dxf(text.as_bytes()).unwrap(), "house", None);
    assert_eq!(sheet(s.doc().unwrap()).prims.len(), all);
    go(&mut s, "planview.close", json!({}));
    assert_eq!(layer(&s, "A-ELEV"), (true, 40));
}

/// Opening a drawing from before the elevations had layers of their own adds none; the first change does.
#[test]
fn an_old_drawing_gets_no_layers_from_being_opened() {
    let mut old = house().doc().unwrap().clone();
    old.layers.retain(|l| !l.name.starts_with("A-ELEV-"));
    let names = |d: &Drawing| d.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    let was = names(&old);
    let mut s = Session::new();
    s.open_drawing(old, "old", None);
    assert_eq!(names(s.doc().unwrap()), was);
    go(&mut s, "arch.inspect", json!({"views": true}));
    assert_eq!(names(s.doc().unwrap()), was, "nor from being looked at");
    go(&mut s, "wall", json!({"points": [[2, 0], [2, 3]], "thickness": 0.1}));
    assert!(s.doc().unwrap().layer(LAYER_ELEV_PATTERN).is_some());
}

/// The layers of the frame of the house that are on.
fn frame_on(s: &Session) -> Vec<&'static str> {
    FRAME_LAYERS.into_iter().filter(|l| s.doc().unwrap().layer(l).is_some_and(|l| l.on)).collect()
}

/// The frame of the house is in a framing plan alone: it goes again when that plan closes or another opens.
#[test]
fn the_layers_of_the_frame_go_off_again_with_the_framing_plan() {
    let mut s = house();
    go(&mut s, "framing", json!({"enabled": true}));
    for plan in ["Framing Plan", "Roof Framing Plan"] {
        go(&mut s, "planview.open", json!({"name": plan}));
        assert!(!frame_on(&s).is_empty(), "{plan}");
        go(&mut s, "planview.close", json!({}));
        assert!(frame_on(&s).is_empty(), "{plan} is closed");
        go(&mut s, "planview.open", json!({"name": plan}));
        go(&mut s, "planview.open", json!({"name": "Working"}));
        assert!(frame_on(&s).is_empty(), "another plan is open");
        go(&mut s, "planview.close", json!({}));
        assert!(!frame_on(&s).is_empty(), "the framing plan is the open one again");
        go(&mut s, "planview.close", json!({}));
        assert!(frame_on(&s).is_empty());
        let with = build_arch(s.doc().unwrap(), &Options::default(), false);
        let mut without = s.doc().unwrap().clone();
        without.arch.frame = None;
        assert_eq!(format!("{:?}", with.prims), format!("{:?}", build_arch(&without, &Options::default(), false).prims));
    }
    // One that one turned on oneself is so again when the plan closes that hid it.
    go(&mut s, "layer.set", json!({"name": "S-FRAM-WALL", "on": true}));
    go(&mut s, "planview.open", json!({"name": "Floor Plan"}));
    assert!(frame_on(&s).is_empty());
    go(&mut s, "planview.close", json!({}));
    assert_eq!(frame_on(&s), ["S-FRAM-WALL"]);
}

/// A framing plan of a house that has no frame, and no layers for one, leaves them off as well.
#[test]
fn the_layers_a_framing_plan_makes_are_off_when_it_closes() {
    let mut s = house();
    go(&mut s, "planview.open", json!({"name": "Framing Plan"}));
    assert!(!frame_on(&s).is_empty());
    go(&mut s, "planview.close", json!({}));
    assert!(frame_on(&s).is_empty() && s.doc().unwrap().layer("S-FRAM-WALL").is_some());
    // The frame of a drawing from before it had layers comes off too.
    let mut s = house();
    go(&mut s, "framing", json!({"enabled": true}));
    s.doc_mut().unwrap().layers.retain(|l| !l.name.starts_with("S-FRAM"));
    go(&mut s, "planview.open", json!({"name": "Floor Plan"}));
    go(&mut s, "planview.close", json!({}));
    assert!(frame_on(&s).is_empty() && s.doc().unwrap().layer("S-FRAM-WALL").is_some());
}

/// The elevation on a sheet, whatever is open: a framing plan shows the views beside it, others hide them, and what one
/// turned off stays off in both.
#[test]
fn a_view_on_a_sheet_keeps_ones_own_choice_under_a_framing_plan_too() {
    let mut s = house();
    go(&mut s, "framing", json!({"enabled": true}));
    let all = sheet(s.doc().unwrap()).prims.len();
    let plans = ["Roof Plan", "Floor Plan", "Framing Plan", "Roof Framing Plan", "Working"];
    for plan in plans {
        go(&mut s, "planview.open", json!({"name": plan}));
        assert_eq!(sheet(s.doc().unwrap()).prims.len(), all, "{plan}");
    }
    go(&mut s, "planview.open", json!({"name": "Working"}));
    let mut s = house();
    for l in ["A-ELEV", "A-ANNO-DIMS"] {
        go(&mut s, "layer.set", json!({"name": l, "on": false}));
    }
    let without = sheet(s.doc().unwrap()).prims.len();
    assert!(without < all);
    for plan in plans {
        go(&mut s, "planview.open", json!({"name": plan}));
        assert_eq!(sheet(s.doc().unwrap()).prims.len(), without, "{plan}");
    }
}

/// A plan on a sheet is the same whatever plan is open, and has nothing of the frame unless it is a framing plan.
#[test]
fn a_plan_on_a_sheet_does_not_change_with_the_plan_that_is_open() {
    let mut s = house();
    let plans = ["Floor Plan", "Electrical", "Reflected Ceiling", "Roof Plan", "Framing Plan", "Roof Framing Plan"];
    let views: Vec<_> = plans.iter().map(|p| json!({"view": p, "level": 0, "scale": 100})).collect();
    go(&mut s, "sheet", json!({"name": "Plans", "number": "A-2", "title": "Plans", "paper": "ISO A0", "views": views}));
    go(&mut s, "layout.set", json!({"name": "Model"}));
    let plotted = |s: &Session| {
        let l = build_plot(s.doc().unwrap(), &Space::Paper("Plans".into()), &Options::default());
        (format!("{:?}", l.prims), l.verts, l.tris, l.prim_layers)
    };
    go(&mut s, "framing", json!({"enabled": true}));
    let index = |s: &Session| s.doc().unwrap().layers.position_by_name("S-FRAM-WALL").and_then(|i| u32::try_from(i).ok()).unwrap();
    // Opening a plan makes the layers its rules are about.
    go(&mut s, "layer.set", json!({"name": "A-DOOR", "transparency": 30}));
    for plan in plans {
        go(&mut s, "planview.open", json!({"name": plan}));
    }
    while s.doc().unwrap().arch.active_plan_view.is_some() {
        go(&mut s, "planview.close", json!({}));
    }
    let before = plotted(&s);
    assert!(before.3.contains(&index(&s)), "the studs of the framing plan lie on their layer");
    for plan in plans {
        go(&mut s, "planview.open", json!({"name": plan}));
        assert!(plotted(&s) == before, "{plan} is open");
        go(&mut s, "planview.close", json!({}));
        assert!(plotted(&s) == before, "{plan} is closed");
    }
    // Nor after the drawing was saved with a plan open, or with what the last one left.
    for last in [true, false] {
        go(&mut s, "planview.open", json!({"name": "Roof Plan"}));
        if last {
            go(&mut s, "planview.close", json!({}));
        }
        let text = cadcraft_io::write_dxf(s.doc().unwrap());
        let mut back = Session::new();
        back.open_drawing(cadcraft_io::read_dxf(text.as_bytes()).unwrap(), "house", None);
        assert!(plotted(&back) == before, "closed: {last}");
    }
}

/// A plan view shows the same whatever was open before it, and one's own choice of a layer outlasts them all.
#[test]
fn a_plan_view_does_not_stand_on_what_the_last_one_left() {
    let plan = |s: &Session| format!("{:?}", build_arch(s.doc().unwrap(), &Options::default(), false).prims);
    let mut fresh = house();
    go(&mut fresh, "planview.open", json!({"name": "Electrical"}));
    let mut s = house();
    for before in ["Roof Plan", "Framing Plan", "Site"] {
        go(&mut s, "planview.open", json!({"name": before}));
        go(&mut s, "planview.open", json!({"name": "Electrical"}));
        assert_eq!(plan(&s), plan(&fresh), "after {before}");
    }
    go(&mut s, "layer.set", json!({"name": "A-DOOR", "on": false}));
    go(&mut s, "planview.open", json!({"name": "Working"}));
    assert!(layer(&s, "A-DOOR").0, "that plan shows every layer");
    go(&mut s, "planview.open", json!({"name": "Electrical"}));
    assert!(!layer(&s, "A-DOOR").0);
}

/// An old drawing with layers of these names, from another program, is drawn as it was.
#[test]
fn a_layer_that_is_called_like_one_of_the_frame_changes_no_house_without_a_frame() {
    let mut s = house();
    let list = |s: &Session| build_arch(s.doc().unwrap(), &Options::default(), false);
    let plain = list(&s);
    for l in FRAME_LAYERS {
        go(&mut s, "layer.new", json!({"name": l}));
    }
    let named = list(&s);
    assert_eq!((named.prims.len(), &named.verts, &named.tris), (plain.prims.len(), &plain.verts, &plain.tris));
}

/// What lies on a sheet itself, its title block and a schedule, is no part of a plan either.
#[test]
fn a_sheet_keeps_its_title_block_and_schedule_under_every_plan() {
    let mut s = house();
    go(&mut s, "schedule", json!({"kind": "door", "at": [20, 0]}));
    let table = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, cadcraft_doc::EntityKind::Table(_))).unwrap().clone();
    let d = s.doc_mut().unwrap();
    d.add(&Space::Paper("Elevations".into()), table.common.clone(), table.kind.clone()).unwrap();
    let on = |s: &Session, layer: &str| {
        let d = s.doc().unwrap();
        let index = d.layers.position_by_name(layer).and_then(|i| u32::try_from(i).ok()).unwrap();
        sheet(d).prim_layers.iter().filter(|l| **l == index).count()
    };
    let before = [LAYER_TITLE, LAYER_SCHEDULE].map(|l| on(&s, l));
    assert!(before.iter().all(|n| *n > 5), "{before:?}");
    go(&mut s, "planview", json!({"name": "Walls", "layers": {"rules": [{"pattern": "*", "on": false}, {"pattern": "A-WALL", "on": true}]}}));
    for plan in ["Walls", "Framing Plan", "Site", "Electrical"] {
        go(&mut s, "planview.open", json!({"name": plan}));
        assert_eq!([LAYER_TITLE, LAYER_SCHEDULE].map(|l| on(&s, l)), before, "{plan}");
    }
    while s.doc().unwrap().arch.active_plan_view.is_some() {
        go(&mut s, "planview.close", json!({}));
    }
    assert_eq!([LAYER_TITLE, LAYER_SCHEDULE].map(|l| on(&s, l)), before, "none is open");
}

/// [`house`] with a line and a circle in a block on the sheet, both on a layer of one's own.
pub(super) fn noted() -> (Session, [cadcraft_doc::Handle; 2]) {
    use cadcraft_doc::{Block, Circle, Common, Entity, EntityKind, Handle, Insert, Line};
    use cadcraft_geom::Vec3;
    let mut s = house();
    go(&mut s, "layer.new", json!({"name": "NOTES"}));
    let paper = Space::Paper("Elevations".into());
    let d = s.doc_mut().unwrap();
    let common = Common { layer: "NOTES".into(), ..Default::default() };
    let line = Line { a: Vec3::new(20.0, 20.0, 0.0), b: Vec3::new(60.0, 20.0, 0.0) };
    let line = d.add(&paper, common.clone(), EntityKind::Line(line)).unwrap();
    let mut stamp = Block::new("STAMP");
    let circle = Entity::new(Handle(0xE00), EntityKind::Circle(Circle { center: Vec3::ZERO, radius: 5.0 }));
    stamp.entities.push(Entity { common, ..circle });
    d.blocks.insert("STAMP".into(), std::sync::Arc::new(stamp));
    let placed = Insert { block: "STAMP".into(), insert: Vec3::new(100.0, 20.0, 0.0), ..Default::default() };
    let insert = d.add(&paper, Common::default(), EntityKind::Insert(placed)).unwrap();
    (s, [line, insert])
}

/// Whether the line and the circle are drawn on the sheet.
pub(super) fn noted_drawn(s: &Session, noted: [cadcraft_doc::Handle; 2]) -> [bool; 2] {
    let list = sheet(s.doc().unwrap());
    noted.map(|h| list.prims.iter().any(|p| p.handle == h))
}

/// The layer list decides again about a layer once one sets it there, be it to what a plan view had made it, with that
/// view open or closed.
#[test]
fn a_layer_set_to_what_a_plan_view_made_it_is_ones_own() {
    let set = |on: bool| ("layer.set", json!({"name": "NOTES", "on": on}));
    let keep = |on: bool| [set(on), ("layerstate.save", json!({"name": "mine"})), set(!on), ("layerstate.restore", json!({"name": "mine"}))];
    for closed in [true, false] {
        // The roof plan turns the notes off. So does one, afterwards, in several ways.
        let ways: [&[(&str, serde_json::Value)]; 5] = [
            &[set(false)],
            &[set(true), set(false)],
            &keep(false),
            &[("layoff", json!({"handles": ["LINE"]}))],
            &[("layer.invertothers", json!({"name": "0", "property": "on"})), ("layer.invertothers", json!({"name": "0", "property": "on"}))],
        ];
        for way in ways {
            let (mut s, noted) = noted();
            go(&mut s, "planview.open", json!({"name": "Roof Plan"}));
            if closed {
                go(&mut s, "planview.close", json!({}));
            }
            assert_eq!((layer(&s, "NOTES").0, noted_drawn(&s, noted)), (false, [true; 2]), "closed {closed}");
            for (cmd, p) in way {
                let p = if p.get("handles").is_some() { json!({"handles": [noted[0].hex()]}) } else { p.clone() };
                go(&mut s, cmd, p);
            }
            assert_eq!((layer(&s, "NOTES").0, noted_drawn(&s, noted)), (false, [false; 2]), "closed {closed}: {way:?}");
        }
        // The working plan turns on what one had turned off.
        let ways: [&[(&str, serde_json::Value)]; 5] = [
            &[set(true)],
            &[set(false), set(true)],
            &[("layon", json!({}))],
            &keep(true),
            &[("layoff", json!({"handles": ["LINE"]})), ("layerp", json!({}))],
        ];
        for (i, way) in ways.into_iter().enumerate() {
            let (mut s, noted) = noted();
            go(&mut s, "layer.set", json!({"name": "NOTES", "on": false}));
            go(&mut s, "planview.open", json!({"name": "Working"}));
            if closed {
                go(&mut s, "planview.close", json!({}));
            }
            assert_eq!((layer(&s, "NOTES").0, noted_drawn(&s, noted)), (true, [false; 2]), "closed {closed}");
            for (cmd, p) in way {
                let p = if p.get("handles").is_some() { json!({"handles": [noted[0].hex()]}) } else { p.clone() };
                go(&mut s, cmd, p);
            }
            // The previous state of the layers is that of the sheets as well.
            let drawn = [i != 4; 2];
            assert_eq!((layer(&s, "NOTES").0, noted_drawn(&s, noted)), (true, drawn), "closed {closed}: {way:?}");
        }
    }
}

/// The layer list says of a layer that sheets show another way how they do.
#[test]
fn the_list_of_layers_says_what_sheets_show() {
    let (mut s, _) = noted();
    let row = |s: &mut Session| {
        let r = s.execute("layer", &json!({})).unwrap();
        r["layers"].as_array().unwrap().iter().find(|l| l["name"] == "NOTES").unwrap().clone()
    };
    assert!(row(&mut s).get("onSheets").is_none());
    go(&mut s, "planview.open", json!({"name": "Electrical"}));
    let r = row(&mut s);
    assert_eq!((&r["transparency"], &r["onSheets"]), (&json!(70), &json!({"on": true, "frozen": false, "transparency": 0})));
    go(&mut s, "layer.set", json!({"name": "NOTES", "transparency": 70}));
    assert!(row(&mut s).get("onSheets").is_none());
}

/// Isolating a layer and going back changes nothing on a sheet, nor does the Electrical View switched on and off.
#[test]
fn isolating_layers_and_going_back_leaves_the_sheet_as_it_was() {
    for open in ["Roof Plan", "Working"] {
        let (mut s, noted) = noted();
        let before = sheet(s.doc().unwrap()).prims.len();
        go(&mut s, "planview.open", json!({"name": open}));
        go(&mut s, "layiso", json!({"handles": [noted[1].hex()]}));
        assert_eq!(noted_drawn(&s, noted), [false; 2], "{open}");
        go(&mut s, "layer.set", json!({"name": "NOTES", "newName": "REMARKS"}));
        go(&mut s, "layuniso", json!({}));
        assert_eq!((noted_drawn(&s, noted), sheet(s.doc().unwrap()).prims.len()), ([true; 2], before), "{open}");
        // As the toggle of the window does.
        go(&mut s, "view.electrical", json!({}));
        go(&mut s, "layerstate.restore", json!({"name": "Electrical"}));
        go(&mut s, "planview.close", json!({"name": "Electrical"}));
        assert_eq!((noted_drawn(&s, noted), sheet(s.doc().unwrap()).prims.len()), ([true; 2], before), "{open}");
    }
}

/// What a plan view changed goes with a layer that is renamed, and is forgotten with one that is deleted or merged.
#[test]
fn a_renamed_layer_is_on_the_sheet_as_it_was() {
    let (mut s, noted) = noted();
    go(&mut s, "planview.open", json!({"name": "Roof Plan"}));
    go(&mut s, "layer.set", json!({"name": "NOTES", "newName": "NOTES2"}));
    assert_eq!(noted_drawn(&s, noted), [true; 2]);
    for open in ["Working", "Roof Plan"] {
        go(&mut s, "planview.close", json!({}));
        go(&mut s, "planview.open", json!({"name": open}));
        assert_eq!(noted_drawn(&s, noted), [true; 2], "{open}");
    }
    go(&mut s, "planview.close", json!({}));
    go(&mut s, "layer.set", json!({"name": "NOTES2", "on": true}));
    assert_eq!((layer(&s, "NOTES2").0, noted_drawn(&s, noted)), (true, [true; 2]));

    for (cmd, p) in
        [("laymrg", json!({"from": "NOTES", "to": "0"})), ("laydel", json!({"name": "NOTES"})), ("layer.delete", json!({"name": "NOTES"}))]
    {
        let (mut s, _) = self::noted();
        go(&mut s, "layer.set", json!({"name": "NOTES", "on": false}));
        go(&mut s, "layer.new", json!({"name": "SPARE", "on": false}));
        go(&mut s, "planview.open", json!({"name": "Working"}));
        let name = if cmd == "layer.delete" { "SPARE" } else { "NOTES" };
        go(&mut s, cmd, if cmd == "layer.delete" { json!({"name": "SPARE"}) } else { p });
        go(&mut s, "layer.new", json!({"name": name}));
        assert!(s.doc().unwrap().look_on_sheets(name).is_none(), "{cmd}");
        assert!(!s.doc().unwrap().arch.plan_layers.iter().any(|r| r.name == name), "{cmd}");
    }
}

/// What a sheet shows can be picked there, with the plan view open that hides its layer in the plan, and after it closed.
#[test]
fn what_a_sheet_shows_can_be_picked_and_erased() {
    use cadcraft_engine::select::{pick, select_window};
    use cadcraft_engine::snap::{mode, osnap};
    use cadcraft_geom::{Bounds2, Vec2};
    let paper = Space::Paper("Elevations".into());
    let (fresh, _) = noted();
    let sheet_box = Bounds2::new(Vec2::new(-50.0, -50.0), Vec2::new(2000.0, 2000.0));
    let all = select_window(fresh.doc().unwrap(), &paper, sheet_box, true);
    assert!(all.len() > 3, "{all:?}");
    for closed in [false, true] {
        let (mut s, noted) = noted();
        go(&mut s, "framing", json!({"enabled": true}));
        go(&mut s, "planview.open", json!({"name": "Framing Plan"}));
        if closed {
            go(&mut s, "planview.close", json!({}));
        }
        let d = s.doc().unwrap();
        assert_eq!(pick(d, &paper, Vec2::new(40.0, 20.0), 1.0), Some(noted[0]), "closed {closed}");
        assert_eq!(pick(d, &paper, Vec2::new(105.0, 20.0), 1.0), Some(noted[1]), "closed {closed}: what a block holds");
        assert_eq!(select_window(d, &paper, sheet_box, true), all, "closed {closed}");
        let snap = |x: f64, mode: u32| osnap(d, &paper, Vec2::new(x, 20.0), 1.0, mode, None, false).map(|h| h.point);
        assert_eq!(snap(60.2, mode::END), Some(Vec2::new(60.0, 20.0)), "closed {closed}");
        assert_eq!(snap(105.2, mode::QUA), Some(Vec2::new(105.0, 20.0)), "closed {closed}: in a block");
        assert!(noted.iter().all(|h| d.is_visible(d.entity(*h).unwrap())));
        // It is highlighted as it is drawn.
        let chosen: Vec<_> = noted.iter().filter_map(|h| d.entity(*h)).map(|e| e.as_ref()).collect();
        let lit = cadcraft_render::build_entities(d, chosen, &Options::default());
        assert!(noted.iter().all(|h| lit.prims.iter().any(|p| p.handle == *h)), "closed {closed}");
        // One's own choice hides it from both.
        go(&mut s, "layer.set", json!({"name": "NOTES", "on": false}));
        let d = s.doc().unwrap();
        assert_eq!(pick(d, &paper, Vec2::new(40.0, 20.0), 1.0), None, "closed {closed}");
        assert_eq!(pick(d, &paper, Vec2::new(105.0, 20.0), 1.0), None, "closed {closed}");
    }
}
