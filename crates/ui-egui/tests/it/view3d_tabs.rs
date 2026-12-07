//! The 3D view is a tab of the plan's own group; no other panel is.

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services, docking, docking::Panel};
use craft_behavior::dock::{Layout, Node};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

fn harness() -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("rectang", json!({"p1":[30,30],"p2":[170,110]})).unwrap();
    app.run("view.set", json!({"center":[100,70],"height":220})).unwrap();
    app.ui.in_window_menu = false;
    app.integrated_titlebar = true;
    let mut harness =
        Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(vec2(1600.0, 900.0)).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(5);
    harness
}

/// The panels of the Tabs node that holds the drawing.
fn plan_group(layout: &Layout<Panel>) -> Vec<Panel> {
    let mut nodes: Vec<&Node<Panel>> = layout.root.iter().collect();
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Tabs { panels, .. } if panels.contains(&Panel::Canvas) => return panels.clone(),
            _ => {}
        }
    }
    Vec::new()
}

fn tab_with_plan(app: &mut CadApp) {
    app.run("ui.show3d", json!({"on": true})).unwrap();
    app.run("ui.dock", json!({"operation":"move","panel":"view3d","target":"canvas","zone":"center"})).unwrap();
}

/// Click the widget with this label that sits highest in the window: the plan group's tab row.
fn click_tab(h: &mut Harness<'_, CadApp>, label: &str) {
    let node = h.get_all_by_label(label).min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).unwrap();
    assert!(node.rect().center().y < 450.0, "{label} is not in the tab row: {:?}", node.rect());
    node.click();
    h.run_steps(3);
}

#[test]
fn view3d_is_a_dock_panel_that_floats_tabs_and_closes() {
    let mut h = harness();
    let app = h.state_mut();
    app.run("ui.show3d", json!({"on": true})).unwrap();
    app.run("ui.dock", json!({"operation":"float","panel":"view3d","rect":[200,120,520,400]})).unwrap();
    assert!(app.ui.docking.layout().floating.iter().any(|window| window.contains(&Panel::View3d)));

    app.run("ui.dock", json!({"operation":"move","panel":"view3d","target":"canvas","zone":"center"})).unwrap();
    let group = plan_group(app.ui.docking.layout());
    assert_eq!(group.len(), 2);
    assert!(group.contains(&Panel::Canvas) && group.contains(&Panel::View3d));

    let saved = serde_json::to_value(&app.ui.docking).unwrap();
    let back: docking::Workspace = serde_json::from_value(saved).unwrap();
    docking::validate(&back).unwrap();
    assert_eq!(back, app.ui.docking);

    h.run_steps(3);
    let app = h.state_mut();
    app.run("ui.show3d", json!({"on": false})).unwrap();
    assert_eq!(plan_group(app.ui.docking.layout()), vec![Panel::Canvas]);
    assert!(!app.ui.show_three_d);
    docking::validate(&app.ui.docking).unwrap();

    app.run("ui.show3d", json!({"on": true})).unwrap();
    assert!(app.ui.docking.layout().contains(&Panel::View3d));
    docking::validate(&app.ui.docking).unwrap();
}

#[test]
fn only_the_3d_view_tabs_with_the_plan() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    assert_eq!(plan_group(app.ui.docking.layout()).len(), 2);
    for panel in ["layers", "toolSets"] {
        for zone in ["center", "tab"] {
            let before = serde_json::to_value(&app.ui.docking).unwrap();
            let result = app.run("ui.dock", json!({"operation":"move","panel":panel,"target":"canvas","zone":zone}));
            assert!(result.is_err(), "{panel} {zone} was accepted");
            assert_eq!(serde_json::to_value(&app.ui.docking).unwrap(), before);
        }
    }
    let bad =
        docking::Workspace::from_parts(Layout::new(Some(Node::tabs(vec![Panel::Canvas, Panel::Layers], 0)), Vec::new()), Vec::new(), Vec::new());
    assert!(docking::validate(&bad).is_err());
}

#[test]
fn the_plan_groups_tab_row_switches_between_plan_and_3d() {
    let mut h = harness();
    tab_with_plan(h.state_mut());
    h.run_steps(3);
    click_tab(&mut h, "3D View");
    assert!(h.state().pane3d.last_rect().is_some());
    assert!(h.state().canvas.rect.is_none());

    click_tab(&mut h, "Drawing");
    assert!(h.state().canvas.rect.is_some());
}
