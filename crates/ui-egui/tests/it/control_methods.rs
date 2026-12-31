//! `control.methods` lists what the control channel answers, matching the table in
//! `docs/control-protocol.md`; `ping` answers; an unknown method points to `control.methods` (#843).

use std::collections::BTreeSet;

use cadcraft_engine::Session;
use cadcraft_ui_egui::control::{ControlRequest, Outcome, handle};
use cadcraft_ui_egui::{CadApp, Services};
use serde_json::{Value, json};

fn call(app: &mut CadApp, method: &str, params: Value) -> Value {
    let (req, _reply) = ControlRequest::new(method, params);
    match handle(app, &egui::Context::default(), &req) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } | Outcome::Deferred => Value::Null,
    }
}

fn app() -> CadApp {
    CadApp::new(Session::new(), Services::default())
}

/// The method names in the first column of the doc's method table.
fn documented() -> BTreeSet<String> {
    let doc = include_str!("../../../../docs/control-protocol.md");
    let table = doc.lines().skip_while(|l| !l.starts_with("| Method |")).skip(2).take_while(|l| l.starts_with('|'));
    table.filter_map(|l| l.split('|').nth(1)).flat_map(|cell| cell.split('`').skip(1).step_by(2).map(str::to_string).collect::<Vec<_>>()).collect()
}

fn listed(app: &mut CadApp) -> Vec<Value> {
    let v = call(app, "control.methods", json!({}));
    assert_eq!(v["ok"], true, "{v}");
    v["result"].as_array().cloned().unwrap_or_default()
}

#[test]
fn control_methods_matches_the_documented_table() {
    let mut app = app();
    let methods = listed(&mut app);
    for m in &methods {
        assert!(m["method"].is_string() && m["params"].is_string() && m["description"].as_str().is_some_and(|d| !d.is_empty()), "{m}");
    }
    let names: BTreeSet<String> = methods.iter().filter_map(|m| m["method"].as_str().map(str::to_string)).collect();
    assert_eq!(names.len(), methods.len(), "a method is listed twice");
    let doc = documented();
    assert!(doc.contains("control.methods") && doc.contains("ping"), "{doc:?}");
    assert_eq!(names, doc);
}

#[test]
fn every_listed_method_is_answered() {
    let mut app = app();
    let missing = std::env::temp_dir().join("cadcraft-843-no-such-dir").join("x.dxf");
    let params = json!({"path": missing.to_string_lossy()});
    for m in listed(&mut app) {
        let name = m["method"].as_str().unwrap_or_default();
        let r = call(&mut app, name, params.clone());
        assert!(!r["error"].as_str().is_some_and(|e| e.starts_with("unknown method")), "{name}: {r}");
    }
}

#[test]
fn view3d_stage_switches_the_pane_by_agent_and_by_typed_command() {
    let mut app = app();
    assert_eq!(call(&mut app, "view3d.stage", json!({"stage": "asBuilt"})), json!({"ok": true, "result": {"stage": "asBuilt"}}));
    assert!(app.pane3d.as_built, "the control method flips the pane");
    assert_eq!(call(&mut app, "view3d.stage", json!({"stage": "after"}))["result"]["stage"], "after");
    assert!(!app.pane3d.as_built);
    assert_eq!(call(&mut app, "view3d.stage", json!({"stage": "future"}))["ok"], false);
    assert!(!app.pane3d.as_built, "an unknown stage changes nothing");
    let undo = app.session.state().map(|s| s.undo.len()).unwrap_or_default();
    assert!(app.run("view3d.stage.asbuilt", json!({})).is_ok(), "typed form");
    assert!(app.pane3d.as_built);
    assert!(app.run("view3d.stage.after", json!({})).is_ok(), "typed form");
    assert!(!app.pane3d.as_built);
    assert_eq!(app.session.state().map(|s| s.undo.len()).unwrap_or_default(), undo, "a stage switch takes no undo step");
}

#[test]
fn ping_answers() {
    assert_eq!(call(&mut app(), "ping", json!({})), json!({"ok": true, "result": "pong"}));
}

#[test]
fn unknown_method_points_to_control_methods() {
    let r = call(&mut app(), "help", json!({}));
    assert_eq!(r["ok"], false);
    let e = r["error"].as_str().unwrap_or_default();
    assert!(e.starts_with("unknown method `help`") && e.contains("control.methods"), "{e}");
}

/// `ui.inspect` reports the plan level and the tab drawn for it, with its rect inside `planTabsRect`.
#[test]
fn workspace_view_reports_plan_level_and_level_tab() {
    let mut h = egui_kittest::Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app(),
        );
    h.run_steps(2);
    assert!(h.state_mut().run("home.new", json!({})).is_ok());
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let (req, _reply) = ControlRequest::new("ui.inspect", json!({}));
    let reply = match handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } | Outcome::Deferred => Value::Null,
    };
    let view = &reply["result"]["workspaceView"];
    assert_eq!(view["planLevel"], 0, "{reply}");
    assert_eq!(view["levelTab"]["text"], "Level 1", "{view}");
    assert_eq!(view["levelTab"]["level"], 0, "{view}");
    let num = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    let (strip, tab) = (&reply["result"]["planTabsRect"], &view["levelTab"]["rect"]);
    assert!(num(&tab[2]) > 0.0 && num(&tab[3]) > 0.0, "{tab}");
    assert!(num(&tab[2]) <= num(&strip[2]) && num(&tab[3]) <= num(&strip[3]), "tab {tab} inside strip {strip}");
    let tabs = view["planTabs"].as_array().cloned().unwrap_or_default();
    assert_eq!(tabs.iter().filter(|t| t["active"] == true).count(), 1, "{view}");
}

/// Multiple open plan views: planTabs lists all of them and levelTab is the active one.
#[test]
fn workspace_view_reports_multiple_plan_tabs() {
    let mut h = egui_kittest::Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app(),
        );
    h.run_steps(2);
    assert!(h.state_mut().run("home.new", json!({})).is_ok());
    assert!(h.state_mut().run("planview", json!({"name": "View 1"})).is_ok());
    assert!(h.state_mut().run("planview", json!({"name": "View 2"})).is_ok());
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let (req, _reply) = ControlRequest::new("ui.inspect", json!({}));
    let reply = match handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } | Outcome::Deferred => Value::Null,
    };
    let view = &reply["result"]["workspaceView"];
    let tabs = view["planTabs"].as_array().cloned().unwrap_or_default();
    assert_eq!(tabs.len(), 3, "three tabs drawn");
    assert_eq!(tabs.iter().filter(|t| t["active"] == true).count(), 1, "exactly one active");
    assert_eq!(view["levelTab"]["text"], "View 2", "last opened is active");
}

/// A plan view pinned to a specific level reports that level in levelTab.
#[test]
fn workspace_view_reports_pinned_plan_level() {
    let mut h = egui_kittest::Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app(),
        );
    h.run_steps(2);
    assert!(h.state_mut().run("home.new", json!({})).is_ok());
    assert!(h.state_mut().run("level", json!({"name": "Upper", "elevation": 3.0})).is_ok());
    assert!(h.state_mut().run("planview", json!({"name": "Upper Plan", "level": 1})).is_ok());
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let (req, _reply) = ControlRequest::new("ui.inspect", json!({}));
    let reply = match handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } | Outcome::Deferred => Value::Null,
    };
    let view = &reply["result"]["workspaceView"];
    assert_eq!(view["levelTab"]["text"], "Upper Plan");
    assert_eq!(view["levelTab"]["level"], 1, "pinned to level 1");
}

/// Switching the active plan view updates levelTab.
#[test]
fn workspace_view_switches_active_tab() {
    let mut h = egui_kittest::Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app(),
        );
    h.run_steps(2);
    assert!(h.state_mut().run("home.new", json!({})).is_ok());
    assert!(h.state_mut().run("planview", json!({"name": "View 1"})).is_ok());
    assert!(h.state_mut().run("planview", json!({"name": "View 2"})).is_ok());
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let (req, _reply) = ControlRequest::new("ui.inspect", json!({}));
    let reply = match handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } | Outcome::Deferred => Value::Null,
    };
    assert_eq!(reply["result"]["workspaceView"]["levelTab"]["text"], "View 2");
    assert!(h.state_mut().run("planview.open", json!({"name": "View 1"})).is_ok());
    h.run_steps(3);
    let (req, _reply) = ControlRequest::new("ui.inspect", json!({}));
    let reply = match handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } | Outcome::Deferred => Value::Null,
    };
    assert_eq!(reply["result"]["workspaceView"]["levelTab"]["text"], "View 1", "active tab switched");
}

/// An agent in the window (its requests run inside the agent folders) can't have `ui.render` or
/// `ui.screenshot` write a file outside them; inside them `ui.render` writes, and without roots
/// (`--control`) nothing is checked.
#[test]
fn files_written_for_agents_stay_in_their_folders() {
    use cadcraft_engine::file_access::{AutomationRoots, confine};
    let dir = std::env::temp_dir().join(format!("cadcraft-control-roots-{}", std::process::id()));
    let folder = dir.join("agents");
    std::fs::create_dir_all(&folder).unwrap();
    let roots = AutomationRoots::new(None, Some(&folder)).unwrap();
    let mut app = app();
    let outside = dir.join("outside.png").to_string_lossy().into_owned();
    let inside = folder.join("inside.png").to_string_lossy().into_owned();
    confine(roots.as_ref(), || {
        for method in ["ui.render", "ui.screenshot"] {
            let v = call(&mut app, method, json!({"path": outside}));
            assert_eq!(v["ok"], false, "{method}: {v}");
            assert!(v["error"].as_str().unwrap_or_default().contains("outside the write root"), "{method}: {v}");
        }
        assert_eq!(call(&mut app, "ui.render", json!({"path": inside}))["ok"], true);
    });
    assert_eq!(call(&mut app, "ui.render", json!({"path": outside}))["ok"], true);
    assert!(std::path::Path::new(&outside).is_file() && std::path::Path::new(&inside).is_file());
    let _ = std::fs::remove_dir_all(dir);
}
