//! The 3D view is a dock panel beside the plan, mirrored by `ui.show3d`.

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services, docking, docking::Panel};
use craft_behavior::dock::{Layout, Node};
use egui::{Rect, vec2};
use egui_kittest::Harness;
use serde_json::json;

fn harness(width: f32, height: f32) -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("rectang", json!({"p1":[30,30],"p2":[170,110]})).unwrap();
    app.run("view.set", json!({"center":[100,70],"height":220})).unwrap();
    app.ui.in_window_menu = false;
    app.integrated_titlebar = true;
    let mut harness =
        Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(vec2(width, height)).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(5);
    harness
}

/// Whether `panel` is in a frame (a tab group) of the split tree, not in a dock column.
fn in_frame(layout: &Layout<Panel>, panel: Panel) -> bool {
    let mut nodes: Vec<&Node<Panel>> = layout.root.iter().collect();
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Tabs { panels, .. } if panels.contains(&panel) => return true,
            _ => {}
        }
    }
    false
}

fn floating(layout: &Layout<Panel>, panel: Panel) -> bool {
    layout.floating.iter().any(|group| group.contains(&panel))
}

#[test]
fn show3d_opens_and_closes_the_panel_and_keeps_its_reply() {
    let mut h = harness(1600.0, 900.0);
    let app = h.state_mut();
    assert!(!app.ui.docking.layout().contains(&Panel::View3d));

    let reply = app.run("ui.show3d", json!({"on": true})).unwrap();
    assert_eq!(reply, json!({"showThreeD": true}));
    let layout = app.ui.docking.layout();
    assert!(layout.contains(&Panel::View3d));
    assert!(in_frame(layout, Panel::View3d) && !floating(layout, Panel::View3d));

    let reply = app.run("ui.show3d", json!({"on": false})).unwrap();
    assert_eq!(reply, json!({"showThreeD": false}));
    assert!(!app.ui.docking.layout().contains(&Panel::View3d));

    let reply = app.run("ui.show3d", json!({})).unwrap();
    assert_eq!(reply, json!({"showThreeD": true}));
    assert!(app.ui.docking.layout().contains(&Panel::View3d));
    let reply = app.run("ui.show3d", json!({})).unwrap();
    assert_eq!(reply, json!({"showThreeD": false}));
    assert!(!app.ui.docking.layout().contains(&Panel::View3d));

    app.run("ui.show3d", json!({"on": true})).unwrap();
    app.run("ui.dock", json!({"operation":"close","panel":"view3d"})).unwrap();
    assert!(!app.ui.show_three_d);
    assert!(!app.ui.docking.layout().contains(&Panel::View3d));
    app.run("ui.dock", json!({"operation":"open","panel":"view3d"})).unwrap();
    assert!(app.ui.show_three_d);
    assert!(app.ui.docking.layout().contains(&Panel::View3d));
}

#[test]
fn plan_and_view3d_draw_in_the_same_frame() {
    let mut h = harness(1600.0, 900.0);
    h.state_mut().run("ui.show3d", json!({"on": true})).unwrap();
    h.run_steps(3);
    let app = h.state();
    let plan: Rect = app.canvas.rect.expect("the plan has a rect");
    let view: Rect = app.pane3d.last_rect().expect("the 3D view has a rect");
    assert!(!plan.intersects(view), "{plan:?} overlaps {view:?}");
    assert!(plan.max.x <= view.min.x + 1.0, "{plan:?} is not left of {view:?}");
    let total = plan.width() + view.width();
    for share in [plan.width() / total, view.width() / total] {
        assert!((0.35..=0.65).contains(&share), "share {share}: {plan:?} {view:?}");
    }
}

#[test]
fn view3d_floats_and_redocks_through_ui_dock() {
    let mut h = harness(1600.0, 900.0);
    h.state_mut().run("ui.show3d", json!({"on": true})).unwrap();
    h.run_steps(3);
    let app = h.state_mut();
    app.run("ui.dock", json!({"operation":"float","panel":"view3d","rect":[200,120,520,400]})).unwrap();
    let window = app.ui.docking.layout().floating.iter().find(|group| group.contains(&Panel::View3d)).unwrap();
    assert_eq!(window.rect, Rect::from_min_size(egui::pos2(200.0, 120.0), vec2(520.0, 400.0)));
    assert!(app.ui.show_three_d);

    app.run("ui.dock", json!({"operation":"move","panel":"view3d","target":"canvas","zone":"right"})).unwrap();
    assert!(in_frame(app.ui.docking.layout(), Panel::View3d) && !floating(app.ui.docking.layout(), Panel::View3d));

    let saved = serde_json::to_value(&app.ui.docking).unwrap();
    let back: docking::Workspace = serde_json::from_value(saved).unwrap();
    docking::validate(&back).unwrap();
    assert!(in_frame(back.layout(), Panel::View3d));
}
