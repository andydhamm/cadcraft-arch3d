#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cadcraft_engine::Session;
use egui_kittest::{Harness, kittest::Queryable};

use super::*;
use crate::Services;

/// The window over a closed house of a type `Shell`: board, sheathing, studs, board.
fn window() -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.run("walltype", json!({ "name": "Shell", "layers": layers_param(&first_layers()) })).unwrap();
    app.run("wall", json!({ "points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "type": "Shell", "exterior": true })).unwrap();
    app.run("walltype.list", Value::Null).unwrap();
    assert_eq!(app.ui.dialog.as_deref(), Some(DIALOG));
    let mut h = Harness::builder().with_size(egui::vec2(1000.0, 800.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            let ctx = ui.ctx().clone();
            crate::dialogs::show(app, &ctx);
        },
        app,
    );
    h.run_steps(4);
    h
}

fn shell(h: &Harness<'static, CadApp>) -> WallType {
    h.state().session.doc().unwrap().arch.wall_type("Shell").unwrap().clone()
}

fn thickness(h: &Harness<'static, CadApp>) -> f64 {
    h.state().session.doc().unwrap().arch.walls[0].thickness
}

fn press(h: &mut Harness<'static, CadApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

/// Type `text` in place of what the field called `name` holds.
fn enter(h: &mut Harness<'static, CadApp>, name: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, name).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, name).type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
}

#[test]
fn a_new_thickness_changes_the_walls_at_once_and_undo_takes_it_back() {
    let mut h = window();
    let before = thickness(&h);
    enter(&mut h, "Layer 3: Layer thickness", "0.2");
    assert!((shell(&h).layers[2].thickness - 0.2).abs() < 1e-9, "{:?} {}", shell(&h), h.state().wall_types.refused);
    assert!((thickness(&h) - before - 0.06).abs() < 1e-9);
    h.state_mut().run("undo", json!({})).unwrap();
    assert!((thickness(&h) - before).abs() < 1e-9);
}

#[test]
fn a_refused_change_says_why_and_changes_nothing() {
    let mut h = window();
    let was = shell(&h);
    enter(&mut h, "Layer 1: Layer thickness", "0");
    assert_eq!(shell(&h), was);
    let said = h.state().wall_types.refused.clone();
    assert!(said.contains("layer 1") && !said.contains("walltype"), "{said}");
    assert!(h.query_by_label(&said).is_some(), "the window shows it");
    enter(&mut h, "Layer 1: Layer thickness", "abc");
    assert!(h.state().wall_types.refused.contains("abc"));
}

#[test]
fn layers_are_inserted_moved_and_removed_with_the_main_layer_going_along() {
    let mut h = window();
    h.state_mut().run("walltype.edit", json!({ "name": "Shell", "mainLayer": 3 })).unwrap();
    h.run_steps(2);
    press(&mut h, "Insert Before");
    assert_eq!((shell(&h).layers.len(), shell(&h).main_layer), (5, Some(4)), "{}", h.state().wall_types.refused);
    assert_eq!(shell(&h).layers[0].material, "drywall");
    press(&mut h, "Move to Inside");
    assert_eq!(shell(&h).layers.iter().map(|l| l.material.as_str()).collect::<Vec<_>>(), ["siding", "drywall", "osb", "wood", "drywall"]);
    press(&mut h, "Remove");
    assert_eq!((shell(&h).layers.len(), shell(&h).main_layer), (4, Some(3)));
    assert_eq!(h.state().wall_types.layer, 1);
}

#[test]
fn a_type_in_use_is_not_deleted_and_a_new_one_can_be() {
    let mut h = window();
    press(&mut h, "Delete");
    assert!(h.state().wall_types.refused.contains("w0"), "{}", h.state().wall_types.refused);
    press(&mut h, "New");
    assert_eq!(h.state().wall_types.chosen, "My wall");
    press(&mut h, "Copy");
    assert_eq!(h.state().wall_types.chosen, "My wall 2");
    press(&mut h, "Delete");
    assert!(h.state().session.doc().unwrap().arch.wall_type("My wall 2").is_none());
}

#[test]
fn the_type_is_drawn_with_and_given_to_the_selected_walls() {
    let mut h = window();
    h.state_mut().run("walltype", json!({ "name": "Zone", "layers": layers_param(&first_layers()[2..]) })).unwrap();
    h.run_steps(2);
    press(&mut h, "Zone");
    let walls = json!({ "handles": [cadcraft_doc::arch::object_handle("wall", cadcraft_doc::ArchId(0)).unwrap().hex()] });
    h.state_mut().run("select", walls).unwrap();
    press(&mut h, "Give It to the Selected Walls");
    assert_eq!(h.state().session.doc().unwrap().arch.walls[0].wall_type, "Zone", "{}", h.state().wall_types.refused);
    press(&mut h, "Draw Walls of This Type");
    assert_eq!(h.state().session.doc().unwrap().arch.defaults["wall"], json!({ "type": "Zone" }));
    assert!(h.state().session.prompting());
}

#[test]
fn the_window_opens_from_the_menu_only_and_never_for_a_call() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.run("walltype.list", json!({})).unwrap();
    assert_eq!(app.ui.dialog, None);
    assert!(app.run("walltype.edit", json!({})).is_err());
    app.run("walltype.edit", Value::Null).unwrap();
    assert_eq!(app.ui.dialog.as_deref(), Some(DIALOG));
}
