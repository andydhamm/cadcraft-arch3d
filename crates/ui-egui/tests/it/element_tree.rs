//! `ui.elements` reads egui's AccessKit tree of the last frame ([`cadcraft_ui_egui::a11y_tree`]),
//! so every label a guide section clicks resolves in the window exactly as the guide test's
//! kittest query resolves it.

use cadcraft_engine::Session;
use cadcraft_ui_egui::control::{ControlRequest, Outcome, handle};
use cadcraft_ui_egui::{CadApp, Services, a11y_tree};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

const SECTIONS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections");

fn harness() -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::empty(), Services::default());
    app.start_first_run();
    let mut h = Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_pixels_per_point(1.0)
        .with_size(egui::vec2(1600.0, 900.0))
        .build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app,
        );
    a11y_tree::want(&h.ctx, true);
    h.run_steps(3);
    let _ = h.state_mut().run("home.new", json!({}));
    h.run_steps(4);
    h
}

fn call(h: &mut Harness<'static, CadApp>, method: &str, params: Value) -> Value {
    let ctx = h.ctx.clone();
    let (req, _reply) = ControlRequest::new(method, params);
    match handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(v) => v,
        _ => Value::Null,
    }
}

/// Every label a `label` or `scroll ... to` step of the guide names.
fn guide_labels() -> Vec<String> {
    let mut labels = std::collections::BTreeSet::new();
    for dir in std::fs::read_dir(SECTIONS).expect("the guide sections").flatten() {
        let Ok(text) = std::fs::read_to_string(dir.path().join("section.json")) else { continue };
        let Ok(section) = serde_json::from_str::<Value>(&text) else { continue };
        for step in section["steps"].as_array().into_iter().flatten() {
            for key in ["label", "to"] {
                if let Some(l) = step[key].as_str() {
                    labels.insert(l.to_owned());
                }
            }
        }
    }
    labels.into_iter().collect()
}

#[test]
fn every_guide_label_resolves_to_the_same_widgets_as_the_kittest_query() {
    let h = harness();
    let labels = guide_labels();
    assert!(labels.len() > 50, "the guide names its labels: {}", labels.len());
    let mut found = 0;
    for label in &labels {
        let kittest: Vec<egui::Rect> = h.query_all_by_label(label).map(|n| n.rect()).collect();
        let tree = a11y_tree::labelled(&h.ctx, label);
        assert_eq!(tree, kittest, "{label:?}");
        found += usize::from(!kittest.is_empty());
    }
    assert!(found > 5, "some guide labels are on the first Home Design screen: {found}");
}

#[test]
fn ui_elements_lists_the_library_tab_that_no_widget_records() {
    let mut h = harness();
    let reply = call(&mut h, "ui.elements", json!({"label": "Library"}));
    assert_eq!(reply["ok"], true, "{reply}");
    let found = reply["result"].as_array().cloned().unwrap_or_default();
    assert!(!found.is_empty(), "the Library tab is in the element tree: {reply}");
    assert!(found.iter().any(|e| e["visible"] == true && e["panel"].is_string()), "{reply}");
    // `in` keeps the entries whose centre is inside the region.
    let inside = call(&mut h, "ui.elements", json!({"label": "Library", "in": "Library"}));
    let outside = call(&mut h, "ui.elements", json!({"label": "Library", "in": "status bar"}));
    let n = |v: &Value| v["result"].as_array().map_or(0, Vec::len);
    assert!(n(&inside) >= 1 && n(&outside) == 0, "{inside} / {outside}");
    let refused = call(&mut h, "ui.elements", json!({"in": "No Such Panel"}));
    assert_eq!(refused["ok"], false, "{refused}");
}

#[test]
fn without_a_control_port_no_tree_is_kept() {
    let mut app = CadApp::new(Session::empty(), Services::default());
    app.start_first_run();
    let mut h = Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(2);
    assert!(!a11y_tree::is_wanted(&h.ctx));
    assert!(a11y_tree::elements(&h.ctx, None, 16).is_empty());
}
