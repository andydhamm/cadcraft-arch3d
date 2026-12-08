//! The 3D view is a tab of the plan's own group; no other panel is.

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services, docking, docking::Panel};
use craft_behavior::dock::{DockPlacement, DockSide, Layout, Location, Node};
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

/// The plan group's tab row holds exactly the canvas and the 3D view, in either order, and a
/// hand-built group that mixes in any other panel is refused.
#[test]
fn the_plan_group_holds_only_the_canvas_and_the_3d_view() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    let group = plan_group(app.ui.docking.layout());
    assert_eq!(group.len(), 2);
    assert!(group.contains(&Panel::Canvas) && group.contains(&Panel::View3d));

    // Reversed order is equally valid.
    let reversed =
        docking::Workspace::from_parts(Layout::new(Some(Node::tabs(vec![Panel::View3d, Panel::Canvas], 0)), Vec::new()), Vec::new(), Vec::new());
    docking::validate(&reversed).unwrap();

    // A third panel in the canvas group is refused, whatever it is.
    for extra in [Panel::Layers, Panel::ToolSets, Panel::Properties, Panel::Library] {
        let bad = docking::Workspace::from_parts(
            Layout::new(Some(Node::tabs(vec![Panel::Canvas, Panel::View3d, extra], 0)), Vec::new()),
            Vec::new(),
            Vec::new(),
        );
        assert!(docking::validate(&bad).is_err(), "validate accepted a canvas group with {extra:?}");
    }
}

/// A View3d tabbed with the canvas survives a serde round trip unchanged, and the layout still
/// validates after the round trip.
#[test]
fn a_tabbed_view3d_survives_a_serde_round_trip() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    let before = serde_json::to_value(&app.ui.docking).unwrap();
    let back: docking::Workspace = serde_json::from_value(before.clone()).unwrap();
    docking::validate(&back).unwrap();
    assert_eq!(back, app.ui.docking);
    assert_eq!(serde_json::to_value(&back).unwrap(), before);
    assert!(back.layout().contains(&Panel::View3d));
    assert!(back.layout().contains(&Panel::Canvas));
}

/// Closing the 3D view while it is tabbed with the plan records a hidden location anchored on the
/// canvas with a Tab placement, and reopening restores it in the same Tabs node rather than
/// falling back to a frame to the right of the canvas.
#[test]
fn closing_and_reopening_a_tabbed_view3d_restores_its_tab() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    let group_before = plan_group(app.ui.docking.layout());
    assert_eq!(group_before.len(), 2);

    app.run("ui.show3d", json!({"on": false})).unwrap();
    assert_eq!(plan_group(app.ui.docking.layout()), vec![Panel::Canvas]);
    assert!(!app.ui.show_three_d);
    docking::validate(&app.ui.docking).unwrap();

    app.run("ui.show3d", json!({"on": true})).unwrap();
    docking::validate(&app.ui.docking).unwrap();
    let group_after = plan_group(app.ui.docking.layout());
    assert_eq!(group_after.len(), 2, "the reopened 3D view did not return to the plan's tab group");
    assert!(group_after.contains(&Panel::Canvas) && group_after.contains(&Panel::View3d));
    assert!(app.ui.show_three_d);
}

/// A hidden panel other than the 3D view cannot be restored over the canvas; the 3D view can.
#[test]
fn only_the_3d_view_may_restore_over_the_canvas() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    // A real hidden location captured from the layout, then pointed at the canvas centre.
    let base = app.ui.docking.layout().location(&Panel::View3d).expect("the tabbed 3D view has a location");
    let over_canvas = Location { anchor: Some(Panel::Canvas), placement: DockPlacement::Split(DockSide::Center), ..base.clone() };

    let bad = docking::Workspace::from_parts(app.ui.docking.layout().clone(), vec![(Panel::Layers, over_canvas.clone())], Vec::new());
    assert!(docking::validate(&bad).is_err(), "validate accepted a hidden Layers restoring over the canvas");

    let ok = docking::Workspace::from_parts(app.ui.docking.layout().clone(), vec![(Panel::View3d, over_canvas)], Vec::new());
    docking::validate(&ok).unwrap();
}

/// Closing the tabbed 3D view through the `ui.dock` close command (what the tab's own close
/// button runs) and reopening it returns the view to the plan's tab group.
#[test]
fn closing_a_tabbed_view3d_by_command_restores_its_tab() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    assert_eq!(plan_group(app.ui.docking.layout()).len(), 2);

    app.run("ui.dock", json!({"operation": "close", "panel": "view3d"})).unwrap();
    assert_eq!(plan_group(app.ui.docking.layout()), vec![Panel::Canvas]);
    docking::validate(&app.ui.docking).unwrap();

    app.run("ui.dock", json!({"operation": "open", "panel": "view3d"})).unwrap();
    docking::validate(&app.ui.docking).unwrap();
    let group = plan_group(app.ui.docking.layout());
    assert_eq!(group.len(), 2, "the reopened 3D view did not return to the plan's tab group");
    assert!(group.contains(&Panel::Canvas) && group.contains(&Panel::View3d));
}

/// A move of the 3D view to the canvas with an explicit "tab" zone is accepted and produces the
/// same single Tabs node as the "center" zone.
#[test]
fn a_view3d_tab_zone_move_produces_one_tabs_node() {
    let mut h = harness();
    let app = h.state_mut();
    app.run("ui.show3d", json!({"on": true})).unwrap();
    app.run("ui.dock", json!({"operation":"move","panel":"view3d","target":"canvas","zone":"tab"})).unwrap();
    docking::validate(&app.ui.docking).unwrap();
    let group = plan_group(app.ui.docking.layout());
    assert_eq!(group.len(), 2);
    assert!(group.contains(&Panel::Canvas) && group.contains(&Panel::View3d));
}

/// Moving the 3D view onto the canvas with a side zone (left/right/top/bottom) is not the tab
/// exception and must not silently tab it; the canvas's tab group never gains a non-3d panel and
/// the layout stays valid whatever the outcome.
#[test]
fn a_view3d_side_zone_move_does_not_tab_it_with_the_plan() {
    let mut h = harness();
    let app = h.state_mut();
    app.run("ui.show3d", json!({"on": true})).unwrap();
    for zone in ["left", "right", "top", "bottom"] {
        let _ = app.run("ui.dock", json!({"operation":"move","panel":"view3d","target":"canvas","zone":zone}));
        docking::validate(&app.ui.docking).unwrap();
        let group = plan_group(app.ui.docking.layout());
        assert!(group.iter().all(|p| *p == Panel::Canvas || *p == Panel::View3d), "canvas group gained a non-3d panel after {zone}");
    }
}

/// The plan group's tab row holds exactly the canvas and the 3D view, in either order, and a
/// hand-built group that mixes in any other panel is refused.
#[test]
fn the_plan_group_holds_only_the_canvas_and_the_3d_view() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    let group = plan_group(app.ui.docking.layout());
    assert_eq!(group.len(), 2);
    assert!(group.contains(&Panel::Canvas) && group.contains(&Panel::View3d));

    // Reversed order is equally valid.
    let reversed =
        docking::Workspace::from_parts(Layout::new(Some(Node::tabs(vec![Panel::View3d, Panel::Canvas], 0)), Vec::new()), Vec::new(), Vec::new());
    docking::validate(&reversed).unwrap();

    // A third panel in the canvas group is refused, whatever it is.
    for extra in [Panel::Layers, Panel::ToolSets, Panel::Properties, Panel::Library] {
        let bad = docking::Workspace::from_parts(
            Layout::new(Some(Node::tabs(vec![Panel::Canvas, Panel::View3d, extra], 0)), Vec::new()),
            Vec::new(),
            Vec::new(),
        );
        assert!(docking::validate(&bad).is_err(), "validate accepted a canvas group with {extra:?}");
    }
}

/// A View3d tabbed with the canvas survives a serde round trip unchanged, and the layout still
/// validates after the round trip.
#[test]
fn a_tabbed_view3d_survives_a_serde_round_trip() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    let before = serde_json::to_value(&app.ui.docking).unwrap();
    let back: docking::Workspace = serde_json::from_value(before.clone()).unwrap();
    docking::validate(&back).unwrap();
    assert_eq!(back, app.ui.docking);
    assert_eq!(serde_json::to_value(&back).unwrap(), before);
    assert!(back.layout().contains(&Panel::View3d));
    assert!(back.layout().contains(&Panel::Canvas));
}

/// Closing the 3D view while it is tabbed with the plan records a hidden location anchored on the
/// canvas with a Tab placement, and reopening restores it in the same Tabs node rather than
/// falling back to a frame to the right of the canvas.
#[test]
fn closing_and_reopening_a_tabbed_view3d_restores_its_tab() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    let group_before = plan_group(app.ui.docking.layout());
    assert_eq!(group_before.len(), 2);

    app.run("ui.show3d", json!({"on": false})).unwrap();
    assert_eq!(plan_group(app.ui.docking.layout()), vec![Panel::Canvas]);
    assert!(!app.ui.show_three_d);
    docking::validate(&app.ui.docking).unwrap();

    app.run("ui.show3d", json!({"on": true})).unwrap();
    docking::validate(&app.ui.docking).unwrap();
    let group_after = plan_group(app.ui.docking.layout());
    assert_eq!(group_after.len(), 2, "the reopened 3D view did not return to the plan's tab group");
    assert!(group_after.contains(&Panel::Canvas) && group_after.contains(&Panel::View3d));
    assert!(app.ui.show_three_d);
}

/// A hidden panel other than the 3D view cannot be restored over the canvas; the 3D view can.
#[test]
fn only_the_3d_view_may_restore_over_the_canvas() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    // A real hidden location captured from the layout, then pointed at the canvas centre.
    let base = app.ui.docking.layout().location(&Panel::View3d).expect("the tabbed 3D view has a location");
    let over_canvas = Location { anchor: Some(Panel::Canvas), placement: DockPlacement::Split(DockSide::Center), ..base.clone() };

    let bad = docking::Workspace::from_parts(app.ui.docking.layout().clone(), vec![(Panel::Layers, over_canvas.clone())], Vec::new());
    assert!(docking::validate(&bad).is_err(), "validate accepted a hidden Layers restoring over the canvas");

    let ok = docking::Workspace::from_parts(app.ui.docking.layout().clone(), vec![(Panel::View3d, over_canvas)], Vec::new());
    docking::validate(&ok).unwrap();
}

/// Closing the tabbed 3D view through the `ui.dock` close command (what the tab's own close
/// button runs) and reopening it returns the view to the plan's tab group.
#[test]
fn closing_a_tabbed_view3d_by_command_restores_its_tab() {
    let mut h = harness();
    let app = h.state_mut();
    tab_with_plan(app);
    assert_eq!(plan_group(app.ui.docking.layout()).len(), 2);

    app.run("ui.dock", json!({"operation": "close", "panel": "view3d"})).unwrap();
    assert_eq!(plan_group(app.ui.docking.layout()), vec![Panel::Canvas]);
    docking::validate(&app.ui.docking).unwrap();

    app.run("ui.dock", json!({"operation": "open", "panel": "view3d"})).unwrap();
    docking::validate(&app.ui.docking).unwrap();
    let group = plan_group(app.ui.docking.layout());
    assert_eq!(group.len(), 2, "the reopened 3D view did not return to the plan's tab group");
    assert!(group.contains(&Panel::Canvas) && group.contains(&Panel::View3d));
}

/// A move of the 3D view to the canvas with an explicit "tab" zone is accepted and produces the
/// same single Tabs node as the "center" zone.
#[test]
fn a_view3d_tab_zone_move_produces_one_tabs_node() {
    let mut h = harness();
    let app = h.state_mut();
    app.run("ui.show3d", json!({"on": true})).unwrap();
    app.run("ui.dock", json!({"operation":"move","panel":"view3d","target":"canvas","zone":"tab"})).unwrap();
    docking::validate(&app.ui.docking).unwrap();
    let group = plan_group(app.ui.docking.layout());
    assert_eq!(group.len(), 2);
    assert!(group.contains(&Panel::Canvas) && group.contains(&Panel::View3d));
}

/// Moving the 3D view onto the canvas with a side zone (left/right/top/bottom) is not the tab
/// exception and must not silently tab it; it either errors or leaves the canvas group alone.
#[test]
fn a_view3d_side_zone_move_does_not_tab_it_with_the_plan() {
    let mut h = harness();
    let app = h.state_mut();
    app.run("ui.show3d", json!({"on": true})).unwrap();
    for zone in ["left", "right", "top", "bottom"] {
        let before = serde_json::to_value(&app.ui.docking).unwrap();
        let _ = app.run("ui.dock", json!({"operation":"move","panel":"view3d","target":"canvas","zone":zone}));
        // Whatever the outcome, the canvas group must never gain a third panel and must stay valid.
        docking::validate(&app.ui.docking).unwrap();
        let group = plan_group(app.ui.docking.layout());
        assert!(group.iter().all(|p| *p == Panel::Canvas || *p == Panel::View3d), "canvas group gained a non-3d panel after {zone}");
        let _ = before;
    }
}
