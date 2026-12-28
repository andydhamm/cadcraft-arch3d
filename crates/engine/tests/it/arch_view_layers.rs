//! What an elevation or a section draws lies on layers of its own, which the drawing has: a plan view that shows the
//! plan alone hides all of it, and the sheet that shows it keeps it whatever plan is open.

use cadcraft_doc::arch::{FRAME_LAYERS, LAYER_ELEV_PATTERN, LAYER_SCHEDULE, LAYER_TITLE, view_handle};
use cadcraft_doc::{Drawing, Space};
use cadcraft_engine::Session;
use cadcraft_render::{DisplayList, Options, build_arch, build_plot};
use serde_json::json;

/// A brick house with a roof, furniture and lamps, its elevations and a section, and a sheet of one elevation.
fn house() -> Session {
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
    run("lightfixture", json!({"fixture": "Recessed pot light", "at": [4, 3]}));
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

fn sheet(d: &Drawing) -> DisplayList {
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

fn layer(s: &Session, name: &str) -> (bool, u8) {
    let l = s.doc().unwrap().layer(name).unwrap_or_else(|| panic!("no layer {name}")).clone();
    (l.on, l.transparency)
}

fn go(s: &mut Session, cmd: &str, p: serde_json::Value) {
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
    go(&mut s, "sheet", json!({"name": "Plans", "number": "A-2", "title": "Plans", "size": "ISO A0", "views": views}));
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
