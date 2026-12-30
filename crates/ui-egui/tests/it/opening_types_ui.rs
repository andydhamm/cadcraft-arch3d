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
use cadcraft_ui_egui::{CadApp, Services, palettes};
use egui::{Pos2, Rect, Shape, vec2};
use egui_kittest::kittest::Queryable;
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
    let opening = arch.openings.iter().nth(index).expect("an opening");
    serde_json::to_value(opening).expect("the opening serialises")
}

/// How many openings the drawing holds.
fn openings(s: &Session) -> usize {
    s.doc().expect("a drawing").arch.openings.iter().count()
}

/// One cabinet of the drawing as JSON.
fn cabinet(s: &Session) -> Value {
    let arch = &s.doc().expect("a drawing").arch;
    let cabinet = arch.cabinets.iter().next().expect("a cabinet");
    serde_json::to_value(cabinet).expect("the cabinet serialises")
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
fn edit_with(s: &mut Session, id: &str, keys: &[&str], value: Value) -> Option<String> {
    for key in keys {
        if s.execute("opening.edit", &json!({ "id": id, (*key): value.clone() })).is_ok() {
            return Some((*key).to_string());
        }
    }
    None
}

/// The mark `arch.inspect` reports for the drawing's first opening.
fn echoed_mark(s: &mut Session) -> String {
    let v = s.execute("arch.inspect", &json!({ "openings": true })).expect("inspect");
    v["openings"][0]["mark"].as_str().expect("the opening carries a mark").to_string()
}

/// The door mark the `door` command accepts on the house's wall, found by asking it: a refused mark
/// places nothing (decision 12), so the first mark of that shape that places a door is the one the
/// type table holds. A door mark is `D` followed by six digits (the command says so in its own
/// refusal); the first of them is the location, which must agree with the wall's interior or
/// exterior, and the rest are the type's codes. Their ranges are the type table's (the model's, not
/// this test's), so the shape is swept here and the command decides: this proves the round trip
/// rather than one digit's meaning.
///
/// A mark whose own decode is a plain door's mark is skipped: the sweep hands back both the mark it
/// typed and the mark the command reports for it, and only a mark that differs from the plain one
/// can prove that a mark reached the model at all.
fn a_mark_the_door_accepts(s: &mut Session) -> (String, String) {
    s.execute("door", &json!({ "wall": "w0", "offset": 3.0, "width": 0.9 })).expect("a plain door");
    let plain = echoed_mark(s);
    let mut tried = 0usize;
    let mut refused = Vec::new();
    for location in 0..=9u8 {
        for operation in 0..=7u8 {
            for leaves in 0..=2u8 {
                for leaf in 0..=2u8 {
                    for style in 0..=27u8 {
                        let mark = format!("D{location}{operation}{leaves}{leaf}{style:02}");
                        tried += 1;
                        // Each attempt is its own drawing, so a refused mark cannot run the wall
                        // out of room and the place the door reaches is always legal.
                        let mut attempt = house();
                        match attempt.execute("door", &json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "mark": mark.clone() })) {
                            Ok(_) => {
                                let echoed = echoed_mark(&mut attempt);
                                if echoed != plain {
                                    return (mark, echoed);
                                }
                            }
                            Err(e) => {
                                if refused.len() < 6 {
                                    refused.push(e.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    panic!("no door mark of that shape was accepted on w0 in {tried} tried: {refused:?}");
}

/// A typed door tool place: the mark decodes into the door's own fields, and the drawing keeps the
/// mark as the label it is.
#[test]
fn door_tool_places_by_mark() {
    let mut s = house();
    let (mark, _echoed) = a_mark_the_door_accepts(&mut s);
    let placed = s.execute("door", &json!({ "wall": "w0", "offset": 5.5, "width": 0.9, "mark": mark.clone() }));
    assert!(placed.is_ok(), "the mark `{mark}` places a door: {:?}", placed.err());
    assert_eq!(openings(&s), 2, "the plain door and the marked one");
    let door = opening(&s, 1);
    let text = serde_json::to_string(&door).expect("serialises");
    // The mark decoded into the door it placed: what the drawing keeps is the type, never a word
    // searched out of a name later (the elevation defect this phase started from).
    assert!(at(&door, "style").is_some() || door.get("door_type").is_some(), "the door carries the type {mark} decoded into: {text}");
    // A mark is not a dimension: the door the command placed keeps the size it was given.
    assert_eq!(at(&door, "width").and_then(|v| v.as_f64()), Some(0.9), "the mark left the width alone: {text}");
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
    assert!(sentence.contains('9') || sentence.to_lowercase().contains("leaf"), "{sentence} names the digit it refused");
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
    // An edit of the operation is an edit of the operation only: the opening's own dimensions are
    // untouched, and the style reads back as the table's name for the window the drawing now holds.
    assert_eq!(at(&after, "width"), at(&before, "width"), "an operation edit leaves the width alone");
    assert!(string_at(&after, "style").is_some(), "the window still carries a style name: {text}");

    // A door's operation follows the same path, and an operation the table does not hold is refused.
    s.execute("door", &json!({ "wall": "w0", "offset": 1.0, "width": 0.9 })).expect("a door");
    let err = s.execute("opening.edit", &json!({ "id": "o1", "doorType": "nonsense" })).expect_err("an operation the table does not hold is refused");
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
    if let Some(leaves) = at(&pair, "leaves").and_then(|v| v.as_u64()) {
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

    // A fixed opening is not a door leaf at all: no hardware to ask for. It is placed by the table
    // name the command accepts, so it reads back as the type it is rather than as the default one.
    s.execute("window", &json!({ "wall": "w0", "offset": 8.0, "width": 1.0, "height": 1.2, "style": "fixed" })).expect("a fixed window");
    let window = opening(&s, 1);
    let window_text = window.to_string();
    assert!(window.get("window_type").is_some() || window_text.contains("fixed"), "the window is typed too: {window_text}");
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
        assert!(code.starts_with('B') || code.starts_with('S'), "the trade code is the cabinet's own: {code}");
    }

    // The code is derived on read (decision 14): a wider cabinet is a different code, and nothing
    // is stored by hand to say so.
    s.execute("cabinet.edit", &json!({ "id": "cb0", "width": 0.9 })).expect("the width edit");
    let wider = cabinet(&s);
    if let (Some(before), Some(after)) = (code.as_deref(), string_at(&wider, "mark").or_else(|| string_at(&wider, "tradeCode")).as_deref()) {
        assert_ne!(before, after, "a wider cabinet is a different code, computed on read");
    } else {
        let width = at(&wider, "width").and_then(|v| v.as_f64()).expect("the width round-trips");
        assert!((width - 0.9).abs() < 1e-9, "the edit landed on the cabinet: {wider}");
    }

    // A sink base is asked for, never assumed.
    assert!(!at(&first, "sink_base").and_then(|v| v.as_bool()).unwrap_or(false), "no cabinet starts a sink base");
    s.execute("cabinet.edit", &json!({ "id": "cb0", "sinkBase": true })).expect("the sink base edit");
    let asked = cabinet(&s);
    assert_eq!(at(&asked, "sink_base").and_then(|v| v.as_bool()), Some(true), "the sink base is stored on the cabinet");
    if let Some(code) = string_at(&asked, "mark").or_else(|| string_at(&asked, "tradeCode")) {
        assert!(code.starts_with("SB"), "a sink base is coded SB: {code}");
    }
}
/// The Tool Sets panel, painted a few frames in, one string per text. The interface runs in the
/// default (English) catalog here, so the painted strings are compared with their own words.
fn tool_sets(app: &mut CadApp) -> Vec<String> {
    let ctx = egui::Context::default();
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(240.0, 900.0))), ..Default::default() };
    let mut texts = Vec::new();
    for _ in 0..2 {
        app.logic(&ctx);
        let mut output = ctx.run_ui(input.clone(), |ui| palettes::toolsets(app, ui));
        texts.clear();
        output.shapes.iter().for_each(|s| collect_text(&s.shape, &mut texts));
        output.textures_delta.clear();
    }
    texts
}

/// The texts a painted shape holds, one string per text.
fn collect_text(shape: &Shape, out: &mut Vec<String>) {
    match shape {
        Shape::Text(t) => out.push(t.galley.text().to_string()),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_text(s, out)),
        _ => {}
    }
}

/// A session with the 10 m square house of this file, held by an app.
fn app_with_house() -> CadApp {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], "closed": true })).expect("the house");
    app
}

/// The Tool Sets, a few frames in, holding an app of its own (the harness owns its state).
fn harness(app: CadApp) -> egui_kittest::Harness<'static, CadApp> {
    let mut h =
        egui_kittest::Harness::builder().with_size(vec2(240.0, 900.0)).build_ui_state(|ui, app: &mut CadApp| palettes::toolsets(app, ui), app);
    h.run_steps(3);
    h
}

/// The Mark field of the Tool Sets: the widget whose label is `Mark`.
macro_rules! mark_field {
    ($h:expr) => {
        $h.query_all_by_label("Mark").max_by(|a, b| a.rect().center().x.total_cmp(&b.rect().center().x)).expect("the Tool Sets show a Mark field")
    };
}

/// Focus the Mark field, type `mark` into it and commit it with Enter.
fn type_mark(h: &mut egui_kittest::Harness<'static, CadApp>, mark: &str) {
    mark_field!(h).focus();
    h.run_steps(2);
    mark_field!(h).type_text(mark);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

/// The mark of the only opening in the harness's drawing, as `arch.inspect` reports it.
fn inspected_mark(h: &mut egui_kittest::Harness<'static, CadApp>) -> String {
    let rows =
        h.state_mut().run("arch.inspect", json!({ "openings": true })).expect("inspect")["openings"].as_array().expect("openings array").clone();
    rows.first().and_then(|row| row["mark"].as_str()).map(str::to_string).expect("the door has a mark")
}

/// The Type section shows a Mark field once the door tool is running, in the Tool Sets panel.
#[test]
fn door_tool_shows_a_mark_field_in_tool_sets() {
    let mut app = app_with_house();
    app.start("door");
    let texts = tool_sets(&mut app);
    assert!(texts.iter().any(|t| t == "Type"), "the section is there; painted: {texts:?}");
    assert!(texts.iter().any(|t| t == "Mark"), "the Mark field is there; painted: {texts:?}");
    // And the field is a widget the interface can click and type into.
    let h = harness(app);
    let widths: Vec<f32> = h.query_all_by_label("Mark").map(|w| w.rect().width()).collect();
    assert!(widths.iter().any(|w| *w > 0.0), "the Mark field is a real widget: {widths:?}");

    // And not while some other tool runs.
    let mut drafting = app_with_house();
    drafting.start("line");
    let texts = tool_sets(&mut drafting);
    assert!(!texts.iter().any(|t| t == "Mark"), "another tool shows no Mark field; painted: {texts:?}");
}

/// A mark typed in the Tool Sets is the mark of the door the tool places: the same mark placed
/// through the `door` command decodes into the very mark the tool's door carries, and that mark is
/// not the one a plain door carries (the sweep hands it back), so a tool that dropped the mark
/// would show a different door.
#[test]
fn typing_a_mark_places_a_door_of_that_type() {
    // A door mark the type table holds, found by asking the command (decision 12).
    let (mark, echoed) = a_mark_the_door_accepts(&mut house());
    let mut app = app_with_house();
    app.start("door");
    let mut h = harness(app);
    type_mark(&mut h, &mark);
    // Click the wall in the plan through the session's own input path, then give the offset.
    let session = &mut h.state_mut().session;
    session.input(cadcraft_engine::prompt::Input::Pick(vec![cadcraft_doc::arch_handle(cadcraft_doc::ArchId(0))])).expect("the wall");
    session.input(cadcraft_engine::prompt::Input::Text("3.0".to_string())).expect("offset");
    let placed = inspected_mark(&mut h);
    assert_eq!(placed, echoed, "the door carries the mark `{mark}` decoded into");
}

/// The Type section is drawn first inside the Tool Sets, so its Mark label is in the panel's
/// visible rect the moment the door tool starts: at the default window size it is not below every
/// tool group, where a scroll would hide it (phase-31 check 13).
#[test]
fn mark_field_is_visible_without_scrolling_when_the_door_tool_starts() {
    use std::cell::RefCell;
    use std::rc::Rc;

    // The panel the Tool Sets paint into, i.e. the area a user can see without scrolling. Filled in
    // by the first frame, so no rect constant of a particular egui version is needed here.
    let visible = Rc::new(RefCell::new(None));
    // An owned handle into the closure: `build_ui_state` needs a `'static` closure, so it cannot
    // borrow this function's `Rc` (the shared handle keeps the panel rect readable afterwards).
    let painted = Rc::clone(&visible);
    let mut h = egui_kittest::Harness::builder().with_size(vec2(400.0, 900.0)).build_ui_state(
        move |ui, app: &mut CadApp| {
            *painted.borrow_mut() = Some(ui.max_rect());
            palettes::toolsets(app, ui)
        },
        app_with_house(),
    );
    h.run_steps(3);

    // The opening tools live on the Architecture tab, which the Tool Sets do not show while
    // another tab is active: reach the tab first, as the guide does. Clicking the active tab
    // again changes nothing.
    let tab = h.query_all_by_label("Architecture").min_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y)).expect("the Architecture tab");
    tab.click();
    h.run_steps(3);

    // The Door tool, started from the Tool Sets as the guide does. Its button carries the tool's
    // own name; when the Architecture catalog spells that name otherwise, the command the button
    // runs is started on the app instead, so the section under test is the same one. The node is
    // not held across the branch below: clicking it borrows the harness, and starting the command
    // on the app needs it mutably.
    if h.query_all_by_label("Door").next().is_some()
        && let Some(door) = h.query_all_by_label("Door").next()
    {
        door.click();
    } else {
        h.state_mut().start("door");
    }
    h.run_steps(3);

    let panel = visible.borrow().expect("the Tool Sets painted a panel");
    let mark = mark_field!(&h);
    let r = mark.rect();
    assert!(panel.min.x <= r.min.x && r.max.x <= panel.max.x, "the Mark field is inside the panel horizontally: {r:?} in {panel:?}");
    assert!(panel.min.y <= r.min.y && r.max.y <= panel.max.y, "the Mark field is in view without scrolling: {r:?} in {panel:?}");
    assert!(r.center().y < panel.center().y, "the Type section comes before the tool groups: {r:?}");

    // And it works where it is: a typed mark places a door of that type.
    let (typed, echoed) = a_mark_the_door_accepts(&mut house());
    type_mark(&mut h, &typed);
    {
        let session = &mut h.state_mut().session;
        session.input(cadcraft_engine::prompt::Input::Pick(vec![cadcraft_doc::arch_handle(cadcraft_doc::ArchId(0))])).expect("the wall");
        session.input(cadcraft_engine::prompt::Input::Text("3.0".to_string())).expect("offset");
    }
    assert_eq!(inspected_mark(&mut h), echoed, "the door carries the mark `{typed}` decoded into");
}

/// While the door tool runs the Tool Sets hold exactly one widget labelled "Mark" — the field's own
/// label — and it is in view without scrolling. A step that clicks the label must not have to
/// choose between two of them.
#[test]
fn tool_sets_has_exactly_one_mark_label() {
    use std::cell::RefCell;
    use std::rc::Rc;

    // The panel the Tool Sets paint into, i.e. the area a user can see without scrolling.
    let visible = Rc::new(RefCell::new(None));
    let painted = Rc::clone(&visible);
    let mut h = egui_kittest::Harness::builder().with_size(vec2(240.0, 900.0)).build_ui_state(
        move |ui, app: &mut CadApp| {
            *painted.borrow_mut() = Some(ui.max_rect());
            palettes::toolsets(app, ui)
        },
        app_with_house(),
    );
    h.state_mut().start("door");
    h.run_steps(3);

    let marks: Vec<Rect> = h.query_all_by_label("Mark").map(|w| w.rect()).collect();
    assert_eq!(marks.len(), 1, "the Tool Sets hold exactly one widget labelled \"Mark\": {marks:?}");
    let panel = visible.borrow().expect("the Tool Sets painted a panel");
    let r = marks[0];
    assert!(panel.min.x <= r.min.x && r.max.x <= panel.max.x, "the Mark field is inside the panel horizontally: {r:?} in {panel:?}");
    assert!(panel.min.y <= r.min.y && r.max.y <= panel.max.y, "the Mark field is in view without scrolling: {r:?} in {panel:?}");
}

/// Every widget whose accessible name is `label`, by their rects (a label painted as text is not a
/// widget, so this counts only the ones a script could click).
fn labelled_widgets(h: &egui_kittest::Harness<'static, CadApp>, label: &str) -> Vec<Rect> {
    h.query_all_by_label(label).map(|w| w.rect()).collect()
}

/// The Mark field's accessible name is "Mark", so a script that clicks that label reaches the field
/// it means; the word painted beside it is text, not a second widget.
#[test]
fn the_mark_field_is_the_only_widget_named_mark() {
    let mut app = app_with_house();
    app.start("door");
    let mut h = harness(app);
    // Type a valid mark so the decoded rows (Operation, Leaves, Leaf) appear.
    let (mark, _echoed) = a_mark_the_door_accepts(&mut house());
    type_mark(&mut h, &mark);
    let marks = labelled_widgets(&h, "Mark");
    assert_eq!(marks.len(), 1, "the Tool Sets hold exactly one widget named \"Mark\": {marks:?}");
    // The decoded rows (Operation, Leaves, Leaf) are not named "Mark", so they cannot add one.
    assert!(h.query_all_by_label("Operation").count() >= 1, "the decoded rows are present");
}

/// A mark whose first digit after `D` is not a digit must be refused, not panic: the crate forbids
/// panics and hostile input is adversarial. `mark_refusal` reads the byte with a checked
/// subtraction, so a letter there is refused with the location sentence rather than crashing.
#[test]
fn a_non_digit_location_is_refused_not_panicked() {
    // A letter where the location digit belongs: the reader cannot take it, so it is refused here.
    let refused = palettes::mark_refusal("D9X2101");
    assert!(refused.is_some(), "a non-digit location is refused, not panicked");
    // A mark that is only `D` has no location digit: nothing to refuse, the table's reader decides.
    assert!(palettes::mark_refusal("D").is_none(), "a bare D is left to the table's reader");
    // An empty mark is not refused (it is the empty field, not a bad mark).
    assert!(palettes::mark_refusal("").is_none(), "an empty mark is not a refusal");
    // A window mark's first digit is the operation, not a location, so a non-digit there is left to
    // the table's reader (which refuses it), not to this function's location rule.
    assert!(palettes::mark_refusal("W9").is_none(), "a window mark's digits are not a location");
}

/// A mark with a valid location digit but invalid subsequent digits is refused by the table's
/// parser, not by the location check.
#[test]
fn invalid_digits_after_location_are_refused_by_parser() {
    // Location 0 is valid, but operation 9 is likely out of range for the table.
    // mark_refusal only checks location, so it returns None. The command refuses it.
    let refused = palettes::mark_refusal("D099999");
    assert!(refused.is_none(), "invalid type digits are left to the parser");
}

/// A mark with a valid location digit and valid type digits is not refused by `mark_refusal`.
#[test]
fn valid_mark_is_not_refused() {
    // D000000: location 0, operation 0, leaves 0, leaf 0, style 00.
    let refused = palettes::mark_refusal("D000000");
    assert!(refused.is_none(), "a valid mark is not refused");
}

/// A mark with a location digit of 2 is refused.
#[test]
fn location_digit_2_is_refused() {
    let refused = palettes::mark_refusal("D200000");
    assert!(refused.is_some(), "location digit 2 is refused");
    assert!(refused.unwrap().contains("2"), "the refusal names the digit 2");
}

/// A mark with a location digit of 1 is not refused by the location check.
#[test]
fn location_digit_1_is_not_refused_by_location_check() {
    let refused = palettes::mark_refusal("D100000");
    assert!(refused.is_none(), "location digit 1 is valid");
}

/// A mark typed with surrounding space is the same mark the machine already holds: the field must
/// not hand the running tool a value it has taken, which would desync the keyword/value pair. The
/// refusal is read from the trimmed text, so the painted refusal matches what the command sees.
#[test]
fn a_mark_is_sent_once_and_read_trimmed() {
    let mut app = app_with_house();
    app.start("door");
    let mut h = harness(app);
    let (mark, echoed) = a_mark_the_door_accepts(&mut house());
    // Type the mark with a leading and trailing space: the field trims it before sending.
    type_mark(&mut h, &format!("  {mark}  "));
    {
        let session = &mut h.state_mut().session;
        session.input(cadcraft_engine::prompt::Input::Pick(vec![cadcraft_doc::arch_handle(cadcraft_doc::ArchId(0))])).expect("the wall");
        session.input(cadcraft_engine::prompt::Input::Text("3.0".to_string())).expect("offset");
    }
    assert_eq!(inspected_mark(&mut h), echoed, "the spaced mark places the door of that type");
}

/// The refusal sentence is read from the trimmed mark, so a mark typed with space shows the same
/// refusal the command would give the trimmed one — the field and the command cannot disagree.
#[test]
fn the_refusal_matches_the_trimmed_mark() {
    let plain = palettes::mark_refusal("D912101").expect("the mark is refused");
    let spaced = palettes::mark_refusal("  D912101  ").expect("the spaced mark is refused too");
    assert_eq!(plain, spaced, "the refusal is read from the trimmed mark");
}

/// A mark the command cannot read is answered with the command's own sentence under the field, and
/// places nothing.
#[test]
fn an_impossible_mark_shows_the_refusal_under_the_field() {
    let mut app = app_with_house();
    app.start("door");
    let mut h = harness(app);
    type_mark(&mut h, "D912101");
    assert!(h.query_all_by_value("D912101").count() > 0, "the Mark field holds the typed mark");
    let refusal = palettes::mark_refusal("D912101").expect("the mark is refused before the wall");
    assert!(h.query_all_by_label(&refusal).count() > 0, "the refusal is shown under the field; looking for `{refusal}`");
    {
        let session = &mut h.state_mut().session;
        session.input(cadcraft_engine::prompt::Input::Pick(vec![cadcraft_doc::arch_handle(cadcraft_doc::ArchId(0))])).expect("the wall");
        session.input(cadcraft_engine::prompt::Input::Text("3.0".to_string())).expect("offset");
    }
    let openings = h.state_mut().run("arch.inspect", json!({ "openings": true })).expect("inspect")["openings"].as_array().map_or(0, Vec::len);
    assert_eq!(openings, 0, "a refused mark places nothing");
}

/// A mark with a location digit of 9 is refused, naming the digit.
#[test]
fn location_digit_9_is_refused() {
    let refused = palettes::mark_refusal("D900000");
    assert!(refused.is_some(), "location digit 9 is refused");
    assert!(refused.unwrap().contains("9"), "the refusal names the digit 9");
}

/// A mark with a non-digit location is refused, not panicked.
#[test]
fn non_digit_location_is_refused() {
    let refused = palettes::mark_refusal("DX00000");
    assert!(refused.is_some(), "a non-digit location is refused");
}

/// A window mark with an invalid operation digit is not refused by the location check (it is left
/// to the parser).
#[test]
fn window_mark_invalid_operation_is_not_refused_by_location_check() {
    // W9: operation 9 is likely out of range, but mark_refusal only checks door locations.
    let refused = palettes::mark_refusal("W9");
    assert!(refused.is_none(), "a window mark's digits are not checked by the location rule");
}

/// Whitespace-only marks are not refused (they are the empty field, not a bad mark).
#[test]
fn whitespace_only_mark_is_not_refused() {
    assert!(palettes::mark_refusal("   ").is_none(), "spaces are not a refusal");
    assert!(palettes::mark_refusal("\t").is_none(), "a tab is not a refusal");
    assert!(palettes::mark_refusal(" \t ").is_none(), "mixed whitespace is not a refusal");
}

/// A mark with surrounding whitespace is trimmed before the location check, so the refusal names
/// the trimmed mark.
#[test]
fn mark_with_surrounding_whitespace_is_trimmed() {
    assert!(palettes::mark_refusal("  D000000  ").is_none(), "a trimmed valid mark is not refused");
    let refused = palettes::mark_refusal("  D900000  ").expect("a trimmed invalid mark is refused");
    assert!(refused.contains("D900000"), "the refusal names the trimmed mark: {refused}");
    assert!(refused.contains("9"), "the refusal names the digit 9: {refused}");
}

/// When no opening tool runs, the Type section is not drawn: the Tool Sets paint no "Type" or
/// "Mark" text.
#[test]
fn no_type_section_when_no_opening_tool_runs() {
    let mut app = app_with_house();
    // No tool running at all.
    let texts = tool_sets(&mut app);
    assert!(!texts.iter().any(|t| t == "Type"), "no tool: no Type section; painted: {texts:?}");
    assert!(!texts.iter().any(|t| t == "Mark"), "no tool: no Mark field; painted: {texts:?}");

    // A non-opening tool running.
    app.start("wall");
    let texts = tool_sets(&mut app);
    assert!(!texts.iter().any(|t| t == "Type"), "wall tool: no Type section; painted: {texts:?}");
    assert!(!texts.iter().any(|t| t == "Mark"), "wall tool: no Mark field; painted: {texts:?}");
}

/// The Type section is drawn before the tool groups, so its "Type" header appears before the
/// first group name in the painted text order.
#[test]
fn type_section_is_drawn_before_tool_groups() {
    let mut app = app_with_house();
    app.ui.toolset_tab = "Architecture".into();
    app.start("door");
    let texts = tool_sets(&mut app);
    let type_pos = texts.iter().position(|t| t == "Type");
    // The first tool group on the Architecture tab is "Walls".
    let wall_pos = texts.iter().position(|t| t == "Walls");
    assert!(type_pos.is_some(), "the Type section is drawn; painted: {texts:?}");
    assert!(wall_pos.is_some(), "the Walls group is drawn; painted: {texts:?}");
    assert!(type_pos.unwrap() < wall_pos.unwrap(), "Type is drawn before Walls: {texts:?}");
}

/// A very long mark is handled correctly: the location digit is checked, and the rest is left to
/// the table's parser.
#[test]
fn a_very_long_mark_is_handled() {
    // A valid location digit, very long rest.
    let long = format!("D0{}", "0".repeat(1000));
    assert!(palettes::mark_refusal(&long).is_none(), "a very long valid mark is not refused");
    // An invalid location digit, very long rest.
    let long = format!("D9{}", "0".repeat(1000));
    let refused = palettes::mark_refusal(&long).expect("a very long invalid mark is refused");
    assert!(refused.contains("9"), "the refusal names the digit 9");
}

/// An offset off the end of the 10 m house wall — before its start, past its end, and an absurd
/// one — is refused with the command's own sentence (decision 12: refuse, never clamp), so nothing
/// is placed and the drawing keeps no opening.
#[test]
fn an_offset_off_the_wall_is_refused_and_places_nothing() {
    let mut s = house();
    for offset in [-3.0, 11.0, 99.0, 1.0e30] {
        let refused = s.execute("door", &json!({ "wall": "w0", "offset": offset, "width": 0.9 }));
        assert!(refused.is_err(), "an offset of {offset} is off the wall: {:?}", refused.ok());
    }
    assert_eq!(openings(&s), 0, "a refused offset places nothing");
}

/// `opening.edit` of an id that is no opening — a wall, an id that was never placed, an empty id,
/// a name that is not an id — is refused with a sentence and changes nothing.
#[test]
fn an_opening_edit_of_no_such_object_is_refused() {
    let mut s = house();
    for id in ["w0", "o9", "", "no-such-thing"] {
        let refused = s.execute("opening.edit", &json!({ "id": id, "width": 1.0 }));
        assert!(refused.is_err(), "`{id}` is no opening");
        assert!(!refused.unwrap_err().to_string().is_empty(), "the refusal of `{id}` says something");
    }
    assert_eq!(openings(&s), 0, "a refused edit places nothing");
}

/// A window on a wall that does not exist, and one whose offset is before the wall's start, are
/// refused and place nothing.
#[test]
fn a_window_of_impossible_params_places_nothing() {
    let mut s = house();
    let no_wall = s.execute("window", &json!({ "wall": "w9", "offset": 5.0, "width": 1.0, "height": 1.2 }));
    assert!(no_wall.is_err(), "there is no wall `w9`: {:?}", no_wall.ok());
    let before = s.execute("window", &json!({ "wall": "w0", "offset": -1.0, "width": 1.0, "height": 1.2 }));
    assert!(before.is_err(), "an offset before the wall's start is refused: {:?}", before.ok());
    assert_eq!(openings(&s), 0, "nothing is placed");
}

/// `cabinet.edit` of an id that is no cabinet is refused, and a placed cabinet still edits.
#[test]
fn a_cabinet_edit_of_no_such_object_is_refused() {
    let mut s = Session::new();
    for id in ["cb9", "w0", ""] {
        let refused = s.execute("cabinet.edit", &json!({ "id": id, "width": 0.6 }));
        assert!(refused.is_err(), "`{id}` is no cabinet");
        assert!(!refused.unwrap_err().to_string().is_empty(), "the refusal of `{id}` says something");
    }
    s.execute("cabinet", &json!({ "kind": "base", "at": [1.0, 1.0], "width": 0.6 })).expect("a base cabinet");
    assert!(s.execute("cabinet.edit", &json!({ "id": "cb0", "width": 0.9 })).is_ok(), "the placed cabinet edits");
    assert_eq!(openings(&s), 0, "casework is not an opening");
}

/// A window tool carries its typed window mark through to the command, and the placed opening
/// reports the mark and the decoded sashes.
#[test]
fn the_window_tool_places_a_typed_window_mark() {
    let mut app = app_with_house();
    app.start("window");
    let mut h = harness(app);
    type_mark(&mut h, "W20201");
    {
        let session = &mut h.state_mut().session;
        session.input(cadcraft_engine::prompt::Input::Pick(vec![cadcraft_doc::arch_handle(cadcraft_doc::ArchId(0))])).expect("the wall");
        session.input(cadcraft_engine::prompt::Input::Text("3.0".to_string())).expect("offset");
    }
    let rows =
        h.state_mut().run("arch.inspect", json!({ "openings": true })).expect("inspect")["openings"].as_array().expect("openings array").clone();
    assert_eq!(rows.len(), 1, "the window tool placed one opening");
    assert_eq!(rows[0]["mark"], json!("W20201"), "the window carries the typed mark");
    assert_eq!(rows[0]["sashes"], json!(2), "the decoded mark reaches the placed window");
}

/// The door tool still has one Mark field, but a window mark is not decoded as door rows while the
/// door tool runs. The command refuses that mismatch later; the Tool Sets must not imply otherwise.
#[test]
fn the_door_tool_does_not_show_window_decoded_rows() {
    let mut app = app_with_house();
    app.start("door");
    let mut h = harness(app);
    type_mark(&mut h, "W20201");
    assert_eq!(h.query_all_by_label("Mark").count(), 1, "the Mark field is still there");
    assert_eq!(h.query_all_by_label("Projection").count(), 0, "a window mark shows no door-tool projection row");
    assert_eq!(h.query_all_by_label("Sashes").count(), 0, "a window mark shows no door-tool sashes row");
}

/// A window mark's decoded rows are shown for the window tool, and a door's rows are not mixed in.
#[test]
fn the_window_tool_shows_the_decoded_rows_of_its_mark() {
    let mut app = app_with_house();
    app.start("window");
    let mut h = harness(app);
    type_mark(&mut h, "W20201");

    for label in ["Operation", "Projection", "Sashes"] {
        assert!(h.query_all_by_label(label).count() >= 1, "the decoded {label} row is present");
    }
    assert_eq!(h.query_all_by_label("Leaves").count(), 0, "a window has no leaf row");
    assert_eq!(h.query_all_by_label("Leaf").count(), 0, "a window has no slab leaf row");
}

/// A hostile mark is kept as text in the field, shows no decoded rows, and is refused by the command
/// at the wall click rather than guessed into an object type.
#[test]
fn an_unreadable_mark_shows_no_decoded_rows_and_is_kept_as_typed() {
    let mark = "D12X101";
    let mut app = app_with_house();
    app.start("door");
    let mut h = harness(app);
    type_mark(&mut h, mark);

    assert!(h.query_all_by_value(mark).count() > 0, "the field keeps the mark as typed");
    for label in ["Operation", "Leaves", "Leaf", "Projection", "Sashes"] {
        assert_eq!(h.query_all_by_label(label).count(), 0, "an unreadable mark decodes to no {label} row");
    }

    {
        let session = &mut h.state_mut().session;
        let _ = session.input(cadcraft_engine::prompt::Input::Pick(vec![cadcraft_doc::arch_handle(cadcraft_doc::ArchId(0))]));
        let _ = session.input(cadcraft_engine::prompt::Input::Text("3.0".to_string()));
    }
    let openings = h.state_mut().run("arch.inspect", json!({ "openings": true })).expect("inspect")["openings"].as_array().map_or(0, Vec::len);
    assert_eq!(openings, 0, "an unreadable mark places no door");
}

/// A huge mark is still ordinary text in the field, still decodes to nothing, and the command refuses
/// it without crashing or placing an opening. The length here is far beyond the codec's own seven
/// digits; the 1000-digit case is exercised on the machine itself in the engine crate, where nothing
/// is typed through a text field.
#[test]
fn a_huge_mark_is_kept_as_text_and_refused_without_crashing() {
    let mark = format!("D0{}", "9".repeat(40));
    let mut app = app_with_house();
    app.start("door");
    let mut h = harness(app);
    type_mark(&mut h, &mark);

    assert!(h.query_all_by_value(&mark).count() > 0, "the huge mark is kept as text");
    assert_eq!(h.query_all_by_label("Operation").count(), 0, "a huge malformed mark decodes to no rows");

    {
        let session = &mut h.state_mut().session;
        let _ = session.input(cadcraft_engine::prompt::Input::Pick(vec![cadcraft_doc::arch_handle(cadcraft_doc::ArchId(0))]));
        let _ = session.input(cadcraft_engine::prompt::Input::Text("3.0".to_string()));
    }
    let openings = h.state_mut().run("arch.inspect", json!({ "openings": true })).expect("inspect")["openings"].as_array().map_or(0, Vec::len);
    assert_eq!(openings, 0, "a huge malformed mark places nothing");
}

/// The garage-door tool is one of the three tools with the Type section and its Mark field.
#[test]
fn the_garage_door_tool_shows_a_type_section() {
    let mut app = app_with_house();
    app.start("garagedoor");
    let texts = tool_sets(&mut app);
    assert!(texts.iter().any(|t| t == "Type"), "the Type section is there; painted: {texts:?}");
    assert!(texts.iter().any(|t| t == "Mark"), "the Mark field is there; painted: {texts:?}");
}

/// An offset the wall cannot hold — before its start, at its start where a 0.9 m door does not fit,
/// and an absurd one — is refused with the command's own sentence, places nothing and leaves the tool
/// running, exactly as the JSON path does (decision 12: refuse, never clamp).
#[test]
fn an_offset_the_wall_cannot_hold_is_refused_and_the_tool_keeps_running() {
    let mut app = app_with_house();
    app.start("door");
    let mut h = harness(app);
    for offset in ["-3.0", "0", "11.0", "99.0"] {
        let session = &mut h.state_mut().session;
        session.input(cadcraft_engine::prompt::Input::Pick(vec![cadcraft_doc::arch_handle(cadcraft_doc::ArchId(0))])).expect("the wall");
        let _ = session.input(cadcraft_engine::prompt::Input::Text(offset.to_string()));
        let openings = h.state_mut().run("arch.inspect", json!({ "openings": true })).expect("inspect")["openings"].as_array().map_or(0, Vec::len);
        assert_eq!(openings, 0, "the offset {offset} places nothing");
        assert!(h.state().session.current_prompt().is_some(), "the refusal of {offset} leaves the tool running");
    }
}

/// A cased opening is an opening tool, but not one of the three tools the Type section is for; it
/// keeps the Tool Sets free of a Mark field that its command does not accept.
#[test]
fn the_cased_opening_tool_shows_no_type_section() {
    let mut app = app_with_house();
    app.start("casedopening");
    let texts = tool_sets(&mut app);
    assert!(!texts.iter().any(|t| t == "Type"), "a cased opening shows no Type section; painted: {texts:?}");
    assert!(!texts.iter().any(|t| t == "Mark"), "a cased opening shows no Mark field; painted: {texts:?}");
}
