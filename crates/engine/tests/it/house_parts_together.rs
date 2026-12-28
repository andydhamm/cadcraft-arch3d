//! Roofs that end at a storey, the frame of the house, garages without wood and the layers of the sheets, all in one house.

use cadcraft_engine::doc::arch::ArchId;
use cadcraft_engine::doc::arch_handle;
use cadcraft_engine::{Input, Session};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A ground floor of 10 by 8 m in two rooms, with a second storey on the 6 m of it in the west.
fn house() -> Session {
    let mut s = Session::new();
    run(&mut s, "new", json!({ "metric": true }));
    run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "exterior": true }));
    run(&mut s, "wall", json!({ "points": [[6, 0], [6, 8]], "thickness": 0.1 }));
    run(&mut s, "roomdetect", json!({}));
    s
}

/// The 3D model kept from edit to edit is the one a fresh program builds.
fn same_as_fresh(s: &mut Session, what: &str) {
    let warm = run(s, "build3d", json!({ "incremental": true, "digest": true }));
    let mut fresh = Session::empty();
    fresh.open_drawing((*s.state().unwrap().doc).clone(), "x", None);
    let cold = run(&mut fresh, "build3d", json!({ "digest": true }));
    for k in ["meshes", "triangles", "bounds", "roofs", "parts", "digest"] {
        assert_eq!(warm[k], cold[k], "{what}: {k}");
    }
}

#[test]
fn a_garage_door_of_the_tool_takes_the_wood_off_once_and_in_its_own_step() {
    for end in [Input::Enter, Input::Cancel] {
        let mut s = house();
        run(&mut s, "material", json!({ "rooms": ["r0", "r1"], "finish": "wood" }));
        let wood = |s: &Session| s.doc().unwrap().arch.rooms.iter().filter(|r| r.floor_finish.is_some()).count();
        assert_eq!(wood(&s), 2);
        let (steps, before) = (s.state().unwrap().undo.len(), s.doc().unwrap().arch.clone());
        s.start("garagedoor").unwrap();
        s.input(Input::Pick(vec![arch_handle(ArchId(1))])).unwrap();
        s.input(Input::Text("3.0".into())).unwrap();
        assert_eq!((s.doc().unwrap().arch.openings.len(), wood(&s)), (1, 1), "{:?}", s.log.last());
        if s.running.is_some() {
            s.input(end).unwrap();
        }
        assert!(s.running.is_none());
        assert_eq!(s.state().unwrap().undo.len(), steps + 1);
        assert_eq!(s.log.iter().filter(|l| l.contains("never wood")).count(), 1, "{:?}", s.log);
        run(&mut s, "undo", json!({}));
        assert!(s.doc().unwrap().arch.rooms == before.rooms && s.doc().unwrap().arch.openings.is_empty());
    }
}

#[test]
fn edits_of_a_framed_house_with_a_storey_leave_nothing_stale() {
    let mut s = house();
    run(&mut s, "level", json!({ "name": "Upper", "elevation": 3.0 }));
    run(&mut s, "wall", json!({ "points": [[0, 0], [6, 0], [6, 8], [0, 8]], "closed": true, "thickness": 0.2, "exterior": true, "level": "Upper" }));
    run(&mut s, "roomdetect", json!({}));
    run(&mut s, "roofauto", json!({ "level": 0 }));
    run(&mut s, "roofauto", json!({ "level": 1 }));
    run(&mut s, "framing", json!({ "show": "house" }));
    same_as_fresh(&mut s, "framed");
    let first = s.doc().unwrap().arch.clone();
    let steps = [
        ("arch.wall.move", json!({ "id": "w1", "distance": 0.5 })),
        ("garagedoor", json!({ "wall": "w1", "offset": 3.0, "width": 2.5 })),
        ("roof.edit", json!({ "id": "r0", "pitch": 40 })),
        ("wall.delete", json!({ "id": "w6" })),
        ("wall", json!({ "points": [[6, 0], [6, 8]], "thickness": 0.2, "exterior": true, "level": "Upper" })),
    ];
    let mut made = 0;
    for (id, p) in &steps {
        if s.execute(id, p).is_ok() {
            made += 1;
            same_as_fresh(&mut s, id);
        }
    }
    assert!(made >= 4, "{made} of the edits were made");
    for _ in 0..made {
        run(&mut s, "undo", json!({}));
        same_as_fresh(&mut s, "undone");
    }
    assert!(s.doc().unwrap().arch == first);
}

/// The frame of the house is on the sheets only where a view shows it, however often the framing plan was open.
#[test]
fn the_framing_plan_leaves_the_sheets_alone() {
    let mut s = house();
    run(&mut s, "framing", json!({ "show": "house" }));
    let look = |s: &Session| -> Vec<(String, bool, bool, u8)> {
        let d = s.doc().unwrap().shown_on(true);
        d.layers
            .iter()
            .filter(|l| !l.name.starts_with("S-FRAM") && l.name != "A-FLOR-FRAM")
            .map(|l| (l.name.clone(), l.on, l.frozen, l.transparency))
            .collect()
    };
    run(&mut s, "planview.open", json!({ "name": "Floor Plan" }));
    let before = look(&s);
    for name in ["Framing Plan", "Roof Framing Plan"] {
        run(&mut s, "planview.open", json!({ "name": name }));
        let now = look(&s);
        assert!(before.iter().all(|l| now.contains(l)), "{name}");
        run(&mut s, "planview.close", json!({ "name": name }));
        let now = look(&s);
        assert!(before.iter().all(|l| now.contains(l)), "{name} closed");
    }
}
