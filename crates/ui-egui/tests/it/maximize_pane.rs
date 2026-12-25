//! `ui.maximize`: one pane fills the panel area, and going back restores the arrangement exactly.

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services};
use egui::accesskit::Role;
use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

fn harness() -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.ui.in_window_menu = false;
    app.integrated_titlebar = true;
    let mut harness =
        Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(vec2(1400.0, 800.0)).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(5);
    harness
}

fn layers_shown(h: &Harness<'_, CadApp>) -> bool {
    h.query_by_role_and_label(Role::Tab, "Layers").is_some()
}

#[test]
fn the_3d_view_fills_the_panels_and_goes_back() {
    let mut h = harness();
    h.state_mut().run("ui.show3d", json!({"on": true})).unwrap();
    h.run_steps(5);
    let before = h.state().ui.docking.clone();
    assert!(layers_shown(&h));

    h.get_by_label("Maximize 3D View").click();
    h.run_steps(5);
    assert!(!layers_shown(&h), "the other panels are hidden");
    assert!(h.query_by_label("Maximize Drawing").is_none(), "the plan is hidden");
    assert_eq!(h.state().ui.docking, before, "the arrangement is kept");

    h.get_by_label("Restore Panes").click();
    h.run_steps(5);
    assert!(layers_shown(&h));
    assert!(h.query_by_label("Maximize Drawing").is_some());
    assert_eq!(h.state().ui.docking, before);
}

#[test]
fn the_shortcut_maximizes_the_plan_and_goes_back() {
    let mut h = harness();
    let before = h.state().ui.docking.clone();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    h.run_steps(5);
    assert!(!layers_shown(&h));
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    h.run_steps(5);
    assert!(layers_shown(&h));
    assert_eq!(h.state().ui.docking, before);
}

#[test]
fn a_closed_view_is_refused_and_a_panel_switch_goes_back() {
    let mut h = harness();
    assert!(h.state_mut().run("ui.maximize", json!({"pane": "view3d"})).is_err());
    assert!(h.state_mut().run("ui.maximize", json!({"pane": 3})).is_err());
    h.state_mut().run("ui.maximize", json!({"pane": "plan"})).unwrap();
    h.run_steps(3);
    assert!(!layers_shown(&h));
    h.state_mut().run("ui.show3d", json!({"on": true})).unwrap();
    h.run_steps(5);
    assert!(layers_shown(&h), "opening a panel shows the arrangement again");
}
