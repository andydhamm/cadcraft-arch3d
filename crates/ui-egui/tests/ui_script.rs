//! A generic UI script driver: replays a JSON script against the real interface (`CadApp` in an
//! egui_kittest harness) and records what the app answered. The acceptance checks of phase 23
//! write the scripts and make every assertion; see `tests/acceptance/phase-23/p23lib.inc` for the
//! script format.
//!
//! `CADCRAFT_UI_SCRIPT` is the script's path and `CADCRAFT_UI_OUT` an existing directory that
//! receives `result.json` and the `shot` PNGs. Without a script the test runs a built-in one.
use cadcraft_engine::Session;
use cadcraft_ui_egui::control::{self, ControlRequest, Outcome};
use cadcraft_ui_egui::{CadApp, Services, UiState, workspace_file};
use egui::{Event, Modifiers, PointerButton, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::{Value, json};

type App = Harness<'static, CadApp>;

/// A software-or-hardware wgpu render state on the primary backends (Vulkan/Metal/DX12).
fn render_state() -> egui_wgpu::RenderState {
    let mut setup = egui_kittest::wgpu::default_wgpu_setup();
    if let egui_wgpu::WgpuSetup::CreateNew(create) = &mut setup {
        create.instance_descriptor.backends = egui_wgpu::wgpu::Backends::PRIMARY;
    }
    egui_kittest::wgpu::create_render_state(setup, Default::default())
}

/// The app for one run of the script: from `ui` (a loaded workspace file) or the defaults,
/// with the sample open when `sample`.
fn build(ui: Option<UiState>, sample: bool, metric: bool, size: [f32; 2], rs: Option<&egui_wgpu::RenderState>) -> App {
    cadcraft_ui_egui::start_page::install_library_readers();
    let mut app = CadApp::new(Session::new(), Services::default());
    // The setting File > New reads for metric or feet and inches.
    app.session.settings.measureinit = metric;
    if let Some(ui) = ui {
        app.ui = ui;
    }
    if let Some(rs) = rs {
        app.set_wgpu(rs, None);
    }
    if sample {
        // A failed sample shows in the first inspect; the script's own steps report it.
        let _ = app.run("ui.sample", json!({}));
    }
    let mut builder = Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_pixels_per_point(1.0)
        .with_size(vec2(size[0], size[1]));
    if let Some(rs) = rs {
        builder = builder.renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs.clone()));
    }
    let mut h = builder.build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(3);
    h
}

/// The app for a web-host script: from a stored layout string (or `None` for a first run),
/// with the sample open when `sample`.
fn build_web(stored_layout: Option<&str>, sample: bool, metric: bool, size: [f32; 2], rs: Option<&egui_wgpu::RenderState>) -> App {
    cadcraft_ui_egui::start_page::install_library_readers();
    let mut app = CadApp::for_web(Session::new(), Services::default(), stored_layout);
    // The setting File > New reads for metric or feet and inches.
    app.session.settings.measureinit = metric;
    if let Some(rs) = rs {
        app.set_wgpu(rs, None);
    }
    if sample {
        // A failed sample shows in the first inspect; the script's own steps report it.
        let _ = app.run("ui.sample", json!({}));
    }
    let mut builder = Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_pixels_per_point(1.0)
        .with_size(vec2(size[0], size[1]));
    if let Some(rs) = rs {
        builder = builder.renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs.clone()));
    }
    let mut h = builder.build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(3);
    h
}

fn answer(reply: Result<Value, String>) -> Value {
    match reply {
        Ok(reply) => json!({"ok": true, "reply": reply}),
        Err(error) => json!({"ok": false, "error": error}),
    }
}

fn failed(error: impl Into<String>) -> Value {
    json!({"ok": false, "error": error.into()})
}

/// A control-interface method through the dispatcher `--control` uses.
fn control_call(h: &mut App, method: &str, params: Value) -> Value {
    let ctx = h.ctx.clone();
    let (req, _pending) = ControlRequest::new(method, params);
    match control::handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(reply) => match reply.get("ok").and_then(Value::as_bool) {
            Some(true) => json!({"ok": true, "reply": reply.get("result").cloned().unwrap_or(Value::Null)}),
            _ => failed(reply.get("error").and_then(Value::as_str).unwrap_or("the control method failed")),
        },
        Outcome::Screenshot { .. } => failed("that method takes a screenshot; use the shot step"),
    }
}

fn point(v: Option<&Value>) -> Result<egui::Pos2, String> {
    let a = v.and_then(Value::as_array).filter(|a| a.len() == 2).ok_or("click needs [x, y]")?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).ok_or("click needs two numbers");
    Ok(pos2(n(0)? as f32, n(1)? as f32))
}

fn click(h: &mut App, step: &Value) -> Result<Value, String> {
    let pos = point(step.get("click"))?;
    let button = match step.get("button").and_then(Value::as_str) {
        None | Some("primary") => PointerButton::Primary,
        Some("secondary") => PointerButton::Secondary,
        Some(other) => return Err(format!("unknown button {other:?}")),
    };
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerButton { pos, button, pressed: false, modifiers: Modifiers::NONE });
    Ok(json!({}))
}

fn key(h: &mut App, name: &str) -> Result<Value, String> {
    let key = egui::Key::from_name(name).ok_or_else(|| format!("unknown key {name:?}"))?;
    for pressed in [true, false] {
        h.event(Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE });
        if pressed {
            h.run_steps(1);
        }
    }
    Ok(json!({}))
}

fn label(h: &mut App, text: &str) -> Result<Value, String> {
    let nodes: Vec<_> = h.query_all_by_label(text).collect();
    match nodes.len() {
        1 => {
            nodes[0].click();
            Ok(json!({}))
        }
        0 => Err(format!("no widget is labelled {text:?}")),
        n => Err(format!("{n} widgets are labelled {text:?}")),
    }
}

fn shot(h: &mut App, name: &str, out: Option<&std::path::Path>, render: bool) -> Result<Value, String> {
    if !render {
        return Err("shot needs \"render\": true".into());
    }
    let out = out.ok_or("shot needs CADCRAFT_UI_OUT")?;
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("{name:?} is not a plain file name"));
    }
    let img = h.render()?;
    img.save(out.join(name)).map_err(|e| e.to_string())?;
    Ok(json!({"width": img.width(), "height": img.height()}))
}

/// Runs `script`; the `result.json` content: `{"steps": [..], "profile": ..}`. An unreadable
/// profile is the only error.
fn run_script(script: &Value, out: Option<&std::path::Path>) -> Result<Value, String> {
    let size = script
        .get("size")
        .and_then(Value::as_array)
        .and_then(|a| Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32]))
        .filter(|s| s.iter().all(|v| v.is_finite() && *v >= 16.0 && *v <= 8192.0))
        .unwrap_or([1600.0, 900.0]);
    let render = script.get("render").and_then(Value::as_bool).unwrap_or(false);
    let host = script.get("host").and_then(Value::as_str).unwrap_or("native");
    let metric = script.get("measurement").and_then(Value::as_str) != Some("imperial");
    let profile_value = script.get("profile");
    let profile = if host == "web" {
        None
    } else {
        match profile_value {
            None | Some(Value::Null) => None,
            Some(v) => Some(workspace_file::from_file_value(v).map_err(|e| format!("the profile does not load: {e}"))?),
        }
    };
    let sample = script.get("launch").and_then(Value::as_str) == Some("sample");
    // Once per run: the render state outlives a restart.
    let rs = render.then(render_state);
    let mut h = if host == "web" {
        let stored = profile_value.and_then(|v| if v.is_null() { None } else { Some(serde_json::to_string(v).unwrap_or_default()) });
        build_web(stored.as_deref(), sample, metric, size, rs.as_ref())
    } else {
        build(profile, sample, metric, size, rs.as_ref())
    };
    let empty = Vec::new();
    let steps = script.get("steps").and_then(Value::as_array).unwrap_or(&empty);
    let mut results = Vec::with_capacity(steps.len());
    for step in steps {
        let result = match step.as_object() {
            None => failed("a step must be an object"),
            Some(map) => {
                let params = || map.get("params").cloned().unwrap_or_else(|| json!({}));
                let text = |k: &str| map.get(k).and_then(Value::as_str).map(str::to_owned);
                if let Some(id) = text("run") {
                    answer(h.state_mut().run(&id, params()))
                } else if let Some(method) = text("control") {
                    control_call(&mut h, &method, params())
                } else if map.contains_key("inspect") {
                    control_call(&mut h, "ui.inspect", json!({}))
                } else if map.contains_key("click") {
                    answer(click(&mut h, step))
                } else if let Some(name) = text("key") {
                    answer(key(&mut h, &name))
                } else if let Some(name) = text("label") {
                    answer(label(&mut h, &name))
                } else if let Some(name) = text("shot") {
                    answer(shot(&mut h, &name, out, render))
                } else if map.contains_key("restart") {
                    if host == "web" {
                        let stored = json!({
                            "version": 4,
                            "docking": h.state().ui.docking,
                            "showToolsets": h.state().ui.show_toolsets,
                            "showPalettes": h.state().ui.show_palettes,
                            "workspace": h.state().ui.workspace,
                            "inactive": h.state().ui.inactive,
                        });
                        drop(h);
                        let text = stored.to_string();
                        h = build_web(Some(&text), false, metric, size, rs.as_ref());
                        json!({"ok": true, "reply": {}})
                    } else {
                        match workspace_file::to_file_value(&h.state().ui).and_then(|v| workspace_file::from_file_value(&v)) {
                            Ok(ui) => {
                                drop(h);
                                h = build(Some(ui), false, metric, size, rs.as_ref());
                                json!({"ok": true, "reply": {}})
                            }
                            Err(e) => failed(format!("the workspace file could not be written: {e}")),
                        }
                    }
                } else {
                    failed(format!("unknown step {}", step))
                }
            }
        };
        h.run_steps(3);
        results.push(result);
    }
    let profile = workspace_file::to_file_value(&h.state().ui).unwrap_or(Value::Null);
    Ok(json!({"steps": results, "profile": profile}))
}

fn builtin() -> Value {
    json!({"steps": [{"inspect": true}, {"run": "no.such.command"}, {"frobnicate": 1}]})
}

fn assert_builtin(result: &Value) {
    let steps = result["steps"].as_array().expect("steps");
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0]["ok"], true, "inspect: {}", steps[0]);
    assert!(steps[0]["reply"].get("window").is_some(), "inspect has a window: {}", steps[0]);
    assert_eq!(steps[1]["ok"], false, "an unknown command is an error");
    assert_eq!(steps[2]["ok"], false, "an unknown step key is an error result");
}

#[test]
fn script_runs() {
    let Some(path) = std::env::var_os("CADCRAFT_UI_SCRIPT") else {
        assert_builtin(&run_script(&builtin(), None).expect("the built-in script runs"));
        return;
    };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read the script {path:?}: {e}"));
    let script: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("the script is not JSON: {e}"));
    let out = std::path::PathBuf::from(std::env::var_os("CADCRAFT_UI_OUT").expect("CADCRAFT_UI_OUT must name a directory"));
    let result = run_script(&script, Some(&out)).unwrap_or_else(|e| panic!("{e}"));
    let bytes = serde_json::to_vec_pretty(&result).expect("serialize result.json");
    std::fs::write(out.join("result.json"), bytes).expect("write result.json");
}

#[test]
fn script_reports_an_unknown_command_as_an_error() {
    assert_builtin(&run_script(&builtin(), None).expect("the built-in script runs"));
}

#[test]
fn web_first_run_starts_in_home_design() {
    let script = json!({
        "host": "web",
        "steps": [
            {"inspect": true}
        ]
    });
    let result = run_script(&script, None).expect("the script runs");
    let workspace = result["steps"][0]["reply"]["workspaceView"]["name"].clone();
    assert_eq!(workspace, "Home Design", "first run starts in Home Design: {}", result["steps"][0]);
}

#[test]
fn web_panel_layout_keeps_the_workspace_and_both_layouts() {
    let script = json!({
        "host": "web",
        "steps": [
            {"inspect": true},
            {"run": "workspace", "params": {"name": "Drafting"}},
            {"inspect": true},
            {"restart": true},
            {"inspect": true}
        ]
    });
    let result = run_script(&script, None).expect("the script runs");
    let steps = result["steps"].as_array().expect("steps");
    assert_eq!(steps[0]["reply"]["workspaceView"]["name"], "Home Design", "starts in Home Design");
    assert_eq!(steps[2]["reply"]["workspaceView"]["name"], "Drafting", "switched to Drafting");
    assert_eq!(steps[4]["reply"]["workspaceView"]["name"], "Drafting", "restart keeps the active workspace");
}

#[test]
fn web_layout_saved_before_workspaces_becomes_drafting() {
    let script = json!({
        "host": "web",
        "profile": {
            "version": 2,
            "docking": null,
            "showToolsets": true,
            "showPalettes": true
        },
        "steps": [
            {"inspect": true}
        ]
    });
    let result = run_script(&script, None).expect("the script runs");
    let workspace = result["steps"][0]["reply"]["workspaceView"]["name"].clone();
    assert_eq!(workspace, "Home Design", "pre-workspace layout starts in Home Design: {}", result["steps"][0]);
}

#[test]
fn web_unknown_workspace_name_starts_in_home_design() {
    let script = json!({
        "host": "web",
        "profile": {
            "version": 3,
            "workspace": "Unknown Workspace",
            "docking": null,
            "showToolsets": true,
            "showPalettes": true
        },
        "steps": [
            {"inspect": true}
        ]
    });
    let result = run_script(&script, None).expect("the script runs");
    let workspace = result["steps"][0]["reply"]["workspaceView"]["name"].clone();
    assert_eq!(workspace, "Home Design", "unknown workspace name starts in Home Design: {}", result["steps"][0]);
}

#[test]
fn web_non_string_workspace_field_starts_in_home_design() {
    let script = json!({
        "host": "web",
        "profile": {
            "version": 3,
            "workspace": 42,
            "docking": null,
            "showToolsets": true,
            "showPalettes": true
        },
        "steps": [
            {"inspect": true}
        ]
    });
    let result = run_script(&script, None).expect("the script runs");
    let workspace = result["steps"][0]["reply"]["workspaceView"]["name"].clone();
    assert_eq!(workspace, "Home Design", "non-string workspace field starts in Home Design: {}", result["steps"][0]);
}

#[test]
fn web_switching_workspaces_preserves_both_layouts() {
    let script = json!({
        "host": "web",
        "steps": [
            {"inspect": true},
            {"run": "workspace", "params": {"name": "Drafting"}},
            {"inspect": true},
            {"run": "workspace", "params": {"name": "Home Design"}},
            {"inspect": true},
            {"restart": true},
            {"inspect": true},
            {"run": "workspace", "params": {"name": "Drafting"}},
            {"inspect": true}
        ]
    });
    let result = run_script(&script, None).expect("the script runs");
    let steps = result["steps"].as_array().expect("steps");
    assert_eq!(steps[0]["reply"]["workspaceView"]["name"], "Home Design", "starts in Home Design");
    assert_eq!(steps[2]["reply"]["workspaceView"]["name"], "Drafting", "switched to Drafting");
    assert_eq!(steps[4]["reply"]["workspaceView"]["name"], "Home Design", "switched back to Home Design");
    assert_eq!(steps[6]["reply"]["workspaceView"]["name"], "Home Design", "restart keeps active workspace");
    assert_eq!(steps[8]["reply"]["workspaceView"]["name"], "Drafting", "switching to Drafting works after restart");
}

#[test]
fn web_layout_with_empty_inactive_object_restores() {
    let script = json!({
        "host": "web",
        "profile": {
            "version": 3,
            "workspace": "Drafting",
            "inactive": {},
            "docking": null,
            "showToolsets": true,
            "showPalettes": true
        },
        "steps": [
            {"inspect": true}
        ]
    });
    let result = run_script(&script, None).expect("the script runs");
    let workspace = result["steps"][0]["reply"]["workspaceView"]["name"].clone();
    assert_eq!(workspace, "Drafting", "layout with empty inactive object restores workspace: {}", result["steps"][0]);
}
