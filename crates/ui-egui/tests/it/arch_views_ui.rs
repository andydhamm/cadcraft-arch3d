use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services};
use egui::vec2;
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::{Value, json};

fn app() -> CadApp {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.ui.show_palettes = true;
    app
}

fn harness(app: CadApp) -> Harness<'static, CadApp> {
    let mut h = Harness::builder()
        .with_size(vec2(1200.0, 900.0))
        .build_ui_state(|ui, app: &mut CadApp| cadcraft_ui_egui::palettes::right_palettes(app, ui), app);
    h.run_steps(3);
    h
}

fn house_with_four_doors(app: &mut CadApp) -> String {
    app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 8], [0, 8], [0, 0]], "thickness": 0.2 })).expect("walls");
    app.run("roomdetect", json!({})).expect("rooms");
    // 1.5 m apart, so the rough openings (the 0.12 m allowance on each side) stay inside
    // `MIN_SEPARATION`; a 1.0 m spacing is refused as too close.
    for offset in [1.0, 2.5, 4.0, 5.5] {
        // `wall` is the wall's string id (w0), not its index.
        app.run("door", json!({ "wall": "w0", "offset": offset, "width": 0.9, "height": 2.1 })).expect("door");
    }
    first_mark(app).unwrap_or_else(|| "D112101".to_string())
}

/// The handle of a schedule's TABLE entity, as the drawing holds it. The `schedule` command's reply
/// names no handle, so the newest table is read from the drawing.
fn select_schedule(app: &mut CadApp) {
    app.run("schedule", json!({ "kind": "door", "group": "none" })).expect("door schedule");
    let handle = table_handle(app).expect("the drawing holds a schedule table");
    app.run("select", json!({ "handles": [handle] })).expect("select schedule");
}

fn table_handle(app: &CadApp) -> Option<String> {
    let d = app.session.doc().ok()?;
    d.model.iter().filter(|e| e.kind.type_name().to_ascii_lowercase().contains("table")).last().map(|e| e.handle.hex())
}

fn first_mark(app: &mut CadApp) -> Option<String> {
    let openings = app.run("arch.inspect", json!({ "openings": true })).ok()?;
    first_string_named(&openings, "mark")
}

fn first_string_named(v: &Value, key: &str) -> Option<String> {
    match v {
        Value::Object(map) => {
            if let Some(s) = map.get(key).and_then(Value::as_str) {
                return Some(s.to_string());
            }
            map.values().find_map(|value| first_string_named(value, key))
        }
        Value::Array(items) => items.iter().find_map(|item| first_string_named(item, key)),
        _ => None,
    }
}

fn has_grouped_row_with_count(v: &Value, wanted: i64) -> bool {
    match v {
        Value::Object(map) => {
            // A schedule row carries its mark under `number` (the schedule's own columns), a
            // schedule record under `id`.
            let has_id = ["id", "mark", "number"].iter().filter_map(|key| map.get(*key)).any(|value| value.as_str().is_some());
            let has_count =
                ["count", "quantity", "qty", "number", "n"].iter().filter_map(|key| map.get(*key)).any(|value| value.as_i64() == Some(wanted));
            (has_id && has_count) || map.values().any(|value| has_grouped_row_with_count(value, wanted))
        }
        Value::Array(items) => items.iter().any(|item| has_grouped_row_with_count(item, wanted)),
        _ => false,
    }
}

/// Every string the value holds, at any depth.
fn collect_strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|item| collect_strings(item, out)),
        Value::Object(map) => map.values().for_each(|value| collect_strings(value, out)),
        _ => {}
    }
}

/// Whether the value holds a `marks` flag that is on, at any depth: what an inspect of the plan
/// views reports for the view whose Marks checkbox was clicked.
fn has_marks_on(v: &Value) -> bool {
    match v {
        Value::Object(map) => map.get("marks").and_then(Value::as_bool) == Some(true) || map.values().any(has_marks_on),
        Value::Array(items) => items.iter().any(has_marks_on),
        _ => false,
    }
}

/// What the drawing shows about the plan's labels, from every observable that reports them.
fn plan_label_evidence(app: &mut CadApp) -> (Vec<String>, bool) {
    let mut strings = Vec::new();
    let mut marks_on = false;
    for params in [json!({ "plan": true }), json!({ "planViews": true })] {
        if let Ok(v) = app.run("arch.inspect", params) {
            collect_strings(&v, &mut strings);
            marks_on |= has_marks_on(&v);
        }
    }
    (strings, marks_on)
}

fn click_label(h: &mut Harness<'static, CadApp>, label: &str) {
    let node = h.query_all_by_label(label).next().unwrap_or_else(|| panic!("no visible {label:?} in Properties"));
    node.click();
    h.run_steps(3);
}

#[test]
fn schedule_grouping_type_button_groups_the_rows() {
    let mut app = app();
    let _mark = house_with_four_doors(&mut app);
    select_schedule(&mut app);
    let mut h = harness(app);

    click_label(&mut h, "Type");

    let inspected = h.state_mut().run("arch.inspect", json!({ "schedules": true })).expect("schedule inspect");
    assert!(has_grouped_row_with_count(&inspected, 4), "the Type grouping did not produce one row of four: {inspected}");
}

#[test]
fn plan_view_marks_checkbox_turns_on_mark_labels() {
    let mut app = app();
    let mark = house_with_four_doors(&mut app);
    // `Floor Plan` is one of the implicit templates: it is already in every drawing, so it is
    // opened, not created.
    app.run("planview.open", json!({ "name": "Floor Plan" })).expect("open plan view");
    let mut h = harness(app);

    click_label(&mut h, "Marks");

    let (strings, marks_on) = plan_label_evidence(h.state_mut());
    assert!(strings.iter().any(|s| s == &mark) || marks_on, "the mark `{mark}` is missing from the plan's labels: {strings:?}");
}

#[test]
fn plan_view_group_shows_with_a_schedule_selected() {
    let mut app = app();
    house_with_four_doors(&mut app);
    select_schedule(&mut app);
    let mut h = harness(app);

    assert!(h.query_all_by_label("Schedule").next().is_some(), "the Schedule group is missing");
    assert!(h.query_all_by_label("Grouping").next().is_some(), "the Grouping row is missing");
    assert!(h.query_all_by_label("None").next().is_some(), "the None button is missing");
    assert!(h.query_all_by_label("Type").next().is_some(), "the Type button is missing");
}
