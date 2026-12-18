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

/// A present `mark` that is not a string is refused and adds no opening.
#[test]
fn mark_must_be_a_string_and_changes_nothing() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    let bad = [json!(5), json!(true), json!([]), json!({})];
    for (i, mark) in bad.into_iter().enumerate() {
        let e = s.execute("door", &json!({"wall": "w0", "offset": 2.0 + i as f64, "width": 0.9, "mark": mark.clone()})).unwrap_err();
        let msg = format!("{e}");
        assert!(msg.contains("mark"), "`{mark}` refusal names the param: {msg}");
        assert_eq!(s.doc().expect("doc").arch_revision, before, "`{mark}` changes nothing");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "`{mark}` adds an opening");
    }
}

/// A mark sets the type, then an explicit field overrides only that field.
#[test]
fn mark_and_field_override_in_order() {
    let mut s = walls();
    let first = s
        .execute("window", &json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "operation": "double-hung", "sashes": 2}))
        .expect("a double-hung window");
    let second = s
        .execute(
            "window",
            &json!({
                "wall": "w1",
                "offset": 5.0,
                "width": 1.2,
                "height": 1.2,
                "sill": 0.9,
                "mark": mark_of(&first),
                "sashes": 3
            }),
        )
        .expect("a window placed by mark plus a field");
    assert_eq!(row(&second)["mark"], row(&first)["mark"], "the mark still fixes the operation");
    assert_eq!(row(&second)["operation"], json!("double-hung"), "the mark still fixes the operation");
    assert_eq!(row(&second)["sashes"], json!(3), "the explicit field overrides only sashes");
}

/// A window placed with only an operation keeps the default type's sash count.
#[test]
fn a_window_with_only_an_operation_keeps_its_sashes() {
    let mut s = walls();
    let r = s
        .execute("window", &json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "operation": "double-hung"}))
        .expect("a window with only an operation");
    let placed = row(&r);
    assert_eq!(placed["operation"], json!("double-hung"), "the operation is stored: {placed}");
    assert_eq!(placed["sashes"], json!(2), "the default sash count is kept: {placed}");
}

/// `styleNumber` is bounded like the other digit-derived counts: 1 and 99 pass, 0 and 100 refuse.
#[test]
fn style_number_boundaries_are_refused_outside() {
    let mut s = walls();
    s.execute("window", &json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "styleNumber": 1})).expect("styleNumber 1");
    s.execute("window", &json!({"wall": "w1", "offset": 5.0, "width": 1.2, "height": 1.2, "sill": 0.9, "styleNumber": 99})).expect("styleNumber 99");
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 2, "the two boundary values placed");

    let before = s.doc().expect("doc").arch_revision;
    for n in [0, 100] {
        let e = s.execute("window", &json!({"wall": "w1", "offset": 8.0, "width": 1.2, "height": 1.2, "sill": 0.9, "styleNumber": n})).unwrap_err();
        let msg = format!("{e}");
        assert!(msg.contains("styleNumber"), "`styleNumber` {n} names the param: {msg}");
        assert_eq!(s.doc().expect("doc").arch_revision, before, "`styleNumber` {n} changes nothing");
        assert_eq!(s.doc().expect("doc").arch.openings.len(), 2, "`styleNumber` {n} adds an opening");
    }
}

/// A 200-character label is accepted exactly at the stated cap and stored unchanged.
#[test]
fn a_label_of_exactly_200_characters_is_stored() {
    let mut s = walls();
    let label = "x".repeat(200);
    s.execute("door", &json!({"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.1, "label": label.clone()}))
        .expect("a door with a maximum-length label");
    assert_eq!(s.doc().expect("doc").arch.openings[0].label.as_deref(), Some(label.as_str()));
}

/// A garage door takes only its overhead operation; a swing operation is refused by digit 2.
#[test]
fn garagedoor_refuses_a_non_overhead_operation() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("garagedoor", &json!({"wall": "w0", "offset": 2.0, "operation": "swing"})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("digit 2"), "the refusal names the digit: {msg}");
    assert!(msg.contains("swing"), "the refusal names the operation: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    assert!(s.doc().expect("doc").arch.openings.is_empty(), "a refusal adds no garage door");
}

#[test]
fn empty_label_is_stored_and_changes_no_geometry() {
    let mut s = walls();
    s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1, "label": ""})).expect("empty label");
    let d = s.doc().expect("doc");
    assert_eq!(d.arch.openings[0].label.as_deref(), Some(""), "the empty string is a valid label");
    assert_eq!((d.arch.openings[0].width, d.arch.openings[0].height), (0.9, 2.1), "the label changes no geometry");
}

#[test]
fn empty_mark_is_refused_at_the_letter_and_changes_nothing() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "mark": ""})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("mark"), "the refusal names the param: {msg}");
    assert!(msg.contains("digit 0"), "an empty mark is refused at digit 0: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    assert!(s.doc().expect("doc").arch.openings.is_empty(), "a refusal adds no opening");
}

#[test]
fn garagedoor_takes_overhead_operation_and_its_mark_round_trips() {
    let mut s = walls();
    let first = s
        .execute("garagedoor", &json!({"wall": "w0", "offset": 2.0, "width": 2.4, "height": 2.1, "operation": "overhead", "leaves": 2}))
        .expect("a garage door placed by fields");
    assert_eq!(row(&first)["operation"], json!("overhead"), "the operation is reported: {first}");
    assert_eq!(row(&first)["leaves"], json!(2), "the leaf count is reported: {first}");
    let mark = mark_of(&first);
    assert!(mark.starts_with('D'), "a garage door mark starts with D: {mark}");

    let second = s
        .execute("garagedoor", &json!({"wall": "w0", "offset": 6.0, "width": 2.4, "height": 2.1, "mark": mark}))
        .expect("a garage door placed by mark");
    assert_eq!(row(&second)["operation"], row(&first)["operation"], "the mark carries the operation");
    assert_eq!(row(&second)["leaves"], row(&first)["leaves"], "the mark carries the leaf count");
}

#[test]
fn window_projection_params_refuse_out_of_range_without_changing_the_drawing() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    for (key, value) in [("projectionDepth", json!(0.2)), ("sideAngle", json!(61.0))] {
        let mut p = json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9});
        if let Some(m) = p.as_object_mut() {
            m.insert(key.to_string(), value);
        }
        let e = s.execute("window", &p).unwrap_err();
        let msg = format!("{e}");
        assert!(msg.contains(key), "`{key}` refusal names the param: {msg}");
        assert_eq!(s.doc().expect("doc").arch_revision, before, "`{key}` changes nothing");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "`{key}` adds an opening");
    }
}

#[test]
fn explicit_window_fields_keep_the_requested_mark() {
    let mut s = walls();
    let first = s
        .execute("window", &json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "operation": "double-hung", "sashes": 2}))
        .expect("a double-hung window");
    let mark = mark_of(&first);
    let mark_value = json!(mark.as_str());
    let second = s
        .execute("window", &json!({"wall": "w1", "offset": 5.0, "width": 1.2, "height": 1.2, "sill": 0.9, "mark": mark, "sashes": 3}))
        .expect("a window placed by mark plus a field");
    assert_eq!(row(&second)["mark"], mark_value, "the requested mark fixes the operation in the reply");
    assert_eq!(row(&second)["operation"], json!("double-hung"), "the explicit field overrides only sashes");
    assert_eq!(row(&second)["sashes"], json!(3), "the explicit sashes count is stored");
}

#[test]
fn two_leaf_overhead_garage_door_mark_round_trips() {
    let mut s = walls();
    let first = s
        .execute("garagedoor", &json!({"wall": "w0", "offset": 2.0, "width": 2.4, "height": 2.1, "operation": "overhead", "leaves": 2}))
        .expect("a two-leaf overhead garage door");
    let mark = mark_of(&first);
    let mark_value = json!(mark.as_str());
    assert!(mark.starts_with('D'), "a garage door mark starts with D: {mark}");
    let second = s
        .execute("garagedoor", &json!({"wall": "w0", "offset": 6.0, "width": 2.4, "height": 2.1, "mark": mark}))
        .expect("a garage door placed by mark");
    assert_eq!(row(&second)["mark"], mark_value, "the mark round trips");
    assert_eq!(row(&second)["operation"], json!("overhead"), "the mark carries the operation");
    assert_eq!(row(&second)["leaves"], json!(2), "the mark carries the leaf count");
}

#[test]
fn a_default_hardware_does_not_reach_an_explicit_sliding_style() {
    let mut s = walls();
    s.execute(
        "door",
        &json!({"wall": "w0", "offset": 1.0, "width": 1.5, "style": "hinged double", "hardware": {"handle": "knob", "function": "privacy"}}),
    )
    .expect("a hinged double door with hardware");
    s.execute("arch.default", &json!({"id": "o0"})).expect("capture the default");
    let sliding = s.execute("door", &json!({"wall": "w0", "offset": 6.0, "style": "sliding"})).expect("a sliding door from the default");
    assert!(row(&sliding)["operation"].is_string(), "the sliding door replies with its operation: {sliding}");
    let d = s.doc().expect("doc");
    assert!(d.arch.openings[0].hardware.is_some(), "the first door keeps its hardware");
    assert!(d.arch.openings[1].hardware.is_none(), "a default's hardware never reaches an explicit sliding style");
}

#[test]
fn garage_overhead_mark_with_a_bad_location_digit_is_refused() {
    let mut s = walls();
    let first = s
        .execute("garagedoor", &json!({"wall": "w0", "offset": 2.0, "width": 2.4, "height": 2.1, "operation": "overhead", "leaves": 2}))
        .expect("a two-leaf overhead garage door");
    let mark = mark_of(&first);
    let mut bad = mark.clone();
    bad.replace_range(1..2, "9");

    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("garagedoor", &json!({"wall": "w0", "offset": 6.0, "width": 2.4, "height": 2.1, "mark": bad})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("digit 1") || msg.contains("location"), "the bad location digit names itself: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a bad location digit changes nothing");
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 1, "a bad location digit adds no garage door");
}

#[test]
fn window_projection_fields_are_stored_on_the_opening() {
    let mut s = walls();
    s.execute("window", &json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "projectionDepth": 0.8, "sideAngle": 45.0}))
        .expect("a projecting window");
    let row = row(&s.execute("arch.inspect", &json!({"openings": true})).expect("inspect"));
    assert!(row["mark"].as_str().is_some_and(|m| m.starts_with('W')), "the window still carries a mark");
    let o = &s.doc().expect("doc").arch.openings[0];
    match o.opening_type() {
        cadcraft_doc::arch::opening_type::OpeningType::Window(wt) => {
            assert!((wt.projection_depth - 0.8).abs() < 1e-12, "projection depth {}", wt.projection_depth);
            assert!((wt.side_angle - 45.0).abs() < 1e-12, "side angle {}", wt.side_angle);
        }
        _ => assert!(false, "the opening stores a window type"),
    }
}

#[test]
fn door_leaf_and_style_number_round_trip_through_a_mark() {
    let mut s = walls();
    let first = s
        .execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 1.5, "leaves": 3, "styleNumber": 7}))
        .expect("a door with explicit leaf and style-number fields");
    assert_eq!(row(&first)["leaves"], json!(3), "the leaf count is reported");
    let mark = mark_of(&first);
    let second = s.execute("door", &json!({"wall": "w0", "offset": 5.0, "width": 1.5, "mark": mark})).expect("the same door from its mark");
    assert_eq!(row(&second)["leaves"], json!(3), "the mark carries the leaf count");
    let d = s.doc().expect("doc");
    match d.arch.openings[1].opening_type() {
        cadcraft_doc::arch::opening_type::OpeningType::Door(dt) => assert_eq!(dt.style_no, 7, "the mark carries the style number"),
        _ => assert!(false, "the second opening stores a door type"),
    }
}

/// A type param given as `null` is absent: the kind default is placed and no label is stored.
#[test]
fn a_null_type_param_is_treated_as_absent() {
    let mut s = walls();
    let plain = s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1})).expect("a plain door");
    let nulls = s
        .execute(
            "door",
            &json!({"wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1, "operation": null, "leaves": null, "leaf": null,
                    "styleNumber": null, "label": null, "mark": null}),
        )
        .expect("a door with every type param null");
    assert_eq!(row(&nulls)["mark"], row(&plain)["mark"], "a null type param places the kind default");
    let d = s.doc().expect("doc");
    assert_eq!(d.arch.openings[1].style, "hinged", "the kind default style is stored");
    assert!(d.arch.openings[1].label.is_none(), "a null label stores none");
    assert_eq!(d.arch.openings.len(), 2, "both doors are placed");
}

/// A type param that is neither a name nor an integer is refused naming the param and changes nothing.
#[test]
fn a_type_param_of_the_wrong_shape_is_refused_by_its_name() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    for (key, value) in [("operation", json!(6)), ("leaves", json!(10)), ("leaf", json!("roman")), ("styleNumber", json!("7"))] {
        let mut p = json!({"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.1});
        p.as_object_mut().expect("an object").insert(key.to_string(), value);
        let e = s.execute("door", &p).unwrap_err();
        let msg = format!("{e}");
        assert!(msg.contains(key), "`{key}` refusal names the param: {msg}");
        assert_eq!(s.doc().expect("doc").arch_revision, before, "`{key}` changes nothing");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "`{key}` adds an opening");
    }
    // `oblique` is a name no projection table holds; every value here is neither a name of the
    // table nor an integer of the stated kind.
    for (key, value) in [
        ("operation", json!(6)),
        ("sashes", json!(0)),
        ("projection", json!("oblique")),
        ("projectionDepth", json!("0.8")),
        ("sideAngle", json!(true)),
    ] {
        let mut p = json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9});
        p.as_object_mut().expect("an object").insert(key.to_string(), value);
        let e = s.execute("window", &p).unwrap_err();
        let msg = format!("{e}");
        assert!(msg.contains(key), "`{key}` refusal names the param: {msg}");
        assert_eq!(s.doc().expect("doc").arch_revision, before, "`{key}` changes nothing");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "`{key}` adds an opening");
    }
}

/// A window mark on a garage door is refused at digit 0, and the window stays the only opening.
#[test]
fn a_window_mark_on_a_garage_door_is_refused_at_the_letter() {
    let mut s = walls();
    let w = s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9})).expect("a window");
    let mark = mark_of(&w);
    assert!(mark.starts_with('W'), "a window mark starts with W: {mark}");
    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("garagedoor", &json!({"wall": "w0", "offset": 6.0, "width": 2.4, "height": 2.1, "mark": mark})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("digit 0"), "a window mark on a garage door is refused at digit 0: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 1, "a refusal adds no garage door");
}

/// A mark holds its own digits: one more character is refused and changes nothing.
#[test]
fn a_garage_door_mark_with_a_trailing_digit_is_refused() {
    let mut s = walls();
    let first = s
        .execute("garagedoor", &json!({"wall": "w0", "offset": 2.0, "width": 2.4, "height": 2.1, "operation": "overhead", "leaves": 2}))
        .expect("a two-leaf overhead garage door");
    let mark = mark_of(&first);
    assert!(mark.starts_with('D'), "a garage door mark starts with D: {mark}");
    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("garagedoor", &json!({"wall": "w0", "offset": 6.0, "width": 2.4, "height": 2.1, "mark": format!("{mark}9")})).unwrap_err();
    let msg = format!("{e}");
    assert!(!msg.is_empty(), "a mark with a trailing digit is refused: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    assert_eq!(s.doc().expect("doc").arch.openings.len(), 1, "a refusal adds no garage door");
}

#[test]
fn moving_a_labelled_door_keeps_its_label() {
    let mut s = walls();
    s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1, "label": "Pantry door"})).expect("a labelled door");
    s.execute("arch.opening.move", &json!({"opening": "o0", "offset": 5.0})).expect("move the labelled door");
    let d = s.doc().expect("doc");
    assert_eq!(d.arch.openings[0].label.as_deref(), Some("Pantry door"), "moving an opening keeps its label");
    assert!((d.arch.openings[0].offset - 5.0).abs() < 1e-12, "offset {}", d.arch.openings[0].offset);
}

/// The mark codec is case-sensitive: a mark in the wrong case is not a mark, and it is refused at
/// the letter with the command unchanged.
#[test]
fn a_lowercase_mark_is_refused_at_the_letter_and_changes_nothing() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    let e = s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "mark": "d112101"})).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("digit 0"), "a lowercase mark is refused at the letter: {msg}");
    assert_eq!(s.doc().expect("doc").arch_revision, before, "a refusal changes nothing");
    assert!(s.doc().expect("doc").arch.openings.is_empty(), "a refusal adds no opening");
}

/// A type number outside its stated range is refused naming the param, and nothing changes: the
/// numbers are bounded like the other counts and are never clamped.
#[test]
fn out_of_range_type_numbers_are_refused_and_change_nothing() {
    let mut s = walls();
    let before = s.doc().expect("doc").arch_revision;
    for (key, value) in [("styleNumber", json!(255)), ("projectionDepth", json!(0.0)), ("projectionDepth", json!(2.0)), ("sideAngle", json!(29.0))] {
        let mut p = json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9});
        p.as_object_mut().expect("an object").insert(key.to_string(), value);
        let e = s.execute("window", &p).unwrap_err();
        let msg = format!("{e}");
        assert!(msg.contains(key), "`{key}` refusal names the param: {msg}");
        assert_eq!(s.doc().expect("doc").arch_revision, before, "`{key}` changes nothing");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "`{key}` adds an opening");
    }
}

/// A move keeps a door's type and its label, and undo puts both the offset and the label back: the
/// type is stored on the opening, so the whole edit is one undo step.
#[test]
fn a_move_keeps_the_type_and_undo_puts_the_label_back() {
    let mut s = walls();
    s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1, "operation": "sliding", "leaves": 2, "label": "Pantry"}))
        .expect("a sliding door with a label");
    s.execute("arch.opening.move", &json!({"opening": "o0", "offset": 5.0})).expect("move the door");
    let d = s.doc().expect("doc");
    assert!((d.arch.openings[0].offset - 5.0).abs() < 1e-12, "offset {}", d.arch.openings[0].offset);
    match d.arch.openings[0].opening_type() {
        cadcraft_doc::arch::opening_type::OpeningType::Door(dt) => {
            assert_eq!(dt.leaves, 2, "a move keeps the leaf count");
            assert_eq!(dt.operation.name(), "sliding", "a move keeps the operation");
        }
        _ => assert!(false, "the opening stores a door type"),
    }
    assert!(s.undo().expect("undo").is_some(), "the move is one undo step");
    let d = s.doc().expect("doc");
    assert!((d.arch.openings[0].offset - 1.0).abs() < 1e-12, "offset {}", d.arch.openings[0].offset);
    assert_eq!(d.arch.openings[0].label.as_deref(), Some("Pantry"), "undo restores the label");
}
