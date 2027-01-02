//! After an edit the canvas brings its list of the plan up to date (`rebuild_changed`). With a
//! house in the drawing the result has to be what a full build draws, whatever part of the house
//! the edit changed, or the list has to be left alone for a full build.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use cadcraft_engine::Session;
use cadcraft_engine::doc::{Drawing, Space};
use cadcraft_render::{DisplayList, Options, Updated, build, rebuild_changed};
use serde_json::{Value, json};

const VIEW: f64 = 40.0;

fn opts() -> Options {
    Options { tolerance: 0.005, min_dash: 0.01, view_height: VIEW, on_screen: true, transparency: true, lineweights: true, ..Options::default() }
}

fn full(d: &Drawing) -> DisplayList {
    build(d, &Space::Model, &opts())
}

fn same(got: &DisplayList, want: &DisplayList) -> bool {
    let whole = got.prims == want.prims && got.verts == want.verts && got.tris == want.tris && got.images == want.images;
    whole && got.bounds == want.bounds && (got.truncated, got.undashed) == (want.truncated, want.undashed)
}

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn doc(s: &Session) -> Arc<Drawing> {
    s.state().unwrap().doc.clone()
}

/// Bring the list of `before` up to date with `after` and hold it against a full build.
#[track_caller]
fn check(what: &str, before: &Drawing, after: &Drawing) -> Updated {
    let old = full(before);
    let mut list = old.clone();
    let done = rebuild_changed(&mut list, before, after, &Space::Model, &opts(), VIEW);
    let want = if done == Updated::No { old } else { full(after) };
    assert!(same(&list, &want), "{what}: {done:?}, and the list is not the one a full build makes");
    done
}

/// Run `id` and check the edit, taking it back, and making it again.
#[track_caller]
fn edit(s: &mut Session, id: &str, p: Value) -> Updated {
    let before = doc(s);
    run(s, id, p);
    let after = doc(s);
    let done = check(id, &before, &after);
    check(&format!("{id}, undone"), &after, &before);
    done
}

/// Two storeys of 10 by 8 m: a partition, a door, windows, rooms and dimensions below, walls above.
fn house() -> Session {
    let mut s = Session::new();
    run(&mut s, "new", json!({ "metric": true }));
    let outline = json!([[0, 0], [10, 0], [10, 8], [0, 8]]);
    run(&mut s, "wall", json!({ "points": outline, "closed": true, "thickness": 0.2 }));
    run(&mut s, "wall", json!({ "points": [[5, 0], [5, 8]], "thickness": 0.1 }));
    run(&mut s, "door", json!({ "wall": "w4", "offset": 3.0, "width": 0.9 }));
    run(&mut s, "window", json!({ "wall": "w0", "offset": 2.5, "width": 1.2 }));
    run(&mut s, "roomdetect", json!({}));
    run(&mut s, "dimauto", json!({}));
    run(&mut s, "level", json!({ "name": "Upper", "elevation": 3.0 }));
    run(&mut s, "wall", json!({ "points": outline, "closed": true, "thickness": 0.2, "level": "Upper" }));
    run(&mut s, "level.show", json!({ "level": 0 }));
    run(&mut s, "line", json!({ "points": [[-3, -3], [13, -3], [13, 11]] }));
    run(&mut s, "text", json!({ "at": [1, -2], "height": 0.3, "text": "North street" }));
    run(&mut s, "circle", json!({ "center": [-2, 4], "radius": 0.5 }));
    s
}

/// Objects drawn over a house are taken in without drawing the house again.
#[test]
fn an_edit_of_a_line_keeps_the_plan_of_the_house() {
    let mut s = house();
    let handles = |s: &Session| doc(s).model.handles().into_iter().map(|h| h.hex()).collect::<Vec<_>>();
    assert_eq!(edit(&mut s, "line", json!({ "points": [[1, 1], [4, 6]] })), Updated::Yes);
    let last = handles(&s).last().unwrap().clone();
    assert_eq!(edit(&mut s, "move", json!({ "handles": [last], "delta": [0.5, 0.25] })), Updated::Yes);
    assert_eq!(edit(&mut s, "copy", json!({ "handles": [last], "delta": [1.0, 0.0] })), Updated::Yes);
    // The lowest line is at the edge of all there is.
    let edge = doc(&s).model.iter().find(|e| e.kind.type_name() == "Line").unwrap().handle.hex();
    assert_eq!(edit(&mut s, "erase", json!({ "handles": [edge] })), Updated::Yes);
    run(&mut s, "rectang", json!({ "p1": [-4, 0], "p2": [-3, 1] }));
    let square = handles(&s).last().unwrap().clone();
    assert_eq!(edit(&mut s, "hatch", json!({ "handles": [square], "pattern": "SOLID" })), Updated::Yes);
}

/// Whatever the plan is drawn from: no edit of it may leave the old plan in the list.
#[test]
fn an_edit_of_the_house_never_leaves_the_old_plan() {
    let mut s = house();
    let steps: &[(&str, Value)] = &[
        ("wall", json!({ "points": [[5, 4], [10, 4]], "thickness": 0.1 })),
        ("wall.edit", json!({ "id": "w4", "thickness": 0.25 })),
        ("arch.wall.stretch", json!({ "id": "w9", "end": "end", "to": [9.0, 4.0] })),
        ("opening.edit", json!({ "id": "o1", "width": 1.8 })),
        ("arch.opening.move", json!({ "id": "o0", "offset": 5.0 })),
        ("window", json!({ "wall": "w2", "offset": 3.0, "width": 1.0 })),
        ("room.edit", json!({ "id": "r0", "name": "Kitchen" })),
        ("cabinet", json!({ "kind": "base", "wall": "w3", "offset": 2.0, "width": 0.6 })),
        ("fixture", json!({ "kind": "sink", "at": [2.0, 7.0] })),
        ("stair", json!({ "start": [7.0, 1.0], "direction": 90.0, "width": 1.0, "fromLevel": 0, "toLevel": "Upper" })),
        ("plant", json!({ "species": "Sugar Maple", "at": [-4, 9], "age": 9 })),
        ("elevation", json!({ "side": "south", "name": "South", "at": [0, 20], "scale": 50 })),
        ("level.show", json!({ "level": "Upper" })),
        ("level.show", json!({ "level": 0 })),
        ("planview.open", json!({ "name": "Electrical" })),
        ("planview.close", json!({ "name": "Electrical" })),
        ("layer.set", json!({ "name": "A-WALL", "color": 1 })),
        ("layer.set", json!({ "name": "A-WALL", "on": false })),
        ("opening.delete", json!({ "id": "o1" })),
    ];
    for (id, p) in steps {
        let before = doc(&s);
        let drawn = full(&before);
        let done = edit(&mut s, id, p.clone());
        assert!(!same(&drawn, &full(&doc(&s))), "{id} {p} shows on the plan");
        assert_ne!(done, Updated::Same, "{id} {p}");
    }
    // What stands in the room, moved.
    let mut d = Drawing::clone(&doc(&s));
    let chair = cadcraft_engine::doc::arch::Furnishing { name: "Chair".into(), at: [2.0, 2.0], size: [0.6, 0.6, 0.9], ..Default::default() };
    let id = d.arch.push_furnishing(chair);
    d.touch_arch();
    check("a furnishing", &doc(&s), &d);
    let before = d.clone();
    d.arch.furnishing_mut(id).unwrap().at = [3.0, 2.0];
    d.touch_arch();
    check("a furnishing moved", &before, &d);
}

/// Two edits made from the same drawing count to the same revision of the house, and some edits
/// don't count at all: the house itself is compared.
#[test]
fn the_revision_of_the_house_alone_does_not_tell_that_it_is_the_same() {
    let start = doc(&house());
    let with_wall = |y: f64| {
        let mut d = Drawing::clone(&start);
        d.arch.walls[4].end.y = y;
        d.touch_arch();
        d
    };
    let (a, b) = (with_wall(6.0), with_wall(7.0));
    assert_eq!(a.arch_revision, b.arch_revision);
    assert_eq!(check("another edit of the same wall", &a, &b), Updated::No);
    let mut uncounted = Drawing::clone(&start);
    uncounted.arch.plan_level = Some(1);
    assert_eq!(check("another level", &start, &uncounted), Updated::No);
}

/// A sheet is made in a layout: the plan in model space stays, and its list with it.
#[test]
fn a_new_sheet_leaves_the_plan_as_it_is() {
    let mut s = house();
    run(&mut s, "planview", json!({ "name": "Ground", "level": 0 }));
    let before = doc(&s);
    run(&mut s, "sheet", json!({ "name": "A1", "views": [{ "view": "Ground", "scale": 100 }] }));
    check("sheet", &before, &doc(&s));
    assert!(same(&full(&before), &full(&doc(&s))));
}

/// The plan of the frame follows what the frame is set to, of the house, of a wall and of a room, and what makes a room a
/// garage, which has no joists.
#[test]
fn an_edit_of_the_frame_never_leaves_the_old_plan_of_it() {
    let mut s = house();
    run(&mut s, "framing", json!({ "enabled": true }));
    run(&mut s, "framing.plan", json!({ "level": 0 }));
    let open = doc(&s).arch.plan_views.last().unwrap().name.clone();
    run(&mut s, "planview.open", json!({ "name": open }));
    let steps: &[(&str, Value)] = &[
        ("framing", json!({ "joistSize": "2x8" })),
        ("framing", json!({ "studSpacing": 0.6 })),
        ("wall.framing", json!({ "ids": ["w0"], "studSpacing": 0.3 })),
        ("wall.framing", json!({ "ids": ["w4"], "studSpacing": 0.3, "bearing": true })),
        ("room.framing", json!({ "ids": ["r0"], "joistSpacing": 0.3 })),
        ("room.framing", json!({ "ids": ["r1"], "joistDirection": 0 })),
        ("member", json!({ "on": "w0", "role": "stud", "at": 1.11 })),
        ("member.edit", json!({ "id": "w0/stud@added0", "offset": 0.1 })),
        ("member.delete", json!({ "id": "w0/stud@added0" })),
        ("room.edit", json!({ "id": "r1", "type": "garage" })),
        ("room.edit", json!({ "id": "r1", "type": "other" })),
        ("garagedoor", json!({ "wall": "w0", "offset": 7.5, "width": 2.6, "height": 2.1 })),
        ("wall", json!({ "points": [[2.3, 0], [2.3, 8]], "thickness": 0.1 })),
        ("framing", json!({ "enabled": false })),
    ];
    for (id, p) in steps {
        let drawn = full(&doc(&s));
        let done = edit(&mut s, id, p.clone());
        assert!(!same(&drawn, &full(&doc(&s))), "{id} {p} shows on the plan of the frame");
        assert_eq!(done, Updated::No, "{id} {p}");
    }
}
