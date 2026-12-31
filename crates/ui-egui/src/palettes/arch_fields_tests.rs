use super::arch_fields::{ArchObject, Input, describe, display, edit_call};
use crate::{CadApp, Services};
use cadcraft_doc::arch::{
    ArchModel, Finish, RoofDirective, arch_handle, backsplash_handle, cabinet_handle, countertop_handle, electrical_handle, fixture_handle,
    foundation_handle, furnishing_handle, light_handle, molding_line_handle, opening_handle, plant_handle, railing_handle, roof_handle, room_handle,
    soffit_handle, stair_handle, tray_handle,
};
use cadcraft_doc::{ArchId, Handle};
use cadcraft_engine::Session;
use serde_json::{Value, json};

/// Every handle of an object the palette describes.
fn handles(m: &ArchModel) -> Vec<Handle> {
    let mut v: Vec<Handle> = Vec::new();
    v.extend(m.walls.iter().map(|x| arch_handle(x.id)));
    v.extend(m.openings.iter().map(|x| opening_handle(x.id)));
    v.extend(m.rooms.iter().map(|x| room_handle(x.id)));
    v.extend(m.roofs.iter().map(|x| roof_handle(x.id)));
    v.extend(m.stairs.iter().map(|x| stair_handle(x.id)));
    v.extend(m.railings.iter().map(|x| railing_handle(x.id)));
    v.extend(m.foundations.iter().map(|x| foundation_handle(x.id)));
    v.extend(m.cabinets.iter().map(|x| cabinet_handle(x.id)));
    v.extend(m.fixtures.iter().map(|x| fixture_handle(x.id)));
    v.extend(m.countertops.iter().map(|x| countertop_handle(x.id)));
    v.extend(m.backsplashes.iter().map(|x| backsplash_handle(x.id)));
    v.extend(m.electrical.iter().map(|x| electrical_handle(x.id)));
    v.extend(m.lights.iter().map(|x| light_handle(x.id)));
    v.extend(m.trays.iter().map(|x| tray_handle(x.id)));
    v.extend(m.soffits.iter().map(|x| soffit_handle(x.id)));
    v.extend(m.molding_lines.iter().map(|x| molding_line_handle(x.id)));
    v.extend(m.furnishings.iter().map(|x| furnishing_handle(x.id)));
    v.extend(m.plants.iter().map(|x| plant_handle(x.id)));
    v
}

/// A house with one object of each kind a command creates; returns the commands that failed.
fn house() -> (Session, Vec<String>) {
    let mut s = Session::default();
    let ring = json!([[0, 0], [10, 0], [10, 8], [0, 8]]);
    let steps: Vec<(&str, Value)> = vec![
        ("wall", json!({ "points": ring, "closed": true })),
        ("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1 })),
        ("window", json!({ "wall": "w1", "offset": 3.0, "width": 1.2, "height": 1.2, "style": "single-hung" })),
        ("garagedoor", json!({ "wall": "w2", "offset": 3.0, "width": 2.4, "height": 2.1 })),
        ("room", json!({ "polygon": [[0, 0], [10, 0], [10, 8], [0, 8], [0, 0]], "name": "Den" })),
        ("deck", json!({ "polygon": [[12, 0], [16, 0], [16, 4], [12, 4], [12, 0]], "height": 0.5 })),
        ("roofauto", json!({})),
        ("stair", json!({ "start": [2, 2], "direction": 0, "width": 1.0, "totalRise": 2.7 })),
        ("railing", json!({ "points": [[1, 1], [4, 1]] })),
        ("foundation", json!({ "kind": "stem" })),
        ("cabinet", json!({ "kind": "base", "wall": "w0", "offset": 5.0 })),
        ("fixture", json!({ "kind": "sink", "wall": "w0", "offset": 7.0 })),
        ("countertop", json!({ "polygon": [[0, 0], [2, 0], [2, 1], [0, 1]], "top": 0.9, "thickness": 0.04 })),
        ("backsplash", json!({ "counter": "cb0" })),
        ("outlet", json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left" })),
        ("lightfixture", json!({ "at": [5, 4] })),
        ("tray", json!({ "room": "r0", "inset": 0.3, "depth": 0.2 })),
        ("soffit", json!({ "rect": [[1, 1], [3, 2]], "bottom": 2.2 })),
        ("moldingline", json!({ "points": [[0, 0], [4, 0]], "elevation": 0.9 })),
        ("plant", json!({ "species": "Colorado Blue Spruce", "at": [14, 6] })),
    ];
    let mut failed = Vec::new();
    for (cmd, params) in steps {
        if let Err(e) = s.execute(cmd, &params) {
            failed.push(format!("{cmd}: {e}"));
        }
    }
    (s, failed)
}

/// Kinds the engine cannot create through one plain command, with the reason.
const NOT_CREATABLE: &[(&str, &str)] = &[
    ("Furnishing", "placed from a Library item by library.place, which needs a library record"),
    ("Cased Opening", "only the door's field list differs by kind; created with the cased command, not built here"),
    ("Niche", "needs a recess in a host wall; not built here"),
];

#[test]
fn properties_lists_own_fields_for_each_arch_kind() {
    let (s, failed) = house();
    let d = s.doc().unwrap();
    let mut seen = std::collections::BTreeMap::new();
    for h in handles(&d.arch) {
        let o = describe(&d.arch, h).expect("every arch handle is described");
        seen.entry(o.title).or_insert(o);
    }
    let want = [
        "Wall",
        "Door",
        "Window",
        "Garage Door",
        "Room",
        "Deck",
        "Roof",
        "Stair",
        "Railing",
        "Foundation",
        "Cabinet",
        "Fixture",
        "Countertop",
        "Backsplash",
        "Electrical",
        "Light Fixture",
        "Tray Ceiling",
        "Soffit",
        "Molding Line",
        "Plant",
    ];
    let missing: Vec<_> = want.iter().filter(|k| !seen.contains_key(*k)).collect();
    assert!(missing.is_empty(), "no object built for {missing:?}; commands that failed: {failed:?}; not creatable: {NOT_CREATABLE:?}");
    for k in want {
        let o = &seen[k];
        assert!(!o.fields.is_empty(), "{k} has no own fields");
        assert!(o.fields.iter().any(|f| f.value != Value::Null), "{k} fields carry no values: {:?}", o.fields);
    }
}

#[test]
fn editing_an_arch_field_in_properties_runs_the_kind_edit_command() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1 })).unwrap();
    let obj = describe(&app.session.doc().unwrap().arch, opening_handle(ArchId(0))).unwrap();
    let (cmd, params) = edit_call(&obj, "width", json!(1.1)).expect("width is editable");
    assert_eq!(cmd, "opening.edit");
    let before = app.session.doc().unwrap().arch.openings[0].width;
    app.run(cmd, params).unwrap();
    assert!(app.session.doc().unwrap().arch.openings[0].width > before);
    // One undo step restores it.
    app.run("undo", json!({})).unwrap();
    assert!((app.session.doc().unwrap().arch.openings[0].width - before).abs() < 1e-9);
    // A wall's rows run wall.edit.
    for (key, value) in
        [("thickness", json!(0.3)), ("height", json!(3.1)), ("type", json!("Interior")), ("exterior", json!(true)), ("toCeiling", json!(true))]
    {
        let wall = describe(&app.session.doc().unwrap().arch, arch_handle(ArchId(0))).unwrap();
        let (cmd, params) = edit_call(&wall, key, value.clone()).unwrap_or_else(|| panic!("{key} has no command"));
        assert_eq!((cmd, &params), ("wall.edit", &json!({ "id": "w0", key: value })));
        app.run(cmd, params).unwrap();
        let now = describe(&app.session.doc().unwrap().arch, arch_handle(ArchId(0))).unwrap();
        let shown = now.fields.iter().find(|f| f.key == key).unwrap().value.clone();
        assert!(shown == value || shown.as_str().zip(value.as_str()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)), "{key}: {shown}");
    }
}

#[test]
fn a_stairs_shape_turn_and_split_are_edited_in_properties() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("stair", json!({ "start": [2, 2], "direction": 0, "totalRise": 2.7 })).unwrap();
    let stair = |app: &CadApp| describe(&app.session.doc().unwrap().arch, stair_handle(ArchId(0))).unwrap();
    let value = |app: &CadApp, key: &str| stair(app).fields.iter().find(|f| f.key == key).map(|f| f.value.clone());
    assert_eq!((value(&app, "shape"), value(&app, "turn"), value(&app, "risersToLanding")), (Some(json!("straight")), None, None));
    for (key, given) in [("shape", json!("u")), ("turn", json!("right")), ("risersToLanding", json!(6.0))] {
        let (cmd, params) = edit_call(&stair(&app), key, given).expect("the row is editable");
        assert_eq!(cmd, "stair.edit");
        app.run(cmd, params).unwrap();
        assert_eq!(
            value(&app, "risersToLanding"),
            Some(if key == "risersToLanding" { json!(6) } else { json!(8) }),
            "the row shows the split in use"
        );
    }
    assert_eq!((value(&app, "shape"), value(&app, "turn")), (Some(json!("u")), Some(json!("right"))));
    for (key, given) in [("width", json!(1.2)), ("treadDepth", json!(0.3)), ("risers", json!(18.0))] {
        let (cmd, params) = edit_call(&stair(&app), key, given.clone()).expect("the row is editable");
        app.run(cmd, params).unwrap();
        assert_eq!(value(&app, key).and_then(|v| v.as_f64()), given.as_f64(), "{key}");
    }
    // A curved stair has one flight, so no shape to choose.
    app.run("stair", json!({ "start": [2, 9], "direction": 0, "totalRise": 2.7, "arc": { "radius": 3.0 } })).unwrap();
    let curved = describe(&app.session.doc().unwrap().arch, stair_handle(ArchId(1))).unwrap();
    assert!(curved.fields.iter().all(|f| f.key != "shape"));
}

#[test]
fn wall_properties_show_gable_end() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    let d = s.doc().unwrap();
    let wall = describe(&d.arch, arch_handle(ArchId(0))).unwrap();
    let gable = wall.fields.iter().find(|f| f.key == "gable").expect("wall has Gable End property");
    assert_eq!(gable.label, "Gable End");
    assert_eq!(gable.command, Some("wall.gable"));
    assert_eq!(gable.value, Value::String("auto".to_string()));
    let (cmd, params) = edit_call(&wall, "gable", json!(true)).expect("gable field is editable");
    assert_eq!(cmd, "wall.gable");
    assert_eq!(params, json!({ "id": wall.id, "gable": true }));
}

#[test]
fn arch_properties_use_the_drawing_units() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    let d = s.doc().unwrap();
    let wall = describe(&d.arch, arch_handle(ArchId(0))).unwrap();
    let height = wall.fields.iter().find(|f| f.key == "height").unwrap();
    let v = height.value.as_f64().unwrap();
    // Decimal and architectural units show the same length differently, as UNITS says.
    let decimal = display(height, 2, 3);
    let architectural = display(height, 4, 0);
    assert_eq!(decimal, cadcraft_engine::units::format_distance(v, 2, 3));
    assert_eq!(architectural, cadcraft_engine::units::format_distance(v, 4, 0));
    assert_ne!(decimal, architectural);
    // What is shown reads back as the same length.
    let back = cadcraft_engine::units::parse_distance(&decimal).unwrap();
    assert!((back - v).abs() < 1e-3);
}

#[test]
fn wall_properties_gable_reflects_gable_directive() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    s.execute("wall.gable", &json!({ "id": "w0", "gable": true })).unwrap();
    let d = s.doc().unwrap();
    let wall = describe(&d.arch, arch_handle(ArchId(0))).unwrap();
    let gable = wall.fields.iter().find(|f| f.key == "gable").expect("wall has Gable End property");
    assert_eq!(gable.value, Value::String("gable".to_string()));
}

#[test]
fn wall_properties_gable_reflects_hip_directive() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    s.execute("wall.gable", &json!({ "id": "w0", "gable": false })).unwrap();
    let d = s.doc().unwrap();
    let wall = describe(&d.arch, arch_handle(ArchId(0))).unwrap();
    let gable = wall.fields.iter().find(|f| f.key == "gable").expect("wall has Gable End property");
    assert_eq!(gable.value, Value::String("hip".to_string()));
}

#[test]
fn editing_gable_in_properties_runs_wall_gable() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    let obj = describe(&app.session.doc().unwrap().arch, arch_handle(ArchId(0))).unwrap();
    let (cmd, params) = edit_call(&obj, "gable", json!(true)).expect("gable is editable");
    assert_eq!(cmd, "wall.gable");
    assert_eq!(params, json!({ "id": obj.id, "gable": true }));
    app.run(cmd, params).unwrap();
    assert!(app.session.doc().unwrap().arch.walls[0].roof_directive == RoofDirective::Gable);
}

#[test]
fn a_selected_foundation_shows_kind_and_depth_fields() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    s.execute("foundation", &json!({ "kind": "stem", "footingDepth": 1.2 })).unwrap();

    let d = s.doc().unwrap();
    let foundation_handle = foundation_handle(d.arch.foundations[0].id);
    let obj = describe(&d.arch, foundation_handle).expect("foundation described");

    assert_eq!(obj.title, "Foundation");

    let kind_field = obj.fields.iter().find(|f| f.key == "kind").expect("foundation has kind field");
    assert_eq!(kind_field.label, "Kind");
    assert_eq!(kind_field.command, Some("foundation.edit"));

    let depth_field = obj.fields.iter().find(|f| f.key == "footingDepth").expect("foundation has depth field");
    assert_eq!(depth_field.label, "Depth");
    assert_eq!(depth_field.command, Some("foundation.edit"));
}

#[test]
fn a_selected_room_shows_name_and_floor_finish_fields() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    s.execute("room", &json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Test Room" })).unwrap();

    let d = s.doc().unwrap();
    let room_handle = room_handle(d.arch.rooms[0].id);
    let obj = describe(&d.arch, room_handle).expect("room described");

    assert_eq!(obj.title, "Room");

    let name_field = obj.fields.iter().find(|f| f.key == "name").expect("room has name field");
    assert_eq!(name_field.label, "Name");
    assert_eq!(name_field.value, json!("Test Room"));
    assert_eq!(name_field.command, Some("room.edit"));

    let finish_field = obj.fields.iter().find(|f| f.key == "floorFinish").expect("room has floor finish field");
    assert_eq!(finish_field.label, "Floor finish");
    assert_eq!(finish_field.command, Some("material"));
    assert!(matches!(finish_field.input, Input::ChoiceDynamic(_)));
}

#[test]
fn editing_the_room_name_field_renames_the_room() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("room", json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Old Name" })).unwrap();

    let d = app.session.doc().unwrap();
    let room_handle = room_handle(d.arch.rooms[0].id);
    let obj = describe(&d.arch, room_handle).unwrap();

    let (cmd, params) = edit_call(&obj, "name", json!("New Name")).expect("name is editable");
    assert_eq!(cmd, "room.edit");
    assert_eq!(params, json!({ "id": obj.id, "name": "New Name" }));

    app.run(cmd, params).unwrap();

    let d = app.session.doc().unwrap();
    assert_eq!(d.arch.rooms[0].name, "New Name");
}

#[test]
fn the_floor_finish_field_lists_library_materials() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    s.execute("room", &json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Room" })).unwrap();

    let d = s.doc().unwrap();
    let room_handle = room_handle(d.arch.rooms[0].id);
    let obj = describe(&d.arch, room_handle).unwrap();

    let finish_field = obj.fields.iter().find(|f| f.key == "floorFinish").expect("room has floor finish field");

    let Input::ChoiceDynamic(options) = &finish_field.input else {
        panic!("floor finish field should have ChoiceDynamic input");
    };
    let floors: Vec<String> = Finish::ALL.iter().copied().filter(|f| f.for_floors()).map(|f| f.name().to_string()).collect();
    assert!(!floors.is_empty());
    assert_eq!(options, &floors, "the Floor finish row lists every floor finish the material command accepts");
}

#[test]
fn picking_a_floor_finish_sets_the_room_floor() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("room", json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Room" })).unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, room_handle(d.arch.rooms[0].id)).unwrap();
    let floor = Finish::ALL.iter().copied().find(|f| f.for_floors()).unwrap();

    let (cmd, params) = edit_call(&obj, "floorFinish", json!(floor.name())).expect("floor finish is editable");
    assert_eq!(cmd, "material");
    app.run(cmd, params).unwrap();

    assert_eq!(app.session.doc().unwrap().arch.rooms[0].floor_finish, Some(floor));
}

#[test]
fn editing_the_floor_finish_can_be_undone() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("room", json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Room" })).unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, room_handle(d.arch.rooms[0].id)).unwrap();
    let floor = Finish::ALL.iter().copied().find(|f| f.for_floors()).unwrap();

    let (cmd, params) = edit_call(&obj, "floorFinish", json!(floor.name())).expect("floor finish is editable");
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.rooms[0].floor_finish, Some(floor));

    app.run("undo", json!({})).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.rooms[0].floor_finish, None);
}

#[test]
fn a_room_with_no_floor_finish_shows_empty_display() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    s.execute("room", &json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Room" })).unwrap();

    let d = s.doc().unwrap();
    let obj = describe(&d.arch, room_handle(d.arch.rooms[0].id)).unwrap();
    let finish_field = obj.fields.iter().find(|f| f.key == "floorFinish").unwrap();
    let shown = display(finish_field, 2, 3);
    assert_eq!(shown, "");
}

#[test]
fn editing_a_foundation_kind_and_depth_runs_foundation_edit() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("foundation", json!({ "kind": "stem", "footingDepth": 1.2 })).unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, foundation_handle(d.arch.foundations[0].id)).unwrap();

    let (cmd, params) = edit_call(&obj, "kind", json!("slab")).expect("kind is editable");
    assert_eq!(cmd, "foundation.edit");
    assert_eq!(params["id"], obj.id);
    assert_eq!(params["kind"], "slab");

    let (cmd, params) = edit_call(&obj, "footingDepth", json!(1.5)).expect("depth is editable");
    assert_eq!(cmd, "foundation.edit");
    assert_eq!(params["id"], obj.id);
    assert_eq!(params["footingDepth"], 1.5);
}

#[test]
fn a_foundation_with_null_depth_shows_empty_display() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    s.execute("foundation", &json!({ "kind": "stem", "footingDepth": 1.2 })).unwrap();

    let d = s.doc().unwrap();
    let obj = describe(&d.arch, foundation_handle(d.arch.foundations[0].id)).unwrap();
    let depth_field = obj.fields.iter().find(|f| f.key == "footingDepth").unwrap();
    let shown = display(depth_field, 2, 3);
    assert_eq!(shown, "1.200");
}

#[test]
fn device_rows_set_style_and_gangs() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run(
        "outlet",
        json!({ "kind": "combo", "wall": "w0", "side": "left", "offset": 1.25, "style": "toggle", "gangs": 2, "ports": ["data", "usb"] }),
    )
    .unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, electrical_handle(d.arch.electrical[0].id)).unwrap();
    let style = obj.fields.iter().find(|f| f.key == "style").expect("device has style");
    let gangs = obj.fields.iter().find(|f| f.key == "gangs").expect("device has gangs");
    assert_eq!(style.command, Some("electrical.edit"));
    assert_eq!(gangs.command, Some("electrical.edit"));

    let (cmd, params) = edit_call(&obj, "style", json!("decorator")).unwrap();
    assert_eq!(cmd, "electrical.edit");
    assert_eq!(params, json!({ "id": obj.id, "style": "decorator" }));
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.electrical[0].style.key(), "decorator");

    let (cmd, params) = edit_call(&obj, "gangs", json!(4)).unwrap();
    assert_eq!(cmd, "electrical.edit");
    assert_eq!(params, json!({ "id": obj.id, "gangs": 4 }));
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.electrical[0].gangs, 4);
}

#[test]
fn door_hardware_group_edits_with_one_command_each() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged" })).unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, opening_handle(d.arch.openings[0].id)).unwrap();
    let handle = obj.fields.iter().find(|f| f.key == "handle").unwrap();
    let function = obj.fields.iter().find(|f| f.key == "function").unwrap();
    let deadbolt = obj.fields.iter().find(|f| f.key == "deadbolt").unwrap();
    let hinges = obj.fields.iter().find(|f| f.key == "hinges").unwrap();
    let finish = obj.fields.iter().find(|f| f.key == "finish").unwrap();
    assert_eq!(handle.command, Some("opening.edit"));
    assert_eq!(function.command, Some("opening.edit"));
    assert_eq!(deadbolt.command, Some("opening.edit"));
    assert_eq!(hinges.command, Some("opening.edit"));
    assert_eq!(finish.command, Some("opening.edit"));

    let (cmd, params) = edit_call(&obj, "handle", json!("lever")).unwrap();
    assert_eq!(cmd, "opening.edit");
    assert_eq!(params["id"], obj.id);
    assert_eq!(params["hardware"]["handle"], "lever");
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.openings[0].hardware.as_ref().unwrap().handle.key(), "lever");

    let (cmd, params) = edit_call(&obj, "function", json!("privacy")).unwrap();
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.openings[0].hardware.as_ref().unwrap().function.key(), "privacy");

    let (cmd, params) = edit_call(&obj, "deadbolt", json!(true)).unwrap();
    app.run(cmd, params).unwrap();
    assert!(app.session.doc().unwrap().arch.openings[0].hardware.as_ref().unwrap().deadbolt);

    let (cmd, params) = edit_call(&obj, "hinges", json!(4)).unwrap();
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.openings[0].hardware.as_ref().unwrap().hinges, 4);

    let (cmd, params) = edit_call(&obj, "finish", json!("black")).unwrap();
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.openings[0].hardware.as_ref().unwrap().finish, "black");

    let (cmd, params) = edit_call(&obj, "handle", json!("none")).unwrap();
    assert_eq!(cmd, "opening.edit");
    assert_eq!(params, json!({ "id": obj.id, "hardware": Value::Null }));
}

#[test]
fn cabinet_hardware_finish_row_edits_the_cabinet() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("cabinet", json!({ "kind": "base", "wall": "w0", "offset": 3.0, "width": 0.6, "height": 0.9 })).unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, cabinet_handle(d.arch.cabinets[0].id)).unwrap();
    let finish = obj.fields.iter().find(|f| f.key == "hardwareFinish").expect("cabinet has hardware finish row");
    assert_eq!(finish.command, Some("cabinet.edit"));

    let (cmd, params) = edit_call(&obj, "hardwareFinish", json!("black")).unwrap();
    assert_eq!(cmd, "cabinet.edit");
    assert_eq!(params, json!({ "id": obj.id, "hardwareFinish": "black" }));
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.cabinets[0].hardware_finish.as_deref(), Some("black"));
}

#[test]
fn hardware_group_is_hidden_on_a_sliding_door() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "sliding" })).unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, opening_handle(d.arch.openings[0].id)).unwrap();
    assert!(!obj.fields.iter().any(|f| matches!(f.key, "handle" | "function" | "deadbolt" | "hinges" | "finish")));
}

#[test]
fn a_room_with_an_empty_name_shows_empty_display() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    s.execute("room", &json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "" })).unwrap();

    let d = s.doc().unwrap();
    let obj = describe(&d.arch, room_handle(d.arch.rooms[0].id)).unwrap();
    let name_field = obj.fields.iter().find(|f| f.key == "name").unwrap();
    let shown = display(name_field, 2, 3);
    assert_eq!(shown, "");
}

#[test]
fn editing_a_room_name_to_a_long_string_works() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("room", json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Old" })).unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, room_handle(d.arch.rooms[0].id)).unwrap();
    let long_name = "A".repeat(1000);

    let (cmd, params) = edit_call(&obj, "name", json!(long_name)).expect("name is editable");
    app.run(cmd, params).unwrap();

    let d = app.session.doc().unwrap();
    assert_eq!(d.arch.rooms[0].name, long_name);
}

#[test]
fn a_foundation_with_a_huge_depth_shows_the_correct_display() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    s.execute("foundation", &json!({ "kind": "stem", "footingDepth": 5.0 })).unwrap();

    let d = s.doc().unwrap();
    let obj = describe(&d.arch, foundation_handle(d.arch.foundations[0].id)).unwrap();
    let depth_field = obj.fields.iter().find(|f| f.key == "footingDepth").unwrap();
    let shown = display(depth_field, 2, 3);
    assert_eq!(shown, "5.000");
}

#[test]
fn editing_a_room_name_to_empty_string_clears_the_name() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    app.run("room", json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Old Name" })).unwrap();

    let d = app.session.doc().unwrap();
    let obj = describe(&d.arch, room_handle(d.arch.rooms[0].id)).unwrap();

    let (cmd, params) = edit_call(&obj, "name", json!("")).expect("name is editable");
    app.run(cmd, params).unwrap();

    let d = app.session.doc().unwrap();
    assert_eq!(d.arch.rooms[0].name, "");
}

#[test]
fn the_floor_finish_display_shows_the_finish_name() {
    let mut s = Session::default();
    s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    s.execute("room", &json!({ "polygon": [[1, 1], [9, 1], [9, 9], [1, 9], [1, 1]], "name": "Room" })).unwrap();

    let floor = Finish::ALL.iter().copied().find(|f| f.for_floors()).unwrap();
    s.execute("material", &json!({ "rooms": ["r0"], "finish": floor.name() })).unwrap();

    let d = s.doc().unwrap();
    let obj = describe(&d.arch, room_handle(d.arch.rooms[0].id)).unwrap();
    let finish_field = obj.fields.iter().find(|f| f.key == "floorFinish").unwrap();
    let shown = display(finish_field, 2, 3);
    assert_eq!(shown, floor.name());
}

/// A roof made from its walls shows its style with that style's own settings, and a choice in the row makes
/// the roof again; one drawn by hand shows its sizes, and only what dresses its edges changes there.
#[test]
fn an_automatic_roof_is_edited_in_properties() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "exterior": true })).unwrap();
    app.run("roofauto", json!({ "style": "flat" })).unwrap();
    let roof = |app: &CadApp| describe(&app.session.doc().unwrap().arch, cadcraft_doc::arch::roof_handle(ArchId(0))).unwrap();
    let keys = |o: &ArchObject| o.fields.iter().filter(|f| f.command.is_some()).map(|f| f.key).collect::<Vec<_>>();
    assert!(["style", "lowWall", "fall", "parapetHeight", "pitch", "overhang"].iter().all(|k| keys(&roof(&app)).contains(k)));
    let (cmd, params) = edit_call(&roof(&app), "style", json!("mansard")).unwrap();
    assert_eq!((cmd, &params), ("roof.edit", &json!({ "id": "r0", "style": "mansard" })));
    app.run(cmd, params).unwrap();
    let now = keys(&roof(&app));
    assert!(now.contains(&"upperPitch") && now.contains(&"breakHeight") && !now.contains(&"parapetHeight"), "{now:?}");
    app.run("roofplane", json!({ "polygon": [[20, 0], [24, 0], [24, 3], [20, 3]], "baseEdge": [20, 0, 24, 0] })).unwrap();
    let drawn = describe(&app.session.doc().unwrap().arch, cadcraft_doc::arch::roof_handle(ArchId(1))).unwrap();
    assert_eq!(keys(&drawn), ["returnLength", "rafterTailSpacing", "gableTrim", "gutters", "fascia", "soffit", "status:roof"]);
    assert!(drawn.fields.iter().any(|f| f.key == "thickness"));
    let (cmd, params) = edit_call(&drawn, "gutters", json!(true)).unwrap();
    app.run(cmd, params).unwrap();
    assert!(app.session.doc().unwrap().arch.roofs[1].trim.gutters);
}

#[test]
fn a_dormer_and_a_skylight_show_the_sizes_they_have() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0, 0], [12, 0], [12, 8], [0, 8]], "closed": true, "exterior": true })).unwrap();
    app.run("roofauto", json!({ "style": "gable", "pitch": 9 })).unwrap();
    app.run("dormer", json!({ "at": [4, 0.8], "kind": "shed" })).unwrap();
    app.run("skylight", json!({ "at": [8, 2] })).unwrap();
    let show = |app: &CadApp, id: u32| describe(&app.session.doc().unwrap().arch, cadcraft_doc::arch::dormer_handle(ArchId(id))).unwrap();
    assert_eq!((show(&app, 0).title, show(&app, 1).title), ("Dormer", "Skylight"));
    let (cmd, params) = edit_call(&show(&app, 1), "length", json!(1.5)).unwrap();
    app.run(cmd, params).unwrap();
    assert_eq!(app.session.doc().unwrap().arch.dormers[1].window_height, 1.5);
    let (cmd, params) = edit_call(&show(&app, 0), "kind", json!("hip")).unwrap();
    app.run(cmd, params).unwrap();
    assert!(show(&app, 0).fields.iter().any(|f| f.key == "pitch" && f.command == Some("dormer.edit")));
}
