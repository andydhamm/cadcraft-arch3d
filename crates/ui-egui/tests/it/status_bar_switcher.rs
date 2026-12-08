use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

fn harness() -> Harness<'static, CadApp> {
    let app = CadApp::new(Session::new(), Services::default());
    let mut h = Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(vec2(1600.0, 900.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(3);
    h
}

#[test]
fn status_bar_switcher_shows_the_active_workspace() {
    let mut h = harness();
    assert_eq!(h.get_by_label("Workspace").accesskit_node().value().as_deref(), Some("Drafting"));
    h.state_mut().ui.workspace = cadcraft_ui_egui::workspaces::WorkspaceKind::HomeDesign;
    h.run_steps(2);
    assert_eq!(h.get_by_label("Workspace").accesskit_node().value().as_deref(), Some("Home Design"));
}

#[test]
fn status_bar_switcher_switches_workspace() {
    let mut h = harness();
    let start = h.state().ui.workspace;
    assert_eq!(start, cadcraft_ui_egui::workspaces::WorkspaceKind::Drafting);
    let app = h.state_mut();
    cadcraft_ui_egui::workspaces::switch(app, cadcraft_ui_egui::workspaces::WorkspaceKind::HomeDesign).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().ui.workspace, cadcraft_ui_egui::workspaces::WorkspaceKind::HomeDesign);
    assert_eq!(h.get_by_label("Workspace").accesskit_node().value().as_deref(), Some("Home Design"));
    assert_eq!(h.state().ui.toolset_tab, "Architecture");
    assert!(h.state().ui.docking.layout().contains(&cadcraft_ui_egui::docking::Panel::View3d));
}
