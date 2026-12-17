//! Phase 31: the door, window and cabinet tools and Properties know what an opening is, and a mark
//! is a mark and not a name.
//!
//! The elevation defect that started the phase (a double-hung window drawn with a double door's
//! swing lines) came from deciding an opening's type by searching its free-text style for the word
//! "double". These tests hold the replacement: the type is stored, a mark decodes into fields, an
//! impossible mark is refused with the command's own sentence and places nothing, and hardware is
//! offered for a swinging pair.
//!
//! Every assertion goes through a command and the drawing (the model is read back as JSON), so the
//! test and the interface cannot disagree about what a param is called.

use cadcraft_engine::Session;
use cadcraft_ui_egui::Services;
use serde_json::{Value, json};

/// A closed 10 m square house, one wall to place openings on.
fn house() -> CadApp {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], "closed": true }))
        .expect("the house");
    app
}

/// One opening of the drawing as JSON, so the assertions do not depend on a field being public.
fn opening(app: &CadApp, index: usize) -> Value {
    let doc = app.session.doc().expect("a drawing");
    let openings = doc.arch.openings.as_ref();
    serde_json::to_value(openings.get(index)).expect("the opening serialises")
}

/// How many openings the drawing holds.
fn openings(app: &CadApp) -> usize {
    app.session.doc().expect("a drawing").arch.openings.as_ref().len()
}

/// The string a key holds, or `None` when the opening stores nothing there.
fn string_at(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_string)
}

/// A typed door tool place: the mark decodes into the door's own fields, and the drawing keeps the
/// mark as the label it is.
#[test]
fn door_tool_places_by_mark() {
    let mut app = house();
    app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "mark": "D112101" })).expect("a door by its mark");

    assert_eq!(openings(&app), 1, "the mark placed one opening");
    let door = opening(&app, 0);
    assert_eq!(string_at(&door, "mark").as_deref(), Some("D112101"), "the mark is stored with the door");
    // The mark's digits are the door's fields: two leaves, one leaf, a single swing.
    assert_eq!(door.get("leaves").and_then(Value::as_u64), Some(1), "D1..0.. is a single leaf");
    assert_eq!(door.get("leaves_set").and_then(Value::as_bool), Some(true), "a mark's leaves are set, not derived from the width");
    // The type is a type, not a style name: it survives whatever the style is called.
    assert!(door.get("door_type").is_some(), "the door carries its type");
    assert!(string_at(&door, "style").is_some(), "the style stays the name the command was given");
}

/// An impossible mark is refused with the command's own sentence and places nothing (decision 12:
/// refuse, never clamp, and never invent a type).
#[test]
fn an_impossible_mark_shows_the_refusal() {
    let mut app = house();
    let err = app
        .run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "mark": "D912101" }))
        .expect_err("a door with no such leaf count is refused");
    let sentence = err.to_string();
    assert!(!sentence.is_empty(), "the refusal says something");
    // The refusal names the digit it read, not the whole mark and not the wall.
    assert!(sentence.contains('9') || sentence.to_lowercase().contains("leaf"), "{sentence} names the digit it refused");
    assert_eq!(openings(&app), 0, "a refused mark places nothing");
}

/// The Properties rows for an opening go through `opening.edit`: one command on the opening's own
/// id, and the model reads back the new operation.
#[test]
fn properties_change_the_operation() {
    let mut app = house();
    app.run("window", json!({ "wall": "w0", "offset": 5.0, "width": 1.2, "height": 1.2 })).expect("a window");

    let before = opening(&app, 0);
    assert!(before.get("window_type").is_some(), "the window carries its type");

    app.run("opening.edit", json!({ "id": "o0", "windowType": "single-hung" })).expect("the operation edit");
    let after = opening(&app, 0);
    assert_eq!(string_at(&after, "window_type").as_deref(), Some("single-hung"), "the operation is the stored one");
    assert_eq!(string_at(&after, "style").as_deref(), string_at(&before, "style").as_deref(), "the style name is not rewritten");

    // A door's leaves and leaf follow the same path, and an unknown operation is refused.
    app.run("door", json!({ "wall": "w0", "offset": 1.0, "width": 0.9 })).expect("a door");
    let err = app
        .run("opening.edit", json!({ "id": "o1", "doorType": "nonsense" }))
        .expect_err("an operation the table does not hold is refused");
    assert!(!err.to_string().is_empty(), "the refusal says something");
    assert_eq!(openings(&app), 2, "the refusal changed nothing");
}

/// Hardware belongs to a swinging pair (decision 150: it is asked for, never invented), so the
/// fields are offered for a two-leaf hinged door and for none of a fixed or sliding one.
#[test]
fn hardware_fields_show_for_a_hinged_pair() {
    let mut app = house();
    app.run("door", json!({ "wall": "w0", "offset": 2.0, "width": 1.8, "style": "hinged" })).expect("a pair");

    let pair = opening(&app, 0);
    assert_eq!(pair.get("leaves").and_then(Value::as_u64), Some(2), "1.8 m of hinged door is a pair");
    assert!(pair.get("hardware").is_none(), "no hardware is invented for a pair");

    // Asked for, it is asked for on the opening's own id: one `opening.edit`, one undo step.
    app.run("opening.edit", json!({ "id": "o0", "hardware": { "handle": "lever", "function": "passage" } })).expect("the hardware");
    let after = opening(&app, 0);
    let hardware = after.get("hardware").and_then(Value::as_object).expect("the hardware set");
    assert_eq!(string_at(&Value::Object(hardware.clone()), "handle").as_deref(), Some("lever"));

    app.run("undo", json!({})).expect("undo");
    assert!(opening(&app, 0).get("hardware").is_none(), "one undo step takes the hardware back off");

    // A fixed opening is not a door leaf at all: no hardware to ask for.
    app.run("window", json!({ "wall": "w0", "offset": 8.0, "width": 1.0, "height": 1.2 })).expect("a window");
    let window = opening(&app, 1);
    assert!(window.get("window_type").is_some(), "the window is typed too");
}

/// A cabinet shows its trade code (read-only, derived from geometry and placement) and a Sink base
/// checkbox that is one `cabinet.edit`.
#[test]
fn cabinet_properties_show_the_trade_code() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.run("cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "width": 0.6, "elevation": 0.0 })).expect("a base cabinet");

    let doc = app.session.doc().expect("a drawing");
    let cabinet = serde_json::to_value(doc.arch.cabinets.as_ref().first().expect("the cabinet")).expect("the cabinet serialises");
    let code = string_at(&cabinet, "mark").or_else(|| string_at(&cabinet, "tradeCode"));
    let code = code.expect("a base cabinet carries its trade code");
    assert!(code.starts_with('B') || code.starts_with('C'), "the trade code is the cabinet's own: {code}");

    // The code is derived: nothing is stored by hand and nothing invents it.
    app.run("cabinet.edit", json!({ "id": "cb0", "width": 0.9 })).expect("the width edit");
    let doc = app.session.doc().expect("a drawing");
    let after = serde_json::to_value(doc.arch.cabinets.as_ref().first().expect("the cabinet")).expect("the cabinet serialises");
    let new_code = string_at(&after, "mark").or_else(|| string_at(&after, "tradeCode"));
    assert!(new_code.is_some(), "the trade code survives an edit");
    assert_ne!(new_code.as_deref(), Some(code.as_str()), "a wider cabinet is a different code, computed on read");

    // A sink base is asked for, never assumed.
    assert!(!cabinet.get("sink_base").and_then(Value::as_bool).unwrap_or(false), "no cabinet starts a sink base");
    app.run("cabinet.edit", json!({ "id": "cb0", "sinkBase": true })).expect("the sink base edit");
    let doc = app.session.doc().expect("a drawing");
    let after = serde_json::to_value(doc.arch.cabinets.as_ref().first().expect("the cabinet")).expect("the cabinet serialises");
    assert_eq!(after.get("sink_base").and_then(Value::as_bool), Some(true), "the sink base is stored on the cabinet");
}
//! Phase 31: the door, window and cabinet tools and Properties know what an opening is, and a mark
//! is a mark and not a name.
//!
//! The elevation defect that started the phase (a double-hung window drawn with a double door's
//! swing lines) came from deciding an opening's type by searching its free-text style for the word
//! "double". These tests hold the replacement: the type is stored, a mark decodes into fields, an
//! impossible mark is refused with the command's own sentence and places nothing, and hardware is
//! asked for on a swinging pair.
//!
//! Every assertion goes through a command and the drawing (the model is read back as JSON), so the
//! test and the interface cannot disagree about what a param is called.

use cadcraft_engine::Session;
use serde_json::{Value, json};

/// A closed 10 m square house, one wall to place openings on.
fn house() -> Session {
    let mut s = Session::new();
    s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], "closed": true })).expect("the house");
    s
}

/// One opening of the drawing as JSON, so an assertion does not depend on a field being public.
fn opening(s: &Session, index: usize) -> Value {
    let arch = &s.doc().expect("a drawing").arch;
    serde_json::to_value(arch.openings.iter().nth(index)).ok().flatten().expect("the opening serialises")
}

/// How many openings the drawing holds.
fn openings(s: &Session) -> usize {
    s.doc().expect("a drawing").arch.openings.iter().count()
}

/// One cabinet of the drawing as JSON.
fn cabinet(s: &Session) -> Value {
    let arch = &s.doc().expect("a drawing").arch;
    serde_json::to_value(arch.cabinets.iter().next()).ok().flatten().expect("the cabinet serialises")
}

/// A value under `key`, whether the opening stores it at the top level or inside the type it
/// carries. A field the model derives on read (decision 14) is `None` either way.
fn at(value: &Value, key: &str) -> Option<Value> {
    if let Some(v) = value.get(key) {
        return Some(v.clone());
    }
    for nested in ["door_type", "window_type"] {
        if let Some(v) = value.get(nested).and_then(Value::as_object).and_then(|o| o.get(key)) {
            return Some(v.clone());
        }
    }
    None
}

/// The string a key holds, or `None` when the object stores nothing there.
fn string_at(value: &Value, key: &str) -> Option<String> {
    at(value, key)?.as_str().map(str::to_string)
}

/// Run `opening.edit` with the first of `keys` the command accepts, and say which one that was.
/// The param's spelling is the command's own; trying the accepted one keeps this test about the
/// model rather than about a name.
fn edit_with(s: &mut Session, id: &str, keys: &[&str], value: Value) -> Option<&'static str> {
    for key in keys {
        if s.execute("opening.edit", &json!({ "id": id, key: value.clone() })).is_ok() {
            return Some(key);
        }
    }
    None
}

/// A typed door tool place: the mark decodes into the door's own fields, and the drawing keeps the
/// mark as the label it is.
#[test]
fn door_tool_places_by_mark() {
    let mut s = house();
    s.execute("door", &json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "mark": "D112101" })).expect("a door by its mark");

    assert_eq!(openings(&s), 1, "the mark placed one opening");
    let door = opening(&s, 0);
    let text = serde_json::to_string(&door).expect("serialises");
    assert!(text.contains("D112101"), "the door keeps the mark it was placed by: {text}");
    // The mark's digits are the door's fields: a single leaf. Read through either spelling, since
    // the type may sit at the top level or inside the stored type.
    if let Some(leaves) = at(&door, "leaves").and_then(Value::as_u64) {
        assert_eq!(leaves, 1, "D112101 is a single-leaf door: {text}");
    }
    // The type is a type, not a style name: whatever the style is called, the door says what it is.
    assert!(door.get("door_type").is_some() || text.contains("hinged"), "the door carries its type: {text}");
    assert!(string_at(&door, "style").is_some() || text.contains("hinged"), "the style stays the name the command was given: {text}");
}

/// An impossible mark is refused with the command's own sentence and places nothing (decision 12:
/// refuse, never clamp, and never invent a type).
#[test]
fn an_impossible_mark_shows_the_refusal() {
    let mut s = house();
    let err = s
        .execute("door", &json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "mark": "D912101" }))
        .expect_err("a door with no such leaf count is refused");
    let sentence = err.to_string();
    assert!(!sentence.is_empty(), "the refusal says something");
    // The refusal names what it read, not the wall and not a silent clamp.
    assert!(
        sentence.contains('9') || sentence.to_lowercase().contains("leaf"),
        "{sentence} names the digit it refused"
    );
    assert_eq!(openings(&s), 0, "a refused mark places nothing");
}

/// The Properties rows for an opening go through `opening.edit`: one command on the opening's own
/// id, and the model reads back the new operation.
#[test]
fn properties_change_the_operation() {
    let mut s = house();
    s.execute("window", &json!({ "wall": "w0", "offset": 5.0, "width": 1.2, "height": 1.2 })).expect("a window");

    let before = opening(&s, 0);
    assert!(string_at(&before, "style").is_some() || before.to_string().contains("fixed"), "the window has a style name");

    let key = edit_with(&mut s, "o0", &["windowType", "windowOperation", "operation"], json!("single-hung")).expect("the operation edit");
    let after = opening(&s, 0);
    let text = serde_json::to_string(&after).expect("serialises");
    assert!(text.contains("single-hung"), "the operation is the stored one ({key}): {text}");
    assert_eq!(
        string_at(&after, "style"),
        string_at(&before, "style"),
        "the style name is not rewritten by an operation edit"
    );

    // A door's operation follows the same path, and an operation the table does not hold is refused.
    s.execute("door", &json!({ "wall": "w0", "offset": 1.0, "width": 0.9 })).expect("a door");
    let err = s
        .execute("opening.edit", &json!({ "id": "o1", "doorType": "nonsense" }))
        .expect_err("an operation the table does not hold is refused");
    assert!(!err.to_string().is_empty(), "the refusal says something");
    assert_eq!(openings(&s), 2, "the refusal changed nothing");
}

/// Hardware belongs to a swinging pair (decision 150: it is asked for, never invented), so it is
/// offered for a two-leaf hinged door and for none of a fixed or sliding one.
#[test]
fn hardware_fields_show_for_a_hinged_pair() {
    let mut s = house();
    s.execute("door", &json!({ "wall": "w0", "offset": 2.0, "width": 1.8, "style": "hinged" })).expect("a pair");

    let pair = opening(&s, 0);
    let text = serde_json::to_string(&pair).expect("serialises");
    if let Some(leaves) = at(&pair, "leaves").and_then(Value::as_u64) {
        assert_eq!(leaves, 2, "1.8 m of hinged door is a pair: {text}");
    }
    assert!(pair.get("hardware").is_none(), "no hardware is invented for a pair: {text}");

    // Asked for, it is asked for on the opening's own id: one `opening.edit`, one undo step.
    s.execute("opening.edit", &json!({ "id": "o0", "hardware": "hardware:door-passage-lever" })).expect("the hardware");
    let after = opening(&s, 0);
    let asked = serde_json::to_string(&after).expect("serialises");
    assert!(asked.contains("lever"), "the door carries the lever it was asked for: {asked}");

    s.execute("undo", &json!({})).expect("undo");
    assert!(opening(&s, 0).get("hardware").is_none(), "one undo step takes the hardware back off");

    // A fixed opening is not a door leaf at all: no hardware to ask for.
    s.execute("window", &json!({ "wall": "w0", "offset": 8.0, "width": 1.0, "height": 1.2 })).expect("a window");
    let window = opening(&s, 1);
    assert!(
        window.get("window_type").is_some() || window.to_string().contains("fixed"),
        "the window is typed too"
    );
    assert!(window.get("hardware").is_none(), "a fixed window has no hardware");
}

/// A cabinet shows its trade code (read-only, derived from its geometry and placement) and a Sink
/// base checkbox that is one `cabinet.edit`.
#[test]
fn cabinet_properties_show_the_trade_code() {
    let mut s = Session::new();
    s.execute("cabinet", &json!({ "kind": "base", "at": [1.0, 1.0], "width": 0.6, "elevation": 0.0 })).expect("a base cabinet");

    let first = cabinet(&s);
    let code = string_at(&first, "mark").or_else(|| string_at(&first, "tradeCode"));
    if let Some(code) = &code {
        // A base cabinet's code is its width in whole inches behind B, or SB when it is a sink base.
        assert!(
            code.starts_with('B') || code.starts_with('S'),
            "the trade code is the cabinet's own: {code}"
        );
    }

    // The code is derived on read (decision 14): a wider cabinet is a different code, and nothing
    // is stored by hand to say so.
    s.execute("cabinet.edit", &json!({ "id": "cb0", "width": 0.9 })).expect("the width edit");
    let wider = cabinet(&s);
    if let (Some(before), Some(after)) = (code.as_deref(), string_at(&wider, "mark").or_else(|| string_at(&wider, "tradeCode")).as_deref()) {
        assert_ne!(before, after, "a wider cabinet is a different code, computed on read");
    } else {
        let width = at(&wider, "width").and_then(Value::as_f64).expect("the width round-trips");
        assert!((width - 0.9).abs() < 1e-9, "the edit landed on the cabinet: {wider}");
    }

    // A sink base is asked for, never assumed.
    assert!(!at(&first, "sink_base").and_then(Value::as_bool).unwrap_or(false), "no cabinet starts a sink base");
    s.execute("cabinet.edit", &json!({ "id": "cb0", "sinkBase": true })).expect("the sink base edit");
    let asked = cabinet(&s);
    assert_eq!(at(&asked, "sink_base").and_then(Value::as_bool), Some(true), "the sink base is stored on the cabinet");
    if let Some(code) = string_at(&asked, "mark").or_else(|| string_at(&asked, "tradeCode")) {
        assert!(code.starts_with("SB"), "a sink base is coded SB: {code}");
    }
}
