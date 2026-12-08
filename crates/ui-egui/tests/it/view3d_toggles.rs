//! The View menu entry and the status bar toggle open and close the 3D View panel.

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services, docking::Panel, menus};
use egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// Click the "3D View" control lowest in the window: the status bar toggle, below any dock tab.
fn click_status_toggle(h: &mut Harness<'_, CadApp>) {
    let rect = h.get_all_by_label("3D View").map(|n| n.rect()).max_by(|a, b| a.center().y.total_cmp(&b.center().y)).unwrap();
    assert!(rect.center().y > 860.0, "the status bar control is at the bottom: {rect:?}");
    let pos = rect.center();
    h.event(Event::PointerMoved(pos));
    h.run_steps(2);
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(5);
}

#[test]
fn view_menu_and_status_bar_toggle_the_3d_view() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("rectang", json!({"p1":[30,30],"p2":[170,110]})).unwrap();
    app.run("view.set", json!({"center":[100,70],"height":220})).unwrap();
    app.ui.in_window_menu = false;
    app.integrated_titlebar = true;
    let mut h = Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(vec2(1600.0, 900.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(5);

    let tree = menus::tree(h.state());
    let found = tree
        .iter()
        .filter(|(m, _)| m == "View")
        .flat_map(|(_, entries)| entries)
        .any(|e| matches!(e, menus::Entry::Item { label, id, enabled, .. } if id == "ui.show3d" && label == "3D View" && *enabled));
    assert!(found, "View lists an enabled 3D View item");

    // A menu click starts the command.
    h.state_mut().start("ui.show3d");
    h.run_steps(5);
    assert!(h.state().ui.docking.layout().contains(&Panel::View3d));
    assert!(h.state().ui.show_three_d);

    click_status_toggle(&mut h);
    assert!(!h.state().ui.show_three_d);
    assert!(!h.state().ui.docking.layout().contains(&Panel::View3d));
    click_status_toggle(&mut h);
    assert!(h.state().ui.show_three_d);
    assert!(h.state().ui.docking.layout().contains(&Panel::View3d));
}

#[test]
fn show3d_command_is_registered_in_view_menu() {
    let app = CadApp::new(Session::default(), Services::default());
    let tree = menus::tree(&app);
    let view_menu = tree.iter().find(|(m, _)| m == "View").map(|(_, e)| e).unwrap();

    // Check that ui.show3d is present and enabled
    let item = view_menu.iter().find(|e| matches!(e, menus::Entry::Item { id, .. } if id == "ui.show3d"));
    assert!(item.is_some(), "ui.show3d should be in the View menu");

    if let Some(menus::Entry::Item { label, enabled, .. }) = item {
        assert_eq!(label, "3D View");
        assert!(enabled, "ui.show3d should be enabled");
    } else {
        panic!("ui.show3d should be an Item");
    }
}

#[test]
fn show3d_toggle_syncs_state_and_docking() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("rectang", json!({"p1":[30,30],"p2":[170,110]})).unwrap();

    // Initially off
    assert!(!app.ui.show_three_d);
    assert!(!app.ui.docking.layout().contains(&Panel::View3d));

    // Turn on via command
    let r = app.run("ui.show3d", json!({})).unwrap();
    assert_eq!(r.get("showThreeD").and_then(serde_json::Value::as_bool), Some(true));
    assert!(app.ui.show_three_d);
    assert!(app.ui.docking.layout().contains(&Panel::View3d));

    // Turn off via command
    let r = app.run("ui.show3d", json!({})).unwrap();
    assert_eq!(r.get("showThreeD").and_then(serde_json::Value::as_bool), Some(false));
    assert!(!app.ui.show_three_d);
    assert!(!app.ui.docking.layout().contains(&Panel::View3d));
}

#[test]
fn show3d_explicit_on_off_params() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("rectang", json!({"p1":[30,30],"p2":[170,110]})).unwrap();

    // Explicitly turn on
    let r = app.run("ui.show3d", json!({"on": true})).unwrap();
    assert_eq!(r.get("showThreeD").and_then(serde_json::Value::as_bool), Some(true));
    assert!(app.ui.show_three_d);

    // Explicitly turn on again (idempotent)
    let r = app.run("ui.show3d", json!({"on": true})).unwrap();
    assert_eq!(r.get("showThreeD").and_then(serde_json::Value::as_bool), Some(true));
    assert!(app.ui.show_three_d);

    // Explicitly turn off
    let r = app.run("ui.show3d", json!({"on": false})).unwrap();
    assert_eq!(r.get("showThreeD").and_then(serde_json::Value::as_bool), Some(false));
    assert!(!app.ui.show_three_d);

    // Explicitly turn off again (idempotent)
    let r = app.run("ui.show3d", json!({"on": false})).unwrap();
    assert_eq!(r.get("showThreeD").and_then(serde_json::Value::as_bool), Some(false));
    assert!(!app.ui.show_three_d);
}
