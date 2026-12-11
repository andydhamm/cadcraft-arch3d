//! The UI script runner shared by the demo test: replays a JSON script (the format of
//! `tests/acceptance/phase-23/p23lib.inc`) against `CadApp` in an egui_kittest harness and records
//! what the app answered. The same behaviour as the driver in `ui_script.rs`.
//!
//! `{"keyword": "Save"}` or `{"keyword": 1}` clicks a keyword of the running prompt where the
//! command line draws it: by name (exactly, else ignoring ASCII case) or by position from 0. It is
//! refused without a prompt, for a keyword the prompt doesn't offer, or when the widget is drawn
//! outside the command line or the window. Answers `{"at": [x, y], "keyword": k}`.
//!
//! `{"see": "tr0"}` or `{"see": "wall/w0/right"}` asks the control method `view3d.see` whether a pick
//! at the target's projected centre strikes it in the 3D view as it is now. Answers with that
//! method's reply when it is visible; otherwise the step fails with an error saying the target is
//! `not visible`, and what the pick struck.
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

/// How the app starts, the script's `launch` key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launch {
    /// No file on the command line: no drawing open, the start page.
    None,
    /// An empty Drawing1 open, as the interface before phase 23 started.
    Drawing,
    /// As `--sample`.
    Sample,
}

impl Launch {
    fn from_script(script: &Value) -> Result<Self, String> {
        match script.get("launch").and_then(Value::as_str) {
            None | Some("none") => Ok(Self::None),
            Some("drawing") => Ok(Self::Drawing),
            Some("sample") => Ok(Self::Sample),
            Some(other) => Err(format!("unknown launch {other:?}")),
        }
    }
}

/// The native app for one run of the script, as apps/cadcraft starts: from `ui` (a loaded
/// workspace file) or, with none, a first run. `Launch::Drawing` opens Drawing1 first and
/// `Launch::Sample` the sample.
pub fn build(ui: Option<UiState>, launch: Launch, metric: bool, size: [f32; 2], rs: Option<&egui_wgpu::RenderState>) -> App {
    cadcraft_ui_egui::start_page::install_library_readers();
    let session = if launch == Launch::Drawing { Session::new() } else { Session::empty() };
    let mut app = CadApp::new(session, Services::default());
    // The setting File > New reads for metric or feet and inches.
    app.session.settings.measureinit = metric;
    match ui {
        Some(ui) => app.ui = ui,
        None => app.start_first_run(),
    }
    if let Some(rs) = rs {
        app.set_wgpu(rs, None);
    }
    if launch == Launch::Sample {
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

/// The app for a web-host script: from a stored layout string (or `None` for a first run), as
/// apps/cadcraft-web starts it. `Launch::Drawing` always opens Drawing1.
pub fn build_web(stored_layout: Option<&str>, launch: Launch, metric: bool, size: [f32; 2], rs: Option<&egui_wgpu::RenderState>) -> App {
    cadcraft_ui_egui::start_page::install_library_readers();
    let session = if launch == Launch::Drawing { Session::new() } else { CadApp::web_start_session(stored_layout, false) };
    let mut app = CadApp::for_web(session, Services::default(), stored_layout);
    // The setting File > New reads for metric or feet and inches.
    app.session.settings.measureinit = metric;
    if let Some(rs) = rs {
        app.set_wgpu(rs, None);
    }
    if launch == Launch::Sample {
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

pub fn click(h: &mut App, step: &Value) -> Result<Value, String> {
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
    h.run_steps(1);
    Ok(json!({}))
}

pub fn key(h: &mut App, name: &str) -> Result<Value, String> {
    let key = egui::Key::from_name(name).ok_or_else(|| format!("unknown key {name:?}"))?;
    for pressed in [true, false] {
        h.event(Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE });
        if pressed {
            h.run_steps(1);
        }
    }
    h.run_steps(1);
    Ok(json!({}))
}

fn label(h: &mut App, text: &str, index: Option<usize>) -> Result<Value, String> {
    let nodes: Vec<_> = h.query_all_by_label(text).collect();
    match (nodes.len(), index) {
        (0, _) => Err(format!("no widget is labelled {text:?}")),
        (n, Some(i)) if i >= n => Err(format!("{n} widgets are labelled {text:?}, so \"index\" must be under {n}")),
        (_, Some(i)) => {
            nodes[i].click();
            Ok(json!({}))
        }
        (1, None) => {
            nodes[0].click();
            Ok(json!({}))
        }
        (n, None) => Err(format!("{n} widgets are labelled {text:?}")),
    }
}

/// Turns the wheel `lines` lines over a window point: `{"scroll": [x, y], "lines": -8}`. Negative
/// lines scroll the content up (further down a list).
fn scroll(h: &mut App, step: &Value) -> Result<Value, String> {
    let pos = point(step.get("scroll")).map_err(|e| e.replace("click", "scroll"))?;
    let lines = step.get("lines").and_then(Value::as_f64).filter(|l| l.is_finite() && l.abs() <= 1000.0).ok_or("scroll needs \"lines\", a number")?;
    h.event(Event::PointerMoved(pos));
    h.run_steps(1);
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        source: egui::MouseWheelSource::Unknown,
        delta: vec2(0.0, lines as f32),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    Ok(json!({}))
}

/// Types `text` into whatever has the keyboard, as one text event.
fn type_text(h: &mut App, text: &str) -> Result<Value, String> {
    h.event(Event::Text(text.to_owned()));
    h.run_steps(1);
    Ok(json!({}))
}

/// The window point of the drawing point `[x, y]`, from the plan's rect and view in `ui.inspect`.
fn plan_point(h: &mut App, v: Option<&Value>) -> Result<egui::Pos2, String> {
    let world = point(v).map_err(|e| e.replace("click", "plan"))?;
    let seen = control_call(h, "ui.inspect", json!({}));
    let reply = &seen["reply"];
    let num = |v: &Value| v.as_f64().filter(|x| x.is_finite());
    let rect: Vec<f64> = reply["canvasRect"].as_array().map(|a| a.iter().filter_map(num).collect()).unwrap_or_default();
    let centre: Vec<f64> = reply["view"]["center"].as_array().map(|a| a.iter().filter_map(num).collect()).unwrap_or_default();
    let height = num(&reply["view"]["height"]).filter(|h| *h > 0.0);
    let (Some(height), 4, 2) = (height, rect.len(), centre.len()) else {
        return Err("plan needs an open drawing and a drawn plan panel".into());
    };
    let scale = rect[3] / height;
    let x = rect[0] + rect[2] / 2.0 + (f64::from(world.x) - centre[0]) * scale;
    let y = rect[1] + rect[3] / 2.0 - (f64::from(world.y) - centre[1]) * scale;
    if x < rect[0] || x > rect[0] + rect[2] || y < rect[1] || y > rect[1] + rect[3] {
        return Err(format!("the drawing point [{}, {}] is outside the plan panel at this zoom", world.x, world.y));
    }
    Ok(pos2(x as f32, y as f32))
}

/// Clicks the plan at a drawing point.
fn plan_click(h: &mut App, step: &Value) -> Result<Value, String> {
    let at = plan_point(h, step.get("plan"))?;
    let mut as_click = step.clone();
    as_click["click"] = json!([at.x, at.y]);
    click(h, &as_click)?;
    Ok(json!({"at": [at.x, at.y]}))
}

/// Clicks a keyword widget of the command line (the `keyword` step).
fn keyword(h: &mut App, wanted: &Value, size: [f32; 2]) -> Result<Value, String> {
    let seen = control_call(h, "cmdline.state", json!({}));
    let state = seen.get("reply").ok_or("cmdline.state failed")?;
    if state.get("running").is_none_or(Value::is_null) {
        return Err("keyword needs a running prompt".into());
    }
    let widgets = state.get("keywordWidgets").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let name = |w: &Value| w.get("keyword").and_then(Value::as_str).map(str::to_owned);
    let found = match wanted {
        Value::String(k) => widgets
            .iter()
            .find(|w| name(w).is_some_and(|n| n == *k))
            .or_else(|| widgets.iter().find(|w| name(w).is_some_and(|n| n.eq_ignore_ascii_case(k)))),
        v => v.as_u64().and_then(|n| usize::try_from(n).ok()).and_then(|n| widgets.get(n)),
    };
    let Some((widget, k)) = found.and_then(|w| Some((w, name(w)?))) else {
        let offered: Vec<String> = widgets.iter().filter_map(name).collect();
        return Err(format!("no keyword {wanted} at this prompt; its keywords are [{}]", offered.join(", ")));
    };
    let rect = |v: Option<&Value>| -> Option<egui::Rect> {
        let a = v?.as_array()?;
        let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x as f32);
        Some(egui::Rect::from_min_size(pos2(n(0)?, n(1)?), vec2(n(2)?, n(3)?)))
    };
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(size[0], size[1]));
    let (Some(r), Some(line)) = (rect(widget.get("rect")), rect(state.get("rect"))) else {
        return Err(format!("the keyword {k} has no drawn rect"));
    };
    if !window.expand(0.5).contains_rect(r) || !line.expand(0.5).contains_rect(r) {
        return Err(format!("the keyword {k} is drawn outside the command line or the window"));
    }
    let at = r.center();
    click(h, &json!({"click": [at.x, at.y]}))?;
    Ok(json!({"at": [at.x, at.y], "keyword": k}))
}

/// Whether the 3D view shows `target` (the `see` step).
fn see(h: &mut App, target: &Value) -> Value {
    let name = target.as_str().map_or_else(|| target.to_string(), str::to_owned);
    let hidden = |why: &str| failed(format!("{name} is not visible in the 3D view: {why}"));
    let seen = control_call(h, "view3d.see", json!({"target": target}));
    if seen["ok"] != true {
        return hidden(seen["error"].as_str().unwrap_or("the control method failed"));
    }
    let reply = &seen["reply"];
    if reply["visible"] == true {
        return seen;
    }
    let at = reply["at"].as_array().and_then(|a| Some(format!("[{}, {}]", a.first()?, a.get(1)?)));
    let struck = reply["struck"].as_str().unwrap_or("nothing");
    hidden(&format!("the pick at {} strikes {struck}", at.as_deref().unwrap_or("[no point]")))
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
pub fn run_script(script: &Value, out: Option<&std::path::Path>) -> Result<Value, String> {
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
    let launch = Launch::from_script(script)?;
    // Once per run: the render state outlives a restart.
    let rs = render.then(render_state);
    let mut h = if host == "web" {
        let stored = profile_value.and_then(|v| if v.is_null() { None } else { Some(serde_json::to_string(v).unwrap_or_default()) });
        build_web(stored.as_deref(), launch, metric, size, rs.as_ref())
    } else {
        build(profile, launch, metric, size, rs.as_ref())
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
                    let index = map.get("index").and_then(Value::as_u64).map(|i| i as usize);
                    answer(label(&mut h, &name, index))
                } else if let Some(wanted) = map.get("keyword") {
                    answer(keyword(&mut h, wanted, size))
                } else if let Some(target) = map.get("see") {
                    see(&mut h, target)
                } else if map.contains_key("plan") {
                    answer(plan_click(&mut h, step))
                } else if map.contains_key("scroll") {
                    answer(scroll(&mut h, step))
                } else if let Some(typed) = text("text") {
                    answer(type_text(&mut h, &typed))
                } else if let Some(name) = text("shot") {
                    answer(shot(&mut h, &name, out, render))
                } else if map.contains_key("restart") {
                    if host == "web" {
                        let stored = if let Some(profile) = map.get("profile") {
                            if profile.is_null() {
                                json!({
                                    "version": 4,
                                    "docking": h.state().ui.docking,
                                    "showToolsets": h.state().ui.show_toolsets,
                                    "showPalettes": h.state().ui.show_palettes,
                                    "workspace": h.state().ui.workspace,
                                    "inactive": h.state().ui.inactive,
                                })
                            } else {
                                match workspace_file::to_file_value(&h.state().ui) {
                                    Ok(mut file) => {
                                        if let Some(obj) = file.get_mut("workspace").and_then(Value::as_object_mut) {
                                            if let Some(p) = profile.as_object() {
                                                for (k, v) in p {
                                                    obj.insert(k.clone(), v.clone());
                                                }
                                            }
                                        }
                                        file
                                    }
                                    Err(e) => return Ok(failed(format!("the profile does not load: {e}"))),
                                }
                            }
                        } else {
                            json!({
                                "version": 4,
                                "docking": h.state().ui.docking,
                                "showToolsets": h.state().ui.show_toolsets,
                                "showPalettes": h.state().ui.show_palettes,
                                "workspace": h.state().ui.workspace,
                                "inactive": h.state().ui.inactive,
                            })
                        };
                        drop(h);
                        let text = stored.to_string();
                        h = build_web(Some(&text), Launch::None, metric, size, rs.as_ref());
                        json!({"ok": true, "reply": {}})
                    } else {
                        if let Some(profile) = map.get("profile") {
                            if !profile.is_null() {
                                match workspace_file::from_file_value(profile) {
                                    Ok(ui) => {
                                        drop(h);
                                        h = build(Some(ui), Launch::None, metric, size, rs.as_ref());
                                        json!({"ok": true, "reply": {}})
                                    }
                                    Err(e) => failed(format!("the profile does not load: {e}")),
                                }
                            } else {
                                match workspace_file::to_file_value(&h.state().ui).and_then(|v| workspace_file::from_file_value(&v)) {
                                    Ok(ui) => {
                                        drop(h);
                                        h = build(Some(ui), Launch::None, metric, size, rs.as_ref());
                                        json!({"ok": true, "reply": {}})
                                    }
                                    Err(e) => failed(format!("the workspace file could not be written: {e}")),
                                }
                            }
                        } else {
                            match workspace_file::to_file_value(&h.state().ui).and_then(|v| workspace_file::from_file_value(&v)) {
                                Ok(ui) => {
                                    drop(h);
                                    h = build(Some(ui), Launch::None, metric, size, rs.as_ref());
                                    json!({"ok": true, "reply": {}})
                                }
                                Err(e) => failed(format!("the workspace file could not be written: {e}")),
                            }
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
