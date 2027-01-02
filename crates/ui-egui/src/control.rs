//! Programmatic control of the running app (agents, tests, MCP).
//!
//! Methods (JSON lines over the host's transport, `{"id", "method", "params"}`):
//! - `engine.execute {command, params}`: run any command with JSON parameters (no dialogs)
//! - `cmdline.input {text}`: type a line at the command line (exactly like a user, incl. prompts)
//! - `cmdline.script {text}`: run a multi-line script (spaces separate inputs, as in .scr files)
//! - `cmdline.key {key}`: Enter / Escape at the command line
//! - `cmdline.state`: current prompt, keywords, history tail
//! - `plan.see {target}`: whether an arch object is drawn in the plan where a click takes it
//! - `view3d.see {target}`: whether a click at the target's projected centre strikes it in the 3D panel
//! - `view3d.blank {on}`: draw the 3D panel's frame without the scene's meshes
//! - `view3d.stage {stage}`: show the 3D panel's house as built, or as it will be after the remodel
//! - `engine.commands`: every command with menu path, aliases, params and enablement
//! - `drawing.inspect {entities?, layers?, …, limit?}`: drawing summary; entities and full lists opt-in (verifies agent work)
//! - `ui.inspect`: UI state, canvas rect, view, performance
//! - `ui.elements {label?, role?, focused?, in?}`: every widget of the last frame (egui's AccessKit
//!   tree, [`crate::a11y_tree`]) with its panel, and actual egui focus
//! - `ui.menu.list`: the menu tree; `ui.menu.invoke {command}`: like choosing a menu item
//! - `ui.pointer {x, y, space?: "world"|"screen", button?: left|right, action?: click|move}`
//! - `ui.click {x, y, shift?, ctrl?}`, `ui.move {x, y}`: real egui pointer input in screen points
//! - `ui.scroll {x, y, lines?|dy?}`: wheel at a point; `ui.input {events}`: raw events
//! - `ui.wait {frames?, idle?}`: reply after the queued input and `frames` painted frames
//! - `ui.key {key, cmd?, shift?, alt?}`, `ui.text {text}`: synthetic keyboard input
//! - `ui.set {...UiState fields}`, `ui.resize {width?, height?, fullscreen?}`
//! - `ui.screenshot {path?, inline?}`: PNG of the window (inline: `pngBase64` in the reply); `ui.render {path?, width?, height?, fit?, window?,
//!   background?, plot_style?}`: headless render of the drawing (no window needed; fits the drawing
//!   unless `fit` is false or a `window` is given; on the dark canvas unless `background` is
//!   `white`, `paper` or `#rrggbb`; `plot_style` names a plot style table, which plots on white
//!   unless `background` is given, or is `none`; replies `pngBase64`)
//! - `app.open {path}`, `app.save {path?}`, `app.quit`
//! - `guide.play {section|path|steps, pace_ms?, frame_ms?, out?, setup?}`, `guide.status`, `guide.stop`:
//!   replay a guide section in the window ([`crate::replay::live`]); `ui.scroll_to {label, in}`
//! - `control.methods`: this list, with params and a description; `ping`: replies `"pong"`

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::Duration;

use cadcraft_engine::Input;
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::CadApp;

pub type ControlResponse = Value;

pub struct ControlRequest {
    pub method: String,
    pub params: Value,
    pub reply: Sender<ControlResponse>,
    state: Arc<AtomicU8>,
}

/// [`ControlRequest`] states, shared by the app and the transport waiting for the reply.
const QUEUED: u8 = 0;
const STARTED: u8 = 1;
const CANCELLED: u8 = 2;

impl ControlRequest {
    pub fn new(method: impl Into<String>, params: Value) -> (Self, PendingReply) {
        let (tx, rx) = std::sync::mpsc::channel();
        let state = Arc::new(AtomicU8::new(QUEUED));
        (Self { method: method.into(), params, reply: tx, state: state.clone() }, PendingReply { rx, state })
    }

    /// A request from another transport that waits for `reply` itself (the agent link's server,
    /// [`crate::agents`]), which has already claimed it to run.
    pub fn with_reply(method: impl Into<String>, params: Value, reply: Sender<ControlResponse>) -> Self {
        Self { method: method.into(), params, reply, state: Arc::new(AtomicU8::new(QUEUED)) }
    }

    /// Mark the request as started. False when the transport already gave up on it
    /// ([`PendingReply::wait`] timed out): the app must then skip it, since the client was told it
    /// did not run and may send it again.
    pub fn begin(&self) -> bool {
        self.state.compare_exchange(QUEUED, STARTED, Ordering::AcqRel, Ordering::Acquire).is_ok()
    }
}

/// The transport's side of a [`ControlRequest`]: waits for the reply.
pub struct PendingReply {
    rx: Receiver<ControlResponse>,
    state: Arc<AtomicU8>,
}

impl PendingReply {
    /// The reply, or after `timeout` an error that says whether the request can still have
    /// changed anything:
    /// - `{"ok": false, "error": "timeout", "state": "not-run"}`: the app had not started it, and
    ///   now never will. Sending it again is safe.
    /// - `{"ok": false, "error": "timeout", "state": "may-have-run"}`: the app had started it, so
    ///   it may still finish and change the drawing (its late reply is discarded). Inspect before
    ///   sending it again.
    pub fn wait(self, timeout: Duration) -> ControlResponse {
        if let Ok(r) = self.rx.recv_timeout(timeout) {
            return r;
        }
        if self.state.compare_exchange(QUEUED, CANCELLED, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            return json!({"ok": false, "error": "timeout", "state": "not-run"});
        }
        // Started: a reply that arrived just now still counts.
        self.rx.try_recv().unwrap_or_else(|_| json!({"ok": false, "error": "timeout", "state": "may-have-run"}))
    }

    /// The reply if the app has answered, without waiting: a transport that cannot block (the web
    /// shell) polls this once a frame. A request the app dropped without answering reports that.
    pub fn try_reply(&self) -> Option<ControlResponse> {
        match self.rx.try_recv() {
            Ok(reply) => Some(reply),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(json!({"ok": false, "error": "the app dropped the request"})),
        }
    }
}

impl Drop for PendingReply {
    /// A reply nobody waits for any more cancels a request the app has not started, as a timed-out
    /// [`PendingReply::wait`] does: the client was told it failed, so the app must not run it late.
    /// A request the app already started, or answered, is unaffected.
    fn drop(&mut self) {
        let _ = self.state.compare_exchange(QUEUED, CANCELLED, Ordering::AcqRel, Ordering::Acquire);
    }
}

pub enum Outcome {
    Done(Value),
    /// `inline`: the reply carries the PNG (`pngBase64`, `width`, `height`, `bytes`) and no file
    /// is written.
    Screenshot {
        path: Option<String>,
        inline: bool,
    },
    /// The app keeps the request's reply sender and answers in a later frame (`ui.wait`).
    Deferred,
}

#[derive(Clone)]
struct Widget {
    id: egui::Id,
    label: String,
    role: &'static str,
    rect: [f32; 4],
    enabled: bool,
    visible: bool,
    selected: Option<bool>,
}

/// egui temp-data key holding the widgets observed during the current frame.
fn widgets_id() -> egui::Id {
    egui::Id::unique("cadcraft-observed-widgets")
}

pub(crate) fn begin_frame(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Vec<Widget>>(widgets_id()));
}

/// Observe a real response. This never assigns focus or changes input routing.
pub(crate) fn record_widget(ui: &egui::Ui, response: &egui::Response, label: &str, role: &'static str, selected: Option<bool>) {
    if !response.rect.is_finite() || !response.rect.is_positive() {
        return;
    }
    let widget = Widget {
        id: response.id,
        label: label.chars().take(512).collect(),
        role,
        rect: [response.rect.left(), response.rect.top(), response.rect.width(), response.rect.height()],
        enabled: response.enabled(),
        visible: ui.is_rect_visible(response.rect),
        selected,
    };
    ui.ctx().data_mut(|data| {
        let widgets = data.get_temp_mut_or_default::<Vec<Widget>>(widgets_id());
        if let Some(previous) = widgets.iter_mut().find(|previous| previous.id == widget.id) {
            *previous = widget;
        } else if widgets.len() < 2048 {
            widgets.push(widget);
        }
    });
}

fn widgets(ctx: &egui::Context) -> Vec<Widget> {
    ctx.data_mut(|data| data.get_temp::<Vec<Widget>>(widgets_id()).unwrap_or_default())
}

fn focus_json(ctx: &egui::Context) -> Value {
    let focused = ctx.memory(|memory| memory.focused());
    let observed = widgets(ctx);
    let widget = observed.iter().find(|widget| focused == Some(widget.id));
    // The element tree names every widget; a recorded one only where the tree has no node for it.
    let named = focused.and_then(|id| crate::a11y_tree::label_of(ctx, id));
    let (label, role) = match (&named, widget) {
        (Some((label, role)), _) => (Some(label.clone()), Some(role.clone())),
        (None, Some(widget)) => (Some(widget.label.clone()), Some(widget.role.to_owned())),
        (None, None) => (None, None),
    };
    json!({
        "id": focused.map(|id| format!("{:016x}", id.value())),
        "label": label,
        "role": role,
        "keyboardInput": crate::framework::widget_has_keyboard(ctx),
    })
}

/// `ui.elements`: every widget of the last frame's element tree (egui's AccessKit tree, see
/// [`crate::a11y_tree`]) and the recorded widgets the tree has no node for, filtered by `label`,
/// `role`, `focused` and `in` (a region, see [`crate::regions`]). Each with the region its centre
/// is in (`panel`) and whether that centre is inside the window and a region (`visible`).
fn elements(app: &CadApp, ctx: &egui::Context, params: &Value) -> Result<Value, String> {
    let focused = ctx.memory(|memory| memory.focused()).map(|id| id.value());
    let label = params.get("label").and_then(Value::as_str);
    let role = params.get("role").and_then(Value::as_str);
    let want_focused = params.get("focused").and_then(Value::as_bool);
    let size = ctx.content_rect().size();
    let regions = crate::regions::Regions::new(&inspect(app, ctx), &cmdline_state(app), [size.x, size.y]);
    let inside = match params.get("in").and_then(Value::as_str) {
        Some(panel) => Some(regions.panel_rect(panel)?),
        None => None,
    };
    let window = regions.window();
    let entry =
        |id: u64, label: &str, role: &str, value: Option<&str>, rect: egui::Rect, enabled: bool, selected: Option<bool>, seen: Option<bool>| {
            let centre = rect.center();
            let panel = regions.of(centre);
            json!({
                "id": format!("{id:016x}"), "label": label, "role": role, "value": value,
                "rect": [rect.left(), rect.top(), rect.width(), rect.height()], "enabled": enabled,
                "visible": seen.unwrap_or(true) && window.contains(centre) && panel.is_some(), "selected": selected,
                "focused": focused == Some(id), "panel": panel, "source": if seen.is_none() { "tree" } else { "recorded" },
            })
        };
    let keep = |id: u64, r: &str, rect: egui::Rect| {
        role.is_none_or(|want| want == r)
            && want_focused.is_none_or(|want| want == (focused == Some(id)))
            && inside.is_none_or(|area| area.contains(rect.center()))
    };
    let tree = crate::a11y_tree::elements(ctx, label, 4096);
    let in_tree: std::collections::HashSet<u64> = tree.iter().map(|e| e.id).collect();
    let mut out: Vec<Value> = tree
        .iter()
        .filter(|e| keep(e.id, &e.role, e.rect))
        .map(|e| entry(e.id, &e.label, &e.role, e.value.as_deref(), e.rect, e.enabled, e.selected, None))
        .collect();
    for widget in widgets(ctx) {
        let id = widget.id.value();
        let rect = egui::Rect::from_min_size(egui::pos2(widget.rect[0], widget.rect[1]), egui::vec2(widget.rect[2], widget.rect[3]));
        if in_tree.contains(&id) || label.is_some_and(|l| widget.label != l) || !keep(id, widget.role, rect) {
            continue;
        }
        out.push(entry(id, &widget.label, widget.role, None, rect, widget.enabled, widget.selected, Some(widget.visible)));
    }
    Ok(Value::Array(out))
}

fn ok(v: Value) -> Outcome {
    Outcome::Done(json!({"ok": true, "result": v}))
}
fn err(e: impl std::fmt::Display) -> Outcome {
    Outcome::Done(json!({"ok": false, "error": e.to_string()}))
}
fn wrap(r: Result<Value, String>) -> Outcome {
    match r {
        Ok(v) => ok(v),
        Err(e) => err(e),
    }
}

/// What `control.methods` replies: method, params, description. Keep in step with `handle` and the
/// table in `docs/control-protocol.md` (`tests/it/control_methods.rs` checks the table).
const METHODS: &[(&str, &str, &str)] = &[
    ("cmdline.input", "{text}", "Type a line at the command line exactly like a user (commands, prompts, keywords; empty = Enter)."),
    ("cmdline.script", "{text}", "Run a multi-line script, like a .scr file."),
    ("cmdline.key", "{key: \"enter\"|\"escape\"}", "Press Enter or Escape at the command line."),
    ("cmdline.state", "", "Current prompt, keywords, accepted input kinds, history tail, command line rect and keyword widget rects."),
    (
        "plan.see",
        "{target}",
        "Whether an arch object (w0, cb0, ...) is drawn in the plan where a click at its centre takes it: {visible, at, picked}; reads only.",
    ),
    ("view3d.see", "{target}", "Whether a click at a surface's or object's projected centre strikes it in the 3D panel; reads only."),
    (
        "view3d.blank",
        "{on}",
        "While on, the 3D panel draws its frame without the scene's meshes (backdrop, horizon and tone mapping stay; exposure held). Not saved.",
    ),
    (
        "view3d.stage",
        "{stage: \"asBuilt\"|\"after\"}",
        "Show the 3D panel's house as built, or as it will be after the remodel. View state only: no command, no undo step, not saved.",
    ),
    ("engine.execute", "{command, params}", "Run any command with JSON parameters. Never opens a dialog."),
    ("engine.commands", "", "Every command: id, label, menu path, shortcut, aliases, params doc, enabled."),
    (
        "drawing.inspect",
        "{entities?, layers?, linetypes?, textStyles?, dimStyles?, blocks?, layouts?, limit?}",
        "Drawing summary; entities and each full list only when asked.",
    ),
    (
        "ui.inspect",
        "",
        "UI state, canvas rect, view, cursor and snap, performance, keyboard focus, workspaceView (workspace, panels with groups and rects).",
    ),
    (
        "ui.elements",
        "{label?, role?, focused?, in?}",
        "Every widget of the last frame (egui's accessibility tree): egui id, label, role, value, rectangle, state, focus, panel.",
    ),
    ("ui.menu.list", "", "The menu tree."),
    ("ui.menu.invoke", "{command}", "Invoke a menu item like a click (interactive)."),
    ("ui.pointer", "{x, y, space?, button?, action?}", "Click or move in the drawing area (world coordinates by default). Right button = Enter."),
    ("ui.click", "{x, y, button?, shift?, ctrl?}", "Real egui click in screen points."),
    ("ui.move", "{x, y}", "Real egui pointer move in screen points."),
    ("ui.drag", "{x, y, to: [x, y], button?}", "Real press, move and release."),
    ("ui.scroll", "{x, y, lines? | dy?}", "Move the pointer to (x, y) and turn the wheel: lines (negative scrolls further down a list) or points."),
    ("ui.input", "{events: [...]}", "Raw input events, one pointer event per frame: move, press, release, wheel, key, text, gone."),
    (
        "ui.wait",
        "{frames?, idle?}",
        "Reply once queued input has been through a frame, then after `frames` more painted frames (and, with idle, nothing building).",
    ),
    ("ui.key", "{key, cmd?, shift?, alt?}", "Synthetic key press."),
    ("ui.text", "{text}", "Synthetic text input."),
    ("ui.set", "UiState fields", "Change UI state: palettes, toolbars, command line, theme…"),
    (
        "ui.resize",
        "{width?, height?, fullscreen?}",
        "Resize the window, or take it in or out of full screen. A full-screen window keeps its size: the interface is zoomed to that many points instead.",
    ),
    ("ui.focus", "", "Activate the native window."),
    (
        "ui.screenshot",
        "{path? | inline?}",
        "PNG of the window (needs a presented frame); with inline, the PNG comes back as pngBase64 like ui.render.",
    ),
    ("ui.render", "{path?, width?, height?, fit?, window?, background?, plot_style?}", "Headless render of the drawing; replies pngBase64."),
    ("app.open", "{path}", "Open a drawing."),
    ("app.save", "{path?}", "Save the drawing (Save As with a path)."),
    ("app.quit", "", "Quit without the unsaved-changes prompt."),
    (
        "ui.scroll_to",
        "{label, in}",
        "Scroll panel `in` until the widget labelled `label` is wholly inside it (the guide's scroll step); answers when done.",
    ),
    (
        "guide.play",
        "{section | path | steps, pace_ms?, frame_ms?, out?, setup?, before?, total?}",
        "Replay a guide section in the window, step by step, with its captions.",
    ),
    ("guide.status", "", "Where the replay stands: step, ok, failed steps."),
    ("guide.stop", "", "Stop the replay after the current step."),
    ("control.methods", "", "This list."),
    ("ping", "", "Replies \"pong\"."),
];

fn methods_json() -> Value {
    METHODS.iter().map(|(method, params, description)| json!({"method": method, "params": params, "description": description})).collect()
}

pub fn all_commands(app: &CadApp) -> Value {
    let mut v: Vec<Value> = cadcraft_engine::command_specs().iter().map(|c| serde_json::to_value(c.info(&app.session)).unwrap_or_default()).collect();
    for (id, label, menu, sc) in crate::menus::UI_COMMANDS {
        v.push(json!({"id": id, "label": label, "menu": menu, "shortcut": sc, "enabled": true, "ui": true}));
    }
    Value::Array(v)
}

fn menu_json(e: &crate::menus::Entry) -> Value {
    match e {
        crate::menus::Entry::Item { label, id, shortcut, enabled, checked } => {
            json!({"label": label, "command": id, "shortcut": shortcut, "enabled": enabled, "checked": checked})
        }
        crate::menus::Entry::Sub { label, children } => json!({"label": label, "children": children.iter().map(menu_json).collect::<Vec<_>>()}),
    }
}

pub fn cmdline_state(app: &CadApp) -> Value {
    let p = app.session.current_prompt();
    let rect = |r: egui::Rect| json!([r.left(), r.top(), r.width(), r.height()]);
    // The widgets are from the last frame: leave out any the current prompt no longer offers.
    let widgets: Vec<Value> = app
        .cmd
        .keyword_rects
        .iter()
        .filter(|(k, _)| p.as_ref().is_some_and(|p| p.keywords.contains(k)))
        .map(|(k, r)| json!({"keyword": k, "rect": rect(*r)}))
        .collect();
    json!({
        "prompt": app.session.prompt_text(),
        "running": app.session.running.as_ref().map(|r| r.id.clone()),
        "keywords": p.as_ref().map(|p| p.keywords.clone()).unwrap_or_default(),
        "accept": p.as_ref().map(|p| p.accept),
        "buffer": app.cmd.buffer,
        "history": app.session.log.iter().rev().take(20).rev().cloned().collect::<Vec<_>>(),
        "historyExpanded": app.cmd.expanded,
        "rect": app.cmd.shown.map(rect),
        "keywordWidgets": widgets,
    })
}

/// The active workspace and panel layout state in the phase-23 structure.
fn workspace_view(app: &CadApp, ctx: &egui::Context) -> Value {
    let mut view = crate::workspaces::view(app);
    if let (Some(map), Value::Object(extra)) = (view.as_object_mut(), crate::plan_tabs::inspect(app, ctx)) {
        map.extend(extra);
    }
    view
}

/// The layout tab on show for `ui.inspect`: `name` (the tab, null in model space), `sheet` (the
/// arch sheet whose layout it is) and `views` (the ids of the views placed on that sheet: `v<n>`
/// for an elevation, section or interior view, the name for a plan view).
fn layout_json(app: &CadApp) -> Value {
    use cadcraft_doc::arch::sheet::SheetSource;
    let space = app.session.layout_space();
    let Some(name) = space.layout() else { return json!({"name": null, "sheet": null, "views": []}) };
    let sheet = app.session.doc().ok().and_then(|d| d.arch.sheets.iter().find(|sh| d.layout(&sh.name).is_some_and(|l| l.name == name)));
    let views: Vec<String> = sheet
        .map(|sh| {
            sh.views
                .iter()
                .filter_map(|v| match &v.source {
                    SheetSource::View { .. } | SheetSource::Plan { .. } => Some(v.source.name()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    json!({"name": name, "sheet": sheet.map(|sh| sh.name.clone()), "views": views})
}

/// `ui.resize`: a size in points, full screen on or off, or both.
fn resize_request(app: &mut CadApp, ctx: &egui::Context, p: &Value) -> Outcome {
    let f = |k: &str| p.get(k).and_then(Value::as_f64);
    let on = p.get("fullscreen").and_then(Value::as_bool);
    let size = match (f("width"), f("height")) {
        (Some(w), Some(h)) => Some(egui::vec2(w as f32, h as f32)),
        (None, None) if on.is_some() => None,
        _ => return err("missing width/height"),
    };
    if let Some(on) = on {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
        if let (false, Some(scale)) = (on, app.scale_before_fit) {
            app.options.interface_scale = scale;
            app.scale_before_fit = None;
        }
    }
    if let Some(size) = size {
        resize(app, ctx, size);
    }
    ok(Value::Null)
}

/// Gives the window `size` in points. A full-screen window has the screen's size, so there the
/// interface scale is set so that the screen measures that many points (the larger scale that still
/// fits): a guide section written for 1600 × 900 then lands on the same places on any 16:9 screen.
/// The user's own scale is kept for when the window leaves full screen.
fn resize(app: &mut CadApp, ctx: &egui::Context, size: egui::Vec2) {
    if !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        return;
    }
    let screen = ctx.content_rect().size() * ctx.zoom_factor();
    let scale = (screen.x / size.x).min(screen.y / size.y);
    if scale.is_finite() && scale > 0.0 {
        app.scale_before_fit.get_or_insert(app.options.interface_scale);
        app.options.interface_scale = scale.clamp(*crate::options::INTERFACE_SCALES.start(), *crate::options::INTERFACE_SCALES.end());
        ctx.request_repaint();
    }
}

/// Build the `ui.inspect` snapshot: UI state and theme, animations, focus, canvas/window rects, view, cursor, snap, session summary, close prompt and performance counters.
pub fn inspect(app: &CadApp, ctx: &egui::Context) -> Value {
    let r = ctx.content_rect();
    let view = app.session.state().map(|s| s.view()).ok();
    let (drag, last_drag, handles) = crate::canvas::arch_drag_inspect(app, app.canvas.xf.as_ref());
    let popup = ctx.data(|data| data.get_temp::<String>(egui::Id::new("cadcraft-open-menu")));
    let menu_bar =
        ctx.data(|data| data.get_temp::<[f32; 4]>(egui::Id::new("cadcraft-menu-bar-rect"))).map(|rect| json!([rect[0], rect[1], rect[2], rect[3]]));
    let popup_rect =
        ctx.data(|data| data.get_temp::<[f32; 4]>(egui::Id::new("cadcraft-popup-rect"))).map(|rect| json!([rect[0], rect[1], rect[2], rect[3]]));
    let plan_tabs_rect =
        ctx.data(|data| data.get_temp::<[f32; 4]>(egui::Id::new("cadcraft-plan-tabs-rect"))).map(|rect| json!([rect[0], rect[1], rect[2], rect[3]]));
    json!({
        "ui": serde_json::to_value(&app.ui).unwrap_or_default(),
        "workspaceView": workspace_view(app, ctx),
        "popup": popup,
        "editBar": app.edit_bar.inspect(),
        "projectBrowser": crate::project_browser::inspect(app),
        "toolbars": crate::toolbars::inspect(app, ctx),
        "toolbarDialog": crate::toolbars::dialog::inspect(app),
        "menuBar": menu_bar,
        "popupRect": popup_rect,
        "contextMenuRect": crate::context_menu::open_rect(ctx).map(|r| json!([r.left(), r.top(), r.width(), r.height()])),
        "planTabsRect": plan_tabs_rect,
        "theme": if app.shown_theme() == egui::Theme::Light { "light" } else { "dark" },
        "animations": app.shows_animations(),
        "focus": focus_json(ctx),
        "canvasRect": app.canvas.rect.map(|c| json!([c.left(), c.top(), c.width(), c.height()])),
        "window": [r.width(), r.height()],
        "pixelsPerPoint": ctx.pixels_per_point(),
        "pointer": ctx.input(|i| i.pointer.latest_pos()).map(|p| [p.x, p.y]),
        "view": view.map(|v| json!({"center": [v.center.x, v.center.y], "height": v.height})),
        "drag": drag,
        "lastDrag": last_drag,
        "handles": handles,
        "cursor": app.canvas.cursor.map(|c| [c.x, c.y]),
        "snap": app.canvas.snap.map(|s| json!({"point": [s.point.x, s.point.y], "mode": s.name})),
        "session": app.session.summary(),
        "layout": layout_json(app),
        "closePrompt": app.close_prompt(),
        "agents": agents_json(app),
        "perf": {"frameMs": app.frame_ms, "buildMs": app.canvas.build_ms, "drawMs": app.canvas.draw_ms, "meshMs": app.canvas.mesh_ms, "building": app.canvas.building(), "renderer": if app.canvas.gpu.is_some() { "gpu" } else { "cpu" }, "prims": app.canvas.list.as_ref().map(|l| l.prims.len()), "truncated": app.canvas.list.as_ref().map(|l| l.truncated), "uiFrames": app.ui_frames, "passIndex": ctx.current_pass_index()},
    })
}

/// The agent link's state for `ui.inspect` (`port`, `launchFlags`, `error`, `mcpFlag`, `allowed`).
#[cfg(not(target_arch = "wasm32"))]
fn agents_json(app: &CadApp) -> Value {
    app.agents.inspect()
}

/// The browser build takes no agents this way.
#[cfg(target_arch = "wasm32")]
fn agents_json(_: &CadApp) -> Value {
    Value::Null
}

/// The key a `ui.key` request names: egui's own key names, plus the common aliases (`return`,
/// `esc`, …).
fn key_from(name: &str) -> Option<egui::Key> {
    egui::Key::from_name(name).or(match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => Some(egui::Key::Enter),
        "esc" | "escape" => Some(egui::Key::Escape),
        "delete" => Some(egui::Key::Delete),
        "backspace" => Some(egui::Key::Backspace),
        "space" => Some(egui::Key::Space),
        "tab" => Some(egui::Key::Tab),
        _ => None,
    })
}

/// Run one control-channel request against the app and its frame: the `ui.*`, `app.*`, `cmdline.*`
/// and `engine.*` methods listed in `METHODS`.
pub fn handle(app: &mut CadApp, ctx: &egui::Context, req: &ControlRequest) -> Outcome {
    // An open that fails for an agent queues no alert: the window may be unattended.
    app.opening.unattended = true;
    let out = handle_request(app, ctx, req);
    app.opening.unattended = false;
    // A command the request ran may have asked for a bar (MENUBAR, TOOLBAR): apply it before
    // the next request, so a later query or `ui.set` sees the bars as they are now.
    app.sync_bars();
    out
}

fn handle_request(app: &mut CadApp, ctx: &egui::Context, req: &ControlRequest) -> Outcome {
    let p = &req.params;
    let s = |k: &str| p.get(k).and_then(Value::as_str);
    let f = |k: &str| p.get(k).and_then(Value::as_f64);
    match req.method.as_str() {
        "engine.execute" | "command" => {
            let Some(id) = s("command").or(s("id")) else { return err("missing `command`") };
            let params = p.get("params").cloned().unwrap_or(json!({}));
            let params = if params.is_null() { json!({}) } else { params };
            // `quiet`: the command adds no line to the history, pass or fail (the guide's hidden steps).
            let before = app.session.log.len();
            let reply = app.run(id, params);
            if p.get("quiet").and_then(Value::as_bool) == Some(true) {
                app.session.log.truncate(before);
            }
            wrap(reply)
        }
        "ui.menu.invoke" => {
            let Some(id) = s("command").or(s("id")) else { return err("missing `command`") };
            crate::menus::activate(app, id);
            ok(cmdline_state(app))
        }
        "cmdline.input" => {
            let text = s("text").unwrap_or("");
            let before = app.session.log_mark();
            // A value the frames are still working out answers its own prompt first: what that
            // command says to it is not about this line.
            app.session.lisp_settle_answer();
            app.session.take_refusal();
            // A running command that refused the input has echoed why, and keeps asking.
            let error = app.cmdline(text).or_else(|| app.session.take_refusal());
            let out: Vec<String> = app.session.log_since(before).to_vec();
            let mut st = cmdline_state(app);
            if let Some(o) = st.as_object_mut() {
                o.insert("output".into(), json!(out));
                if let Some(e) = error {
                    o.insert("error".into(), json!(e));
                }
            }
            ok(st)
        }
        "cmdline.script" => {
            let before = app.session.log_mark();
            let r = app.session.script(s("text").unwrap_or("")).map_err(|e| e.to_string());
            let out: Vec<String> = app.session.log_since(before).to_vec();
            match r {
                Ok(()) => ok(json!({"output": out, "state": cmdline_state(app)})),
                Err(e) => err(e),
            }
        }
        "cmdline.key" => {
            let before = app.session.log_mark();
            let error = match s("key").unwrap_or("enter").to_ascii_lowercase().as_str() {
                "escape" | "esc" => {
                    app.paste.cancel();
                    app.session.cancel();
                    // Escape is never refused: this is about a script a LISP `*error*` ran.
                    app.session.take_refusal();
                    None
                }
                // As pressing Enter in the empty command line: repeats a command with its window, and a refused Enter is
                // echoed to the history.
                _ => {
                    app.session.lisp_settle_answer();
                    app.session.take_refusal();
                    app.cmdline("")
                }
            };
            let error = error.or_else(|| app.session.take_refusal());
            let out: Vec<String> = app.session.log_since(before).to_vec();
            let mut st = cmdline_state(app);
            if let Some(o) = st.as_object_mut() {
                o.insert("output".into(), json!(out));
                if let Some(e) = error {
                    o.insert("error".into(), json!(e));
                }
            }
            ok(st)
        }
        "cmdline.state" => ok(cmdline_state(app)),
        "view3d.see" => {
            let Some(target) = s("target") else { return err("missing `target`") };
            wrap(crate::view3d_see::see(app, target))
        }
        "view3d.blank" => {
            let Some(on) = p.get("on").and_then(Value::as_bool) else { return err("missing boolean `on`") };
            app.pane3d.blank = on;
            ctx.request_repaint();
            ok(json!({"on": on}))
        }
        "view3d.stage" => {
            let Some(word) = p.get("stage").and_then(Value::as_str) else { return err("missing `stage` (\"asBuilt\" or \"after\")") };
            let on = if word.eq_ignore_ascii_case("asBuilt") {
                true
            } else if word.eq_ignore_ascii_case("after") {
                false
            } else {
                return err(format!("unknown stage `{word}` (asBuilt or after)"));
            };
            app.pane3d.set_as_built(on);
            ctx.request_repaint();
            ok(json!({"stage": if on { "asBuilt" } else { "after" }}))
        }
        "plan.see" => {
            let Some(target) = s("target") else { return err("missing `target`") };
            wrap(crate::plan_see::see(app, target))
        }
        "engine.commands" => ok(all_commands(app)),
        "drawing.inspect" | "document.inspect" => wrap(app.session.execute("drawing.inspect", p).map_err(|e| e.to_string())),
        "ui.inspect" => ok(inspect(app, ctx)),
        "ui.elements" => wrap(elements(app, ctx, p)),
        "ui.focus" => {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ok(Value::Null)
        }
        "ui.menu.list" => ok(Value::Array(
            crate::menus::tree(app).iter().map(|(m, es)| json!({"label": m, "children": es.iter().map(menu_json).collect::<Vec<_>>()})).collect(),
        )),
        "ui.pointer" => {
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            let world = s("space").unwrap_or("world") == "world";
            let action = s("action").unwrap_or("click");
            let wp =
                if world { Vec2::new(x, y) } else { app.canvas.xf.map(|xf| xf.to_world(egui::pos2(x as f32, y as f32))).unwrap_or(Vec2::new(x, y)) };
            app.session.cursor = wp;
            app.session.cursor_deferred = None;
            app.canvas.cursor = Some(wp);
            if action == "move" {
                if let Some(sp) = app.canvas.xf.map(|xf| xf.to_screen(wp)) {
                    app.synthetic.push(egui::Event::PointerMoved(sp));
                }
                return ok(json!({"world": [wp.x, wp.y]}));
            }
            // The click comes after a value the frames are still working out for a prompt.
            app.session.lisp_settle_answer();
            let r = match s("button").unwrap_or("left") {
                "right" => app.session.input(Input::Enter),
                _ if app.session.prompting() => app.session.input(Input::Point(wp)),
                _ => app.session.idle_click(wp, p.get("shift").and_then(Value::as_bool).unwrap_or(false)),
            };
            match r {
                Ok(()) => ok(json!({"world": [wp.x, wp.y], "state": cmdline_state(app)})),
                Err(e) => err(e),
            }
        }
        "ui.move" | "ui.click" => {
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            let pos = egui::pos2(x as f32, y as f32);
            app.synthetic.push(egui::Event::PointerMoved(pos));
            if req.method == "ui.click" {
                let button = match s("button") {
                    Some("right") => egui::PointerButton::Secondary,
                    Some("middle") => egui::PointerButton::Middle,
                    _ => egui::PointerButton::Primary,
                };
                let b = |k: &str| p.get(k).and_then(Value::as_bool).unwrap_or(false);
                let modifiers = egui::Modifiers { shift: b("shift"), ctrl: b("ctrl"), ..Default::default() };
                app.synthetic.push(egui::Event::PointerButton { pos, button, pressed: true, modifiers });
                app.synthetic.push(egui::Event::PointerButton { pos, button, pressed: false, modifiers });
                if modifiers.any() {
                    app.synthetic.push(egui::Event::PointerMoved(pos));
                }
            }
            ok(Value::Null)
        }
        // Press at (x, y), move in steps to `to`, release there: a real drag through egui.
        "ui.drag" => {
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            let to = p.get("to").and_then(Value::as_array);
            let (Some(tx), Some(ty)) = (to.and_then(|a| a.first()).and_then(Value::as_f64), to.and_then(|a| a.get(1)).and_then(Value::as_f64)) else {
                return err("missing to: [x, y]");
            };
            let button = match s("button") {
                Some("right") => egui::PointerButton::Secondary,
                Some("middle") => egui::PointerButton::Middle,
                _ => egui::PointerButton::Primary,
            };
            let modifiers = egui::Modifiers::default();
            let from = egui::pos2(x as f32, y as f32);
            let to = egui::pos2(tx as f32, ty as f32);
            app.synthetic.push(egui::Event::PointerMoved(from));
            app.synthetic.push(egui::Event::PointerButton { pos: from, button, pressed: true, modifiers });
            for i in 1..=8 {
                app.synthetic.push(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 8.0)));
            }
            app.synthetic.push(egui::Event::PointerButton { pos: to, button, pressed: false, modifiers });
            ok(Value::Null)
        }
        "ui.scroll" => {
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            match wheel(egui::pos2(x as f32, y as f32), p) {
                Ok(events) => {
                    app.synthetic.extend(events);
                    ok(Value::Null)
                }
                Err(e) => err(e),
            }
        }
        "ui.input" => {
            let Some(list) = p.get("events").and_then(Value::as_array).filter(|a| a.len() <= 256) else {
                return err("missing `events`, a list of at most 256 input events");
            };
            let mut events = Vec::with_capacity(list.len());
            for (i, event) in list.iter().enumerate() {
                match input_events(event) {
                    Ok(more) => events.extend(more),
                    Err(e) => return err(format!("event {i}: {e}")),
                }
            }
            let n = events.len();
            app.synthetic.extend(events);
            ok(json!({"queued": n}))
        }
        "ui.wait" => {
            let frames = match p.get("frames") {
                None | Some(Value::Null) => 1,
                Some(v) => match v.as_u64().filter(|n| *n <= 600) {
                    Some(n) => n as u32,
                    None => return err("frames must be a whole number from 0 to 600"),
                },
            };
            let idle = p.get("idle").and_then(Value::as_bool).unwrap_or(false);
            app.waits.push(crate::Wait::new(req.reply.clone(), frames, idle));
            ctx.request_repaint();
            Outcome::Deferred
        }
        "ui.key" => {
            let Some(key) = s("key").and_then(key_from) else { return err("unknown key") };
            let b = |k: &str| p.get(k).and_then(Value::as_bool).unwrap_or(false);
            let modifiers = egui::Modifiers {
                alt: b("alt"),
                shift: b("shift"),
                command: b("cmd"),
                mac_cmd: b("cmd") && cfg!(target_os = "macos"),
                ctrl: b("ctrl") || (b("cmd") && !cfg!(target_os = "macos")),
            };
            app.synthetic.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            app.synthetic.push(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers });
            ok(Value::Null)
        }
        "ui.text" => {
            app.synthetic.push(egui::Event::Text(s("text").unwrap_or("").to_string()));
            ok(Value::Null)
        }
        "ui.set" => match p.as_object() {
            Some(src) => match app.set_ui_state(src) {
                Ok(()) => ok(serde_json::to_value(&app.ui).unwrap_or_default()),
                Err(e) => err(e),
            },
            None => ok(serde_json::to_value(&app.ui).unwrap_or_default()),
        },
        "ui.resize" => resize_request(app, ctx, p),
        "ui.screenshot" => {
            // Agents in the window write only in their folders (`file_access`; nothing is checked
            // for `--control`).
            if let Some(Err(e)) = s("path").map(cadcraft_engine::file_access::check_write) {
                return err(e);
            }
            let inline = p.get("inline").and_then(Value::as_bool).unwrap_or(false);
            if inline && s("path").is_some() {
                return err("ui.screenshot takes `path` or `inline`, not both");
            }
            Outcome::Screenshot { path: s("path").map(str::to_string), inline }
        }
        "ui.render" => {
            let w = f("width").unwrap_or(1600.0).clamp(16.0, 8192.0) as u32;
            let h = f("height").unwrap_or(1000.0).clamp(16.0, 8192.0) as u32;
            let Ok(st) = app.session.state() else { return err("no drawing") };
            // `window`: just that area, at the size given or matching its shape.
            let window = render_window(p);
            // `background` and `plot_style` (#803), read as the headless MCP backend reads them.
            let look = match cadcraft_engine::render_look::RenderLook::from_params(&st.doc, p) {
                Ok(look) => look,
                Err(e) => return err(e),
            };
            let opts = cadcraft_render::Options {
                view: window,
                transparency: app.session.settings.transparency_display,
                plot_style_table: look.plot_style_table.clone(),
                ..Default::default()
            };
            let list = cadcraft_render::build(&st.doc, &st.space, &opts);
            let v = st.view();
            let fit = p.get("fit").and_then(Value::as_bool).unwrap_or(true);
            let view = match &window {
                Some(win) => cadcraft_render::raster::View::of_window(win, f("width").map(|x| x as u32), f("height").map(|x| x as u32)),
                None => render_view(&list.bounds, v.center, v.height, fit, w, h),
            };
            let (w, h) = (view.width, view.height);
            let Some(png) = cadcraft_render::raster::render_png(&list, &view, &look.raster()) else {
                return err("render failed");
            };
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(path) = s("path") {
                if let Err(e) = cadcraft_engine::file_access::check_write(path) {
                    return err(e);
                }
                let file = std::path::Path::new(&path);
                let folder = cadcraft_engine::atomic_write::missing_folder(file);
                if let Err(e) = cadcraft_engine::atomic_write::write_atomic_making_folders(file, &png) {
                    return err(e);
                }
                let mut reply = render_reply(&png, w, h, Some(path), list.truncated);
                if let Some(folder) = folder {
                    reply["createdFolder"] = json!(folder.display().to_string());
                }
                return ok(reply);
            }
            ok(render_reply(&png, w, h, None, list.truncated))
        }
        "app.open" => {
            let Some(path) = s("path") else { return err("missing path") };
            wrap(app.run("open", json!({"path": path})))
        }
        // Never `null` params: those mean a user's Save, which may pick a file or ask.
        "app.save" => wrap(app.run(if s("path").is_some() { "saveas" } else { "qsave" }, if p.is_null() { json!({}) } else { p.clone() })),
        "app.quit" => {
            // Programmatic calls never open dialogs: quit without the unsaved-changes prompt.
            app.quit_confirmed = true;
            app.quit_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ok(Value::Null)
        }
        "guide.play" | "guide.status" | "guide.stop" | "ui.scroll_to" => guide(app, ctx, req),
        "control.methods" => ok(methods_json()),
        "ping" => ok(json!("pong")),
        other => err(format!("unknown method `{other}`; `control.methods` lists them (docs/control-protocol.md)")),
    }
}

/// `guide.play`, `guide.status`, `guide.stop` and `ui.scroll_to` ([`crate::replay::live`]).
#[cfg(not(target_arch = "wasm32"))]
fn guide(app: &mut CadApp, ctx: &egui::Context, req: &ControlRequest) -> Outcome {
    use crate::replay::live;
    let p = &req.params;
    match req.method.as_str() {
        "guide.status" => ok(app.replay.as_ref().map_or_else(|| json!({"running": false}), live::Replay::status_json)),
        "guide.stop" => {
            if let Some(replay) = &app.replay {
                replay.stop();
            }
            ok(json!({"stopping": app.replay_running()}))
        }
        method => {
            if app.replay_running() {
                return err("a guide section is being replayed; guide.stop stops it");
            }
            let scroll_to = method == "ui.scroll_to";
            let section = if scroll_to {
                let (Some(label), Some(panel)) = (p.get("label").and_then(Value::as_str), p.get("in").and_then(Value::as_str)) else {
                    return err("ui.scroll_to needs `label` and `in`");
                };
                Ok(("ui.scroll_to".to_owned(), String::new(), vec![json!({"scroll": panel, "to": label})]))
            } else {
                live::section_of(p)
            };
            let (name, title, steps) = match section {
                Ok(section) => section,
                Err(e) => return err(e),
            };
            let mut options = if scroll_to {
                live::Options { pace: std::time::Duration::ZERO, frame: std::time::Duration::from_millis(16), ..live::Options::default() }
            } else {
                match live::options_of(p) {
                    Ok(options) => options,
                    Err(e) => return err(e),
                }
            };
            if options.part.is_some() {
                options.say = app.replay.as_ref().and_then(live::Replay::caption).map(|c| c.3);
            }
            let n = steps.len();
            let reply = req.reply.clone();
            let done = move |status: &live::Status| {
                if scroll_to {
                    let result = status.results.first().map(|r| &r["result"]);
                    let _ = reply.send(match result {
                        Some(r) if r["ok"] == true => json!({"ok": true, "result": r["reply"]}),
                        Some(r) => json!({"ok": false, "error": r["error"]}),
                        None => json!({"ok": false, "error": "the scroll did not run"}),
                    });
                }
            };
            match live::Replay::start(ctx, &name, &title, steps, options, done) {
                Ok(mut replay) => {
                    replay.roots = cadcraft_engine::file_access::current();
                    app.replay = Some(replay);
                    crate::a11y_tree::want_for_app(ctx, true);
                    if scroll_to { Outcome::Deferred } else { ok(json!({"started": name, "steps": n})) }
                }
                Err(e) => err(e),
            }
        }
    }
}

/// The web build replays nothing.
#[cfg(target_arch = "wasm32")]
fn guide(_: &mut CadApp, _: &egui::Context, _: &ControlRequest) -> Outcome {
    err("the guide replay is not in the web build")
}

fn pointer_button(v: Option<&Value>) -> Result<egui::PointerButton, String> {
    match v.and_then(Value::as_str) {
        None | Some("left" | "primary") => Ok(egui::PointerButton::Primary),
        Some("right" | "secondary") => Ok(egui::PointerButton::Secondary),
        Some("middle") => Ok(egui::PointerButton::Middle),
        Some(other) => Err(format!("unknown button {other:?}")),
    }
}

fn screen_point(v: Option<&Value>) -> Result<egui::Pos2, String> {
    let a = v.and_then(Value::as_array).filter(|a| a.len() == 2).ok_or("needs [x, y]")?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite() && x.abs() < 1e6).ok_or("needs two finite numbers");
    Ok(egui::pos2(n(0)? as f32, n(1)? as f32))
}

/// The pointer move and wheel event of `ui.scroll` (and a `wheel` input event) at `pos`: `lines`
/// wheel lines or `dy` points; negative scrolls further down a list.
fn wheel(pos: egui::Pos2, p: &Value) -> Result<Vec<egui::Event>, String> {
    let amount = |k: &str| p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite() && v.abs() <= 10_000.0);
    let (unit, dy) = match (amount("lines"), amount("dy")) {
        (Some(lines), None) => (egui::MouseWheelUnit::Line, lines),
        (None, Some(dy)) => (egui::MouseWheelUnit::Point, dy),
        _ => return Err("scroll needs either `lines` or `dy`, a finite number".into()),
    };
    Ok(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::MouseWheel {
            unit,
            source: egui::MouseWheelSource::Unknown,
            delta: egui::vec2(0.0, dy as f32),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        },
    ])
}

/// One entry of `ui.input`: `{"move": [x, y]}`, `{"press" | "release": [x, y], "button"?}`,
/// `{"wheel": [x, y], "lines" | "dy"}`, `{"key": name, "pressed": bool}`, `{"text": s}` or
/// `{"gone": true}`.
pub(crate) fn input_events(event: &Value) -> Result<Vec<egui::Event>, String> {
    let modifiers = egui::Modifiers {
        shift: event.get("shift").and_then(Value::as_bool).unwrap_or(false),
        ctrl: event.get("ctrl").and_then(Value::as_bool).unwrap_or(false),
        ..Default::default()
    };
    if let Some(at) = event.get("move") {
        return Ok(vec![egui::Event::PointerMoved(screen_point(Some(at))?)]);
    }
    for (key, pressed) in [("press", true), ("release", false)] {
        if let Some(at) = event.get(key) {
            let pos = screen_point(Some(at))?;
            return Ok(vec![egui::Event::PointerButton { pos, button: pointer_button(event.get("button"))?, pressed, modifiers }]);
        }
    }
    if let Some(at) = event.get("wheel") {
        return wheel(screen_point(Some(at))?, event);
    }
    if let Some(name) = event.get("key").and_then(Value::as_str) {
        let key = key_from(name).ok_or_else(|| format!("unknown key {name:?}"))?;
        let pressed = event.get("pressed").and_then(Value::as_bool).ok_or("a key event needs `pressed`")?;
        return Ok(vec![egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }]);
    }
    if let Some(text) = event.get("text").and_then(Value::as_str) {
        return Ok(vec![egui::Event::Text(text.chars().take(4096).collect())]);
    }
    if event.get("gone").and_then(Value::as_bool) == Some(true) {
        return Ok(vec![egui::Event::PointerGone]);
    }
    Err("not an input event (move, press, release, wheel, key, text, gone)".into())
}

/// The `window` of a `ui.render` request: two finite corners [[x0, y0], [x1, y1]] around an area
/// (`None` when absent or unusable).
pub fn render_window(p: &Value) -> Option<cadcraft_geom::Bounds2> {
    let a = p.get("window")?.as_array().filter(|a| a.len() == 2)?;
    let pt = |v: &Value| -> Option<cadcraft_geom::Vec2> {
        let c = v.as_array().filter(|c| c.len() == 2)?;
        let (x, y) = (c[0].as_f64()?, c[1].as_f64()?);
        (x.is_finite() && y.is_finite()).then(|| cadcraft_geom::Vec2::new(x, y))
    };
    let b = cadcraft_geom::Bounds2::new(pt(&a[0])?, pt(&a[1])?);
    (b.width() > 0.0 && b.height() > 0.0).then_some(b)
}

/// The raster view for `ui.render`: fitted to the drawing's bounds, or the current screen view.
fn render_view(bounds: &cadcraft_geom::Bounds2, center: Vec2, height: f64, fit: bool, w: u32, h: u32) -> cadcraft_render::raster::View {
    if fit {
        cadcraft_render::raster::View::fit(bounds, w, h, 0.05)
    } else {
        cadcraft_render::raster::View { center, scale: f64::from(h) / height.max(1e-12), width: w, height: h }
    }
}

/// The `ui.render` reply, matching the headless backend (`pngBase64`, `width`, `height`), plus
/// `bytes`, `path` and `truncated` (the build left contents out, see #1070, or drew dashed runs
/// continuous past a dash limit, #1069).
fn render_reply(png: &[u8], w: u32, h: u32, path: Option<&str>, truncated: bool) -> Value {
    let mut v =
        json!({"pngBase64": cadcraft_engine::cmd::file::base64_encode(png), "width": w, "height": h, "bytes": png.len(), "truncated": truncated});
    if let (Some(path), Some(o)) = (path, v.as_object_mut()) {
        o.insert("path".to_string(), json!(path));
    }
    v
}

/// A private, per-process screenshot directory for pathless `ui.screenshot` requests.
///
/// The directory is created with owner-only permissions (`0700` on Unix) under a name that
/// includes the process id, a monotonic nonce and a sequence number. `create_dir` fails rather
/// than following a pre-created symlink, so another local user cannot redirect the write.
fn private_shot_dir() -> std::io::Result<std::path::PathBuf> {
    use std::sync::OnceLock;
    static DIR: OnceLock<Result<std::path::PathBuf, String>> = OnceLock::new();
    DIR.get_or_init(|| create_private_shot_dir().map_err(|e| e.to_string())).clone().map_err(std::io::Error::other)
}

/// Process-wide monotonic counter used to keep pathless screenshot names unique.
fn next_pathless_nonce() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Create at most 32 exclusive `cadcraft-shots-<pid>-<stamp>-<nonce>` directories in the temp dir; only `AlreadyExists` is retried.
fn create_private_shot_dir() -> std::io::Result<std::path::PathBuf> {
    let base = std::env::temp_dir();
    let stamp = crate::now_ms().to_bits();
    for _ in 0..32 {
        let nonce = next_pathless_nonce();
        let dir = base.join(format!("cadcraft-shots-{}-{stamp:x}-{nonce}", std::process::id()));
        match create_private_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "could not create a private screenshot directory"))
}

/// Create `path` with mode 0700 on Unix (plain create elsewhere), failing rather than following or reusing a pre-created entry.
fn create_private_dir(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir(path)
    }
}

/// Create a new file with owner-only permissions. `create_new` uses `O_EXCL` on Unix and refuses
/// an existing path, including a symlink, so a pre-created link cannot redirect the screenshot.
fn create_private_file(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

/// True when the metadata has no group/other permission bits (always true on non-Unix).
fn is_private_shot_dir(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o077 == 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        true
    }
}

/// Pathless screenshots share one directory per process. Tests that write them hold this guard,
/// so no other test writes while it is cleaned up. Dropping it, even while a failed test unwinds,
/// removes every screenshot file in the directory and then the directory itself.
#[cfg(test)]
pub(crate) struct PathlessShots {
    _lock: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
pub(crate) fn lock_pathless_shots() -> PathlessShots {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    PathlessShots { _lock: LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner) }
}

#[cfg(test)]
impl Drop for PathlessShots {
    fn drop(&mut self) {
        let Ok(dir) = private_shot_dir() else { return };
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("cadcraft-shot-") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let _ = std::fs::remove_dir(&dir);
    }
}

fn write_screenshot_png(img: &image::RgbaImage, output: impl std::io::Write) -> std::io::Result<()> {
    cadcraft_render::raster::write_rgba_png(output, img.width(), img.height(), img.as_raw())
        .ok_or_else(|| std::io::Error::other("PNG encoding failed"))
}

fn save_explicit_screenshot(img: &image::RgbaImage, path: &str) -> std::io::Result<()> {
    use craft_image_codecs::{ChannelLayout, EncodeOptions, Format, Image};
    let format = match image::ImageFormat::from_path(path).map_err(std::io::Error::other)? {
        image::ImageFormat::Png => Format::Png,
        image::ImageFormat::Jpeg => Format::Jpeg,
        image::ImageFormat::Bmp => Format::Bmp,
        image::ImageFormat::Tiff => Format::Tiff,
        _ => return Err(std::io::Error::other("unsupported screenshot format")),
    };
    if format == Format::Png {
        return write_screenshot_png(img, std::fs::File::create(path)?);
    }
    let pixels = Image::from_u8(img.width(), img.height(), ChannelLayout::Rgba, img.as_raw().clone()).map_err(std::io::Error::other)?;
    let opts = EncodeOptions { jpeg_quality: 75, jpeg_chroma_subsampling: false, ..EncodeOptions::default() };
    let bytes = craft_image_codecs::encode(&pixels, format, &opts).map_err(std::io::Error::other)?;
    std::fs::write(path, bytes)
}

/// Save a pathless screenshot into the private per-process directory: re-validate or recreate it as an owner-only real directory (0700 on Unix; plain create elsewhere), then create up to 64 exclusive files (0600 on Unix) and write a PNG.
fn save_pathless_screenshot(img: &image::RgbaImage, token: u64) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write as _;
    let dir = private_shot_dir()?;
    // Tests and users may remove the private directory between requests; recreate it exclusively
    // rather than following anything that replaced it.
    if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_dir() && !m.file_type().is_symlink() && is_private_shot_dir(&m)) {
        match create_private_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let meta = std::fs::symlink_metadata(&dir)?;
                if !meta.file_type().is_dir() || meta.file_type().is_symlink() || !is_private_shot_dir(&meta) {
                    return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "the screenshot directory was replaced"));
                }
            }
            Err(e) => return Err(e),
        }
    }
    for _ in 0..64 {
        let path = dir.join(format!("cadcraft-shot-{token}-{}.png", next_pathless_nonce()));
        match create_private_file(&path) {
            Ok(mut file) => {
                let written = write_screenshot_png(img, &mut file).and_then(|()| file.flush());
                if let Err(e) = written {
                    // The reply carries no path on failure, so nobody else could remove the partial file.
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(e);
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "could not allocate a unique screenshot file"))
}

/// Save a screenshot PNG. Only called from the logic drain, never from the screenshot callback.
///
/// An explicit `path` is written as before. Without one, the file gets a unique name inside a
/// private per-process directory, created exclusively with owner-only permissions; concurrent
/// requests (even from two app instances with the same per-process token) cannot collide or
/// follow a pre-created symlink.
/// The reply to a captured `ui.screenshot`: the PNG inline (`inline`), else [`save_screenshot`].
pub fn screenshot_reply(image: &egui::ColorImage, path: Option<&str>, inline: bool, token: u64) -> Value {
    if !inline {
        return save_screenshot(image, path, token);
    }
    let [w, h] = image.size;
    let mut buf = Vec::with_capacity(w.saturating_mul(h).saturating_mul(4));
    for c in &image.pixels {
        buf.extend_from_slice(&c.to_array());
    }
    match image::RgbaImage::from_raw(w as u32, h as u32, buf) {
        Some(img) => inline_screenshot(&img, token),
        None => json!({"ok": false, "error": "bad image", "request": token}),
    }
}

pub fn save_screenshot(image: &egui::ColorImage, path: Option<&str>, token: u64) -> Value {
    let [w, h] = image.size;
    let Some(len) = w.checked_mul(h).and_then(|pixels| pixels.checked_mul(4)) else {
        return json!({"ok": false, "error": "screenshot dimensions overflow", "request": token});
    };
    let mut buf = Vec::with_capacity(len);
    for c in &image.pixels {
        buf.extend_from_slice(&c.to_array());
    }
    let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, buf) else {
        return json!({"ok": false, "error": "bad image", "request": token});
    };
    // No file system to write to (the web build): the PNG comes back inline, as `ui.render`'s does.
    if cfg!(target_arch = "wasm32") {
        return inline_screenshot(&img, token);
    }
    let saved = match path {
        Some(path) => save_explicit_screenshot(&img, path).map(|()| path.to_string()),
        None => save_pathless_screenshot(&img, token).map(|path| path.to_string_lossy().into_owned()),
    };
    match saved {
        Ok(path) => json!({"ok": true, "request": token, "result": {"path": path, "width": w, "height": h}}),
        Err(e) => json!({"ok": false, "error": e.to_string(), "request": token}),
    }
}

/// A screenshot as an inline PNG reply (`pngBase64`, `width`, `height`, `bytes`, like `ui.render`), for a
/// build that has no file system to write it to: the web build, where `std::env::temp_dir` panics.
fn inline_screenshot(img: &image::RgbaImage, token: u64) -> Value {
    let (w, h) = img.dimensions();
    let mut png = Vec::new();
    if let Err(e) = write_screenshot_png(img, &mut png) {
        return json!({"ok": false, "error": e.to_string(), "request": token});
    }
    json!({"ok": true, "request": token, "result": {"pngBase64": cadcraft_engine::cmd::file::base64_encode(&png), "width": w, "height": h, "bytes": png.len()}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_screenshot_retains_supported_file_formats() {
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 128]));
        for ext in ["png", "bmp", "tiff", "jpg"] {
            let path = std::env::temp_dir().join(format!("cadcraft-format-{}-{}.{}", std::process::id(), next_pathless_nonce(), ext));
            let name = path.to_string_lossy().to_string();
            save_explicit_screenshot(&img, &name).unwrap();
            let decoded = image::open(&path).unwrap().to_rgba8();
            assert_eq!(decoded.dimensions(), img.dimensions(), "{ext}");
            if ext != "jpg" {
                let mut original = std::io::Cursor::new(Vec::new());
                img.write_to(&mut original, image::ImageFormat::from_path(&path).unwrap()).unwrap();
                let original = image::load_from_memory(&original.into_inner()).unwrap().to_rgba8();
                assert_eq!(decoded.as_raw(), original.as_raw(), "{ext}");
            }
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn an_inline_screenshot_carries_the_png_and_its_size() {
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255]));
        let reply = inline_screenshot(&img, 7);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["request"], 7);
        assert_eq!((reply["result"]["width"].as_u64(), reply["result"]["height"].as_u64()), (Some(3), Some(2)));
        let b64 = reply["result"]["pngBase64"].as_str().unwrap_or_default();
        assert!(b64.starts_with("iVBORw0KGgo"), "a PNG signature in base64: {b64:.20}");
        assert!(reply["result"]["bytes"].as_u64().is_some_and(|n| n > 30), "the PNG byte count is reported");
    }

    /// The `layout` object of a `ui.inspect` reply.
    fn inspected_layout(app: &mut CadApp) -> Value {
        let (req, _rx) = ControlRequest::new("ui.inspect", json!({}));
        let Outcome::Done(r) = handle(app, &egui::Context::default(), &req) else { panic!("ui.inspect took a screenshot") };
        r["result"]["layout"].clone()
    }

    #[test]
    fn inspect_layout_is_null_in_model_space() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.session.new_drawing(false);
        let l = inspected_layout(&mut app);
        assert!(l["name"].is_null() && l["sheet"].is_null(), "{l}");
        assert_eq!(l["views"], json!([]), "{l}");
    }

    #[test]
    fn inspect_layout_names_the_sheet_and_its_views() {
        use cadcraft_geom::Vec2;
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.session.new_drawing(false);
        if let Ok(d) = app.session.doc_mut() {
            let c = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)];
            for i in 0..4 {
                d.arch.push_wall(cadcraft_doc::arch::Wall { start: c[i], end: c[(i + 1) % 4], thickness: 0.2, height: 2.7, ..Default::default() });
            }
            d.touch_arch();
        }
        app.session.execute("elevation", &json!({"side": "south", "dimensions": false})).unwrap();
        app.session.execute("sheet", &json!({"name": "Elev", "views": [{"view": "v0", "scale": 100}]})).unwrap();
        app.session.execute("sheet.open", &json!({"name": "Elev"})).unwrap();
        let l = inspected_layout(&mut app);
        assert_eq!(l["sheet"], "Elev", "{l}");
        assert!(l["name"].is_string(), "{l}");
        assert_eq!(l["views"], json!(["v0"]), "{l}");
    }

    /// One frame of a window of `points`, `full` screen or not, that gets `params` as `ui.resize`.
    fn resized(app: &mut CadApp, points: egui::Vec2, full: bool, params: Value) -> Vec<egui::ViewportCommand> {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, points)), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().fullscreen = Some(full);
        let mut out = ctx.run_ui(input, |ui| {
            let (req, _rx) = ControlRequest::new("ui.resize", params.clone());
            let ctx = ui.ctx().clone();
            assert!(matches!(handle(app, &ctx, &req), Outcome::Done(r) if r["ok"] == true));
        });
        out.textures_delta.clear();
        out.viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
    }

    #[test]
    fn a_full_screen_window_is_scaled_to_the_asked_size() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.options.interface_scale = 1.25;
        let size = json!({"width": 1600, "height": 900});
        let commands = resized(&mut app, egui::vec2(2560.0, 1440.0), true, size.clone());
        assert!((app.options.interface_scale - 1.6).abs() < 1e-4, "scale {}", app.options.interface_scale);
        assert!(!commands.iter().any(|c| matches!(c, egui::ViewportCommand::InnerSize(_))), "{commands:?}");
        // Out of full screen, the user's scale is back.
        let commands = resized(&mut app, egui::vec2(1600.0, 900.0), true, json!({"fullscreen": false}));
        assert!(commands.contains(&egui::ViewportCommand::Fullscreen(false)), "{commands:?}");
        assert_eq!(app.options.interface_scale, 1.25);
        let commands = resized(&mut app, egui::vec2(2560.0, 1440.0), false, size);
        assert!(commands.contains(&egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 900.0))), "{commands:?}");
        assert_eq!(app.options.interface_scale, 1.25);
    }

    #[test]
    fn dropping_a_pending_reply_cancels_a_request_the_app_has_not_started() {
        let (request, pending) = ControlRequest::new("ui.inspect", json!({}));
        drop(pending);
        assert!(!request.begin(), "the app must skip a request nobody waits for");
    }

    #[test]
    fn dropping_a_pending_reply_leaves_a_started_request_alone() {
        let (request, pending) = ControlRequest::new("ui.inspect", json!({}));
        assert!(request.begin());
        drop(pending);
        assert_eq!(request.state.load(Ordering::Acquire), STARTED, "a started request is not cancelled");
    }

    #[test]
    fn try_reply_polls_without_blocking() {
        let (request, pending) = ControlRequest::new("ui.inspect", json!({}));
        assert_eq!(pending.try_reply(), None, "no answer yet");
        assert!(request.begin());
        request.reply.send(json!({"ok": true, "result": 1})).unwrap_or_default();
        assert_eq!(pending.try_reply(), Some(json!({"ok": true, "result": 1})));
        let (request, pending) = ControlRequest::new("ui.inspect", json!({}));
        drop(request);
        assert_eq!(pending.try_reply().and_then(|r| r["ok"].as_bool()), Some(false), "the app went away");
    }

    #[test]
    fn render_view_fit_finds_offscreen_drawing() {
        let far = cadcraft_geom::Bounds2::new(Vec2::new(9000.0, 9000.0), Vec2::new(9100.0, 9050.0));
        let fitted = render_view(&far, Vec2::ZERO, 100.0, true, 800, 500);
        assert_eq!(fitted.center, far.center());
        let kept = render_view(&far, Vec2::ZERO, 100.0, false, 800, 500);
        assert_eq!(kept.center, Vec2::ZERO);
        assert!((kept.scale - 5.0).abs() < 1e-9);
    }

    #[test]
    fn timed_out_request_that_never_started_is_skipped() {
        let (req, pending) = ControlRequest::new("engine.execute", json!({}));
        let r = pending.wait(Duration::from_millis(1));
        assert_eq!(r, json!({"ok": false, "error": "timeout", "state": "not-run"}));
        // The app reaches the request after the timeout: it must not run it.
        assert!(!req.begin());
    }

    #[test]
    fn timed_out_request_already_running_may_have_run() {
        let (req, pending) = ControlRequest::new("engine.execute", json!({}));
        assert!(req.begin());
        let r = pending.wait(Duration::from_millis(1));
        assert_eq!(r, json!({"ok": false, "error": "timeout", "state": "may-have-run"}));
        // The late result goes nowhere (the receiver is gone); sending it doesn't fail the app.
        assert!(req.reply.send(json!({"ok": true})).is_err());
    }

    #[test]
    fn reply_in_time_is_returned() {
        let (req, pending) = ControlRequest::new("engine.execute", json!({}));
        let app = std::thread::spawn(move || {
            assert!(req.begin());
            let _ = req.reply.send(json!({"ok": true, "result": 1}));
        });
        assert_eq!(pending.wait(Duration::from_secs(30)), json!({"ok": true, "result": 1}));
        let _ = app.join();
    }

    #[test]
    fn reply_sent_right_at_the_timeout_still_counts() {
        let (req, pending) = ControlRequest::new("engine.execute", json!({}));
        assert!(req.begin());
        let _ = req.reply.send(json!({"ok": true}));
        assert_eq!(pending.wait(Duration::ZERO), json!({"ok": true}));
    }

    /// Two pathless saves with the same token produce distinct, decodable PNGs; on Unix the files are 0600 and their directory 0700.
    #[test]
    fn pathless_screenshots_are_unique_private_png_files() {
        let _shots = lock_pathless_shots();
        let img = egui::ColorImage::filled([4, 3], egui::Color32::RED);
        let first = save_screenshot(&img, None, 1);
        let second = save_screenshot(&img, None, 1);
        assert_eq!(first["ok"], true, "{first}");
        assert_eq!(second["ok"], true, "{second}");
        let a = std::path::PathBuf::from(first["result"]["path"].as_str().unwrap_or_default());
        let b = std::path::PathBuf::from(second["result"]["path"].as_str().unwrap_or_default());
        assert_ne!(a, b, "the same per-process token must not reuse a pathless file");
        for path in [&a, &b] {
            let bytes = std::fs::read(path).expect("the screenshot file exists");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "{path:?} is a PNG");
            image::load_from_memory(&bytes).expect("decodable PNG");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            for path in [&a, &b] {
                let mode = std::fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "screenshot {path:?} is owner-only");
            }
            let dir = a.parent().expect("the file has a private directory");
            let dir_mode = std::fs::metadata(dir).expect("directory metadata").permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700, "the screenshot directory is owner-only");
        }
    }

    /// `create_new` refuses a pre-existing symlink with `AlreadyExists` and leaves the link target unchanged.
    #[cfg(unix)]
    #[test]
    fn private_screenshot_file_refuses_a_preexisting_symlink() {
        let dir = std::env::temp_dir().join(format!("cadcraft-shot-symlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        create_private_dir(&dir).expect("private test directory");
        let target = dir.join("target.txt");
        std::fs::write(&target, b"do not overwrite").expect("target file");
        let link = dir.join("shot.png");
        std::os::unix::fs::symlink(&target, &link).expect("symlink");
        let err = create_private_file(&link).expect_err("an existing symlink is refused");
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&target).expect("target unchanged"), b"do not overwrite");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_inline_screenshot_reply_has_ui_renders_shape_and_writes_no_file() {
        let image = egui::ColorImage::filled([6, 4], egui::Color32::from_rgb(10, 20, 30));
        let reply = screenshot_reply(&image, None, true, 7);
        assert_eq!(reply["ok"], true, "{reply}");
        let r = &reply["result"];
        assert!(r["pngBase64"].is_string() && r["path"].is_null(), "{reply}");
        assert_eq!((r["width"].as_u64(), r["height"].as_u64()), (Some(6), Some(4)));
        let png = cadcraft_engine::cmd::file::base64_decode(r["pngBase64"].as_str().unwrap_or_default()).expect("base64");
        assert_eq!(png.len() as u64, r["bytes"].as_u64().unwrap_or_default());
        let back = image::load_from_memory(&png).expect("a PNG").to_rgba8();
        assert_eq!(back.get_pixel(3, 2).0, [10, 20, 30, 255]);
    }

    #[test]
    fn a_screenshot_takes_a_path_or_inline_not_both() {
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        let (req, _rx) = ControlRequest::new("ui.screenshot", json!({"path": "x.png", "inline": true}));
        assert!(matches!(handle(&mut app, &egui::Context::default(), &req), Outcome::Done(v) if v["ok"] == false));
        let (req, _rx) = ControlRequest::new("ui.screenshot", json!({"inline": true}));
        assert!(matches!(handle(&mut app, &egui::Context::default(), &req), Outcome::Screenshot { path: None, inline: true }));
    }

    #[test]
    fn render_reply_has_base64_width_height_and_keeps_old_keys() {
        let r = render_reply(b"abc", 7, 5, Some("x.png"), false);
        assert_eq!(r["pngBase64"], "YWJj");
        assert_eq!(r["width"], 7);
        assert_eq!(r["height"], 5);
        assert_eq!(r["bytes"], 3);
        assert_eq!(r["path"], "x.png");
        assert_eq!(r["truncated"], false);
        assert!(render_reply(b"abc", 7, 5, None, true).get("path").is_none());
        assert_eq!(render_reply(b"abc", 7, 5, None, true)["truncated"], true);
    }

    /// #3643: the command-line methods report the lines a request printed, also when the command
    /// history is trimmed from the front meanwhile.
    #[test]
    fn cmdline_output_survives_the_history_trim() {
        // Echo lines until the next one trims the history: grow it to its first trim, then back
        // up to the length it had just before it.
        fn fill(app: &mut CadApp) {
            let mut top = 0;
            loop {
                let len = app.session.log.len();
                app.session.echo("filler");
                if app.session.log.len() < len {
                    break;
                }
                top = app.session.log.len();
            }
            while app.session.log.len() < top {
                app.session.echo("filler");
            }
        }
        // The `y` lines a request reports; it reports nothing from before it.
        fn ys(app: &mut CadApp, method: &str, params: Value) -> usize {
            let (req, _rx) = ControlRequest::new(method, params);
            let Outcome::Done(r) = handle(app, &egui::Context::default(), &req) else { panic!("{method} took a screenshot") };
            let out = r["result"]["output"].as_array().cloned().unwrap_or_default();
            assert!(!out.contains(&json!("filler")), "{method}: {r}");
            out.iter().filter(|l| *l == "y").count()
        }
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.session.new_drawing(false);
        let lines = "(repeat 20 (princ \"y\") (terpri))";
        fill(&mut app);
        assert_eq!(ys(&mut app, "cmdline.script", json!({"text": format!("{lines}\n")})), 20);
        fill(&mut app);
        assert_eq!(ys(&mut app, "cmdline.input", json!({"text": lines})), 20);
        // Enter repeats a LISP command that prints them.
        ys(&mut app, "cmdline.input", json!({"text": format!("(defun c:ys () {lines} (princ))")}));
        ys(&mut app, "cmdline.input", json!({"text": "ys"}));
        fill(&mut app);
        assert_eq!(ys(&mut app, "cmdline.key", json!({"key": "enter"})), 20);
    }

    /// The reply to a `ui.render` request in an app showing one line along y = 0: colour 7, or
    /// red on a red layer.
    fn render_line(red: bool, params: Value) -> Value {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.session.new_drawing(false);
        if red {
            app.session.execute("layer.new", &json!({"name": "Red", "color": "red", "current": true})).unwrap();
        }
        app.session.execute("line", &json!({"points": [[0, 0], [10, 0]]})).unwrap();
        let (req, _rx) = ControlRequest::new("ui.render", params);
        match handle(&mut app, &egui::Context::default(), &req) {
            Outcome::Done(v) => v,
            Outcome::Screenshot { .. } | Outcome::Deferred => panic!("ui.render answers at once"),
        }
    }

    /// The RGB of a reply's corner pixel and of its middle column's darkest pixel.
    fn corner_and_darkest(reply: &Value) -> ([u8; 3], [u8; 3]) {
        let png = cadcraft_engine::cmd::file::base64_decode(reply["result"]["pngBase64"].as_str().unwrap_or_default()).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgb8();
        let corner = img.get_pixel(0, 0).0;
        let darkest = (0..img.height()).map(|y| img.get_pixel(img.width() / 2, y).0).min_by_key(|p| p.iter().map(|&c| u32::from(c)).sum::<u32>());
        (corner, darkest.unwrap_or_default())
    }

    /// Guards #803 in the app: `ui.render` takes `background` and `plot_style` as the headless MCP
    /// backend does (colour 7 drawn dark on white, a red line black with `monochrome.ctb`, white
    /// by default with a plot style), keeps the dark canvas by default and refuses unknown values.
    #[test]
    fn render_takes_a_background_and_a_plot_style() {
        // The line runs along the middle of pixel row 20 of the 120 x 40 image.
        let window = json!([[-1.0, -1.95], [11.0, 2.05]]);
        let render = |red: bool, mut p: Value| {
            p["window"] = window.clone();
            p["width"] = json!(120);
            p["height"] = json!(40);
            let r = render_line(red, p.clone());
            assert_eq!(r["ok"], true, "{p}: {}", r["error"]);
            corner_and_darkest(&r)
        };
        assert_eq!(render(false, json!({})).0, [33, 40, 48], "the default stays the dark canvas");
        let (corner, ink) = render(false, json!({"background": "white"}));
        assert_eq!(corner, [255, 255, 255]);
        assert!(ink.iter().all(|&c| c < 128), "colour 7 is drawn dark on white: {ink:?}");
        // A red line stays red without a plot style and plots black with monochrome.ctb, on white
        // unless `background` says otherwise.
        let (_, [r, g, b]) = render(true, json!({"background": "paper"}));
        assert!(r > 200 && g < 100 && b < 100, "red without a plot style: {:?}", [r, g, b]);
        for (p, bg) in [
            (json!({"plot_style": "monochrome.ctb"}), [255, 255, 255]),
            (json!({"plot_style": "monochrome.ctb", "background": "#336699"}), [0x33, 0x66, 0x99]),
        ] {
            let (corner, [r, g, b]) = render(true, p.clone());
            assert_eq!(corner, bg, "{p}");
            assert!(r < 100 && r == g && g == b, "{p}: red plots black: {:?}", [r, g, b]);
        }
        for p in [json!({"background": "purple"}), json!({"background": 7}), json!({"plot_style": "nope.ctb"})] {
            let r = render_line(false, p.clone());
            assert_eq!(r["ok"], false, "{p} must be refused");
            assert!(r.get("result").is_none(), "{p}");
        }
    }
}
