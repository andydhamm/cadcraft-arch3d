//! Phase 31: a door, window or garage door takes its type by fields or by a mark, carries a
//! free-text label, and reports the mark and the type in its reply.
//!
//! The marks used here are read out of a reply and fed back in, so no digit table is assumed.

use cadcraft_engine::Session;
use serde_json::{Value, json};

/// A session with a 10 m exterior wall `w0` and a 10 m interior partition `w1`, both 2.4 m tall.
fn walls() -> Session {
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2, "height": 2.4, "exterior": true})).expect("the exterior wall");
    s.execute("wall", &json!({"points": [[0.0, 5.0], [10.0, 5.0]], "thickness": 0.2, "height": 2.4, "exterior": false}))
        .expect("the interior partition");
    s
}

/// The one row a placement command replies with.
fn row(v: &Value) -> Value {
    v["openings"][0].clone()
}

/// The reply's mark of a placed opening, as a string.
fn mark_of(v: &Value) -> String {
    row(v)["mark"].as_str().expect("a mark").to_string()
}

/// Explicit type fields place that type, and a name that is not an operation is refused with the
/// param named (every operation name listed) and adds no opening.
#[test]
fn door_by_fields_places_that_type() {
    let mut s = walls();
    let r = s
        .execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "operation": "sliding", "leaves": 2}))
        .expect("a door placed by its fields");
    let placed = row(&r);
    assert_eq!(placed["operation"], json!("sliding"), "the operation is reported: {placed}");
    assert_eq!(placed["leaves"], json!(2), "the leaf count is reported: {placed}");
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 1, "one opening is placed");

    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("door", &json!({"wall": "w0", "offset": 4.0, "operation": "hinge"})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("operation"), "the refusal names the param: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 1, "a refusal adds no opening");
}

/// A mark read from a door places the same type on the same wall; a door mark on a window is
/// refused at digit 0 (the letter).
#[test]
fn door_by_mark_places_that_type() {
    let mut s = walls();
    let first =
        s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "operation": "sliding", "leaves": 2})).expect("a door by its fields");
    let mark = mark_of(&first);
    let second = s.execute("door", &json!({"wall": "w0", "offset": 4.0, "mark": mark})).expect("a door placed by its mark");
    let a = row(&first);
    let b = row(&second);
    assert_eq!(b["mark"], a["mark"], "the same type gives the same mark");
    assert_eq!(b["operation"], a["operation"], "the mark carries the operation");
    assert_eq!(b["leaves"], a["leaves"], "the mark carries the leaf count");

    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("window", &json!({"wall": "w1", "offset": 4.0, "mark": mark})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("digit 0"), "a door mark on a window is refused at digit 0: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    // The two doors placed above are still there: the refusal added nothing.
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 2, "a refusal adds no opening");
}

/// A mark's location digit that disagrees with the host wall is refused and names that wall.
#[test]
fn a_location_digit_against_the_wall_names_the_wall() {
    let mut s = walls();
    let mark = mark_of(&s.execute("door", &json!({"wall": "w1", "offset": 1.0, "width": 0.9})).expect("a door on the partition"));
    // The mark says the door is inside; w0 is the outside wall, so the call is refused and names it.
    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "mark": mark})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("w0"), "the refusal names the wall: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 1, "a refusal adds no opening");
}

/// An overhead operation belongs to a garage door: `door` refuses it with the digit, the word and
/// the command named, and changes nothing.
#[test]
fn an_overhead_mark_on_door_is_refused() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("door", &json!({"wall": "w0", "offset": 1.0, "operation": "overhead"})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("digit 2"), "the refusal names the digit: {msg}");
    assert!(msg.contains("overhead"), "the refusal names the operation: {msg}");
    assert!(msg.contains("garagedoor"), "the refusal names the command: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    assert!(s.doc().expect("doc").arch.openings.is_empty(), "no opening is added");
}

/// The unknown-style refusal is unchanged, and no opening is added by it.
#[test]
fn an_unknown_style_is_still_refused() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    for (cmd, style) in [("door", "spinning"), ("window", "swivel"), ("garagedoor", "swing-up")] {
        let e = s.execute(cmd, &json!({"wall": "w0", "offset": 2.0, "style": style})).unwrap_err();
        let msg = format!("{e}");
        assert!(msg.contains("unknown style"), "{cmd} {style}: {msg}");
        assert_eq!(s.doc().expect("doc").arch_revision, before, "{cmd} {style} changed nothing");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "{cmd} {style} added an opening");
    }
    // A style the table holds still places, with its stored style name.
    s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "style": "hinged"})).expect("a hinged door");
    assert_eq!(s.doc().expect("doc").arch.openings[0].style, "hinged");
}

/// A label is stored on the opening and changes no geometry, no type and no behaviour; anything
/// that is not a short string is refused.
#[test]
fn label_is_stored_and_changes_nothing() {
    let mut s = walls();
    s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1, "label": "Pantry door"})).expect("a labelled door");
    s.execute("door", &json!({"wall": "w0", "offset": 4.0, "width": 0.9, "height": 2.1})).expect("a plain door");
    let d = s.doc().expect("doc");
    assert_eq!(d.arch.openings[0].label.as_deref(), Some("Pantry door"), "the label is stored on the opening");
    assert_eq!(d.arch.openings[1].label, None, "a door with no label stores none");
    let (a, b) = (&d.arch.openings[0], &d.arch.openings[1]);
    assert_eq!((a.width, a.height, a.style.clone(), a.kind), (b.width, b.height, b.style.clone(), b.kind), "the label changes nothing");
    assert!((a.offset - 1.0).abs() < 1e-12, "offset {}", a.offset);

    let before = s.doc().expect("doc").arch_revision;
    let too_long = "x".repeat(201);
    assert!(s.execute("door", &json!({"wall": "w0", "offset": 6.0, "label": too_long})).is_err(), "a label over 200 characters is refused");
    assert!(s.execute("door", &json!({"wall": "w0", "offset": 8.0, "label": 5})).is_err(), "a label that is not a string is refused");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refused label changes nothing");
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 2, "a refused label adds no opening");
}

/// A default captured from an opening keeps its type and its label, not only the style name, so a
/// door placed from that default comes back as the same type with the same label.
#[test]
fn a_captured_default_keeps_the_type() {
    let mut s = walls();
    let first = s
        .execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 1.5, "style": "hinged double", "label": "Pantry door"}))
        .expect("a labelled double hinged door");
    let r = s.execute("arch.default", &json!({"id": "o0"})).expect("capturing the default");
    assert_eq!(r["kind"], json!("door"));
    assert_eq!(r["default"]["style"], json!("hinged"), "a double default stores the plain type style: {r}");
    assert_eq!(r["default"]["operation"], json!("swing"), "the default carries the operation: {r}");
    assert_eq!(r["default"]["leaves"], json!(2), "the default carries the leaf count: {r}");
    assert_eq!(r["default"]["label"], json!("Pantry door"), "the default carries the label: {r}");

    // Placing from that default gives the same type back.
    let second = s.execute("door", &json!({"wall": "w0", "offset": 6.0, "width": 1.5})).expect("a door from the default");
    assert_eq!(row(&second)["mark"], mark_of(&first), "the same type comes back");
    assert_eq!(row(&second)["operation"], json!("swing"));
    assert_eq!(row(&second)["leaves"], json!(2));
    assert_eq!(s.doc().expect("doc").arch.openings[1].label.as_deref(), Some("Pantry door"), "the label comes back too");

    // A window's default keeps its own type. Two doors are already placed (`o0` and `o1`), so the
    // window on the partition is `o2`.
    let w = s
        .execute("window", &json!({"wall": "w1", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9, "operation": "double-hung", "sashes": 2}))
        .expect("a window");
    let rw = s.execute("arch.default", &json!({"id": "o2"})).expect("capturing the window default");
    assert_eq!(rw["kind"], json!("window"));
    assert_eq!(rw["default"]["operation"], json!("double-hung"), "the window default carries the operation: {rw}");
    assert_eq!(rw["default"]["sashes"], json!(2), "the window default carries the sashes: {rw}");
    let again = s.execute("window", &json!({"wall": "w1", "offset": 6.0, "width": 1.2})).expect("a window from the default");
    assert_eq!(row(&again)["mark"], mark_of(&w), "the window's type comes back");
}

/// Every placement reply carries the mark of the type, the operation, and the leaves of a door or
/// the sashes of a window; two doors of one type on one wall share the mark.
#[test]
fn replies_carry_the_mark() {
    let mut s = walls();
    let door = s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9})).expect("a door");
    let window = s.execute("window", &json!({"wall": "w1", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9})).expect("a window");
    let d = row(&door);
    let w = row(&window);
    assert!(d["mark"].as_str().is_some_and(|m| m.starts_with('D')), "a door mark starts with D: {d}");
    assert!(w["mark"].as_str().is_some_and(|m| m.starts_with('W')), "a window mark starts with W: {w}");
    assert!(d["operation"].is_string(), "the door row names its operation: {d}");
    assert!(d["leaves"].is_number(), "the door row counts its leaves: {d}");
    assert!(w["operation"].is_string(), "the window row names its operation: {w}");
    assert!(w["sashes"].is_number(), "the window row counts its sashes: {w}");

    // The mark is of the type, not of the place: the same type on the same wall repeats it.
    let again = s.execute("door", &json!({"wall": "w0", "offset": 6.0, "width": 0.9})).expect("another door");
    assert_eq!(row(&again)["mark"], d["mark"], "the same type gives the same mark");
}
