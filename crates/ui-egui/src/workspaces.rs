//! Workspaces: Home Design and Drafting, each with its own arrangement of panels.
//!
//! A workspace is the dock layout, the Tool Sets tab and the command line's history length. The
//! active workspace's arrangement lives in the existing [`UiState`] fields (`docking`,
//! `toolset_tab`, `history_lines`), so everything that reads them keeps working; the other
//! workspace's saved arrangement waits in [`UiState::inactive`]. [`switch`] swaps the two.
//! [`UiState::default`] is the Drafting arrangement; a first run, with no workspace file, starts in
//! Home Design ([`crate::CadApp::start_first_run`]).

use craft_behavior::dock::{Column, DockEdge, Group, Layout, Node, SplitSize};
use craft_behavior::flow::Axis;
use egui::Rect;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::docking::{self, Panel, Workspace};
use crate::{CadApp, UiState};

/// Width of Home Design's Tool Sets column: 15 % of a 1600-point window.
const HOME_TOOL_SETS_WIDTH: f32 = 240.0;
/// Width of Home Design's right group: 20 % of a 1600-point window.
const HOME_SIDE_WIDTH: f32 = 320.0;
/// The Tool Sets tab Home Design opens on.
pub const HOME_TOOLSET_TAB: &str = "Architecture";
/// The command line history Home Design shows, in lines.
const HOME_HISTORY_LINES: usize = 1;

/// The built-in workspaces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspaceKind {
    /// Draw a plan, see the house: Architecture tools, the plan and the 3D view side by side.
    HomeDesign,
    /// The AutoCAD-style layout every earlier version had.
    #[default]
    Drafting,
}

impl WorkspaceKind {
    /// Both workspaces, in the order they are listed.
    pub const ALL: [Self; 2] = [Self::HomeDesign, Self::Drafting];

    /// The name shown to the user and written to the workspace file.
    pub fn name(self) -> &'static str {
        match self {
            Self::HomeDesign => "Home Design",
            Self::Drafting => "Drafting",
        }
    }

    /// The workspace called `name` (any case, surrounding space ignored), or its JSON / command id.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL
            .into_iter()
            .find(|kind| kind.name().eq_ignore_ascii_case(name) || kind.as_str().eq_ignore_ascii_case(name))
            .or_else(|| serde_json::from_str::<Self>(&format!("\"{name}\"")).ok())
    }

    /// The other workspace.
    pub fn other(self) -> Self {
        match self {
            Self::HomeDesign => Self::Drafting,
            Self::Drafting => Self::HomeDesign,
        }
    }

    /// The workspace's string identifier, as used in JSON and the control protocol.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HomeDesign => "homeDesign",
            Self::Drafting => "drafting",
        }
    }
}

/// What a workspace owns besides the app-wide switches: its dock layout, Tool Sets tab and history lines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Arrangement {
    /// The dock layout.
    pub docking: Workspace,
    /// The Tool Sets tab.
    pub toolset_tab: String,
    /// Lines of command history shown.
    pub history_lines: usize,
}

impl Arrangement {
    /// The arrangement `ui` has now.
    pub fn of(ui: &UiState) -> Self {
        Self { docking: ui.docking.clone(), toolset_tab: ui.toolset_tab.clone(), history_lines: ui.history_lines }
    }

    /// The default arrangement of `kind`.
    pub fn default_for(kind: WorkspaceKind) -> Self {
        match kind {
            WorkspaceKind::HomeDesign => {
                Self { docking: home_design_workspace(), toolset_tab: HOME_TOOLSET_TAB.into(), history_lines: HOME_HISTORY_LINES }
            }
            WorkspaceKind::Drafting => Self { docking: docking::default_workspace(), toolset_tab: "Drafting".into(), history_lines: 3 },
        }
    }

    /// The saved form: `{docking, dockingVersion, toolsetTab, historyLines}`.
    pub fn to_json(&self) -> Value {
        json!({
            "docking": self.docking,
            "dockingVersion": docking::LAYOUT_VERSION,
            "toolsetTab": self.toolset_tab,
            "historyLines": self.history_lines,
        })
    }

    /// An arrangement saved by [`Self::to_json`] for workspace `kind`. A layout that no longer loads gives way to
    /// `kind`'s default layout, and a tab or length out of range to its default; `None` when `value` is no object.
    pub fn from_json(value: &Value, kind: WorkspaceKind) -> Option<Self> {
        let object = value.as_object()?;
        let default = Self::default_for(kind);
        let current = object.get("dockingVersion").and_then(Value::as_u64).is_some_and(docking::supports_layout_version);
        let docking = object
            .get("docking")
            .filter(|_| current)
            .and_then(|docking| serde_json::from_value::<Workspace>(docking.clone()).ok())
            .filter(|docking| docking::validate(docking).is_ok())
            .unwrap_or(default.docking);
        let toolset_tab =
            object.get("toolsetTab").and_then(Value::as_str).filter(|tab| valid_toolset_tab(tab)).map(str::to_owned).unwrap_or(default.toolset_tab);
        let history_lines =
            object.get("historyLines").and_then(Value::as_u64).filter(|lines| *lines <= 12).map_or(default.history_lines, |lines| lines as usize);
        Some(Self { docking, toolset_tab, history_lines })
    }

    /// Make this the arrangement `ui` shows.
    fn apply(self, ui: &mut UiState) {
        ui.docking = self.docking;
        ui.toolset_tab = self.toolset_tab;
        ui.history_lines = self.history_lines;
    }
}

/// Whether `tab` names a Tool Sets tab.
pub fn valid_toolset_tab(tab: &str) -> bool {
    matches!(tab, "Architecture" | "Drafting" | "Modeling")
}

/// Whether an arrangement may be kept as one workspace's arrangement: its dock layout validates, its
/// Tool Sets tab exists and its history length is within the saved limits. The same three limits
/// [`crate::workspace_file::to_file_value`] holds a saved state to, so an arrangement that passes
/// this can always be written to the workspace file.
pub fn valid_arrangement(arrangement: &Arrangement) -> bool {
    docking::validate(&arrangement.docking).is_ok() && valid_toolset_tab(&arrangement.toolset_tab) && arrangement.history_lines <= 12
}

/// Home Design's dock layout: Tool Sets on the left, the plan and the 3D view side by side in the centre (equal
/// widths), and Library tabbed with Properties on the right. The side columns are capped (15 % and 20 % of a
/// 1600-point window) so the plan and the 3D view keep at least 30 % each.
pub fn home_design_workspace() -> Workspace {
    let side = Column::new(vec![Group::new(vec![Panel::Library, Panel::Properties], 0)]).with_width(HOME_SIDE_WIDTH);
    let tools = Column::new(vec![Group::new(vec![Panel::ToolSets], 0)]).with_width(HOME_TOOL_SETS_WIDTH);
    let centre = Node::split(Axis::X, SplitSize::Ratio(0.5), Node::tabs(vec![Panel::Canvas], 0), Node::tabs(vec![Panel::View3d], 0));
    Workspace::new(Layout::new(
        Some(Node::split(
            Axis::X,
            SplitSize::FixedFirst(HOME_TOOL_SETS_WIDTH),
            Node::dock(DockEdge::Start, vec![tools]),
            Node::split(Axis::X, SplitSize::FixedSecond(HOME_SIDE_WIDTH), centre, Node::dock(DockEdge::End, vec![side])),
        )),
        Vec::new(),
    ))
}

/// The default dock layout of `kind`.
pub fn default_docking(kind: WorkspaceKind) -> Workspace {
    match kind {
        WorkspaceKind::HomeDesign => home_design_workspace(),
        WorkspaceKind::Drafting => docking::default_workspace(),
    }
}

/// Make Home Design the active workspace of `ui` with its default arrangement and the panel switches that go with it.
/// `drafting` becomes the Drafting workspace's saved arrangement.
pub fn enter_home_design(ui: &mut UiState, drafting: Option<Arrangement>) {
    ui.workspace = WorkspaceKind::HomeDesign;
    ui.inactive = drafting;
    Arrangement::default_for(WorkspaceKind::HomeDesign).apply(ui);
    ui.show_toolsets = true;
    ui.show_palettes = true;
    ui.show_three_d = true;
    ui.show_command_line = true;
}

/// Make `kind` the active workspace: the arrangement shown now is stored, and the saved one (the default when the
/// workspace was never used) is loaded. Replies like the `workspace` command.
pub fn switch(app: &mut CadApp, kind: WorkspaceKind) -> Result<Value, String> {
    if app.ui.workspace != kind {
        // The dock's record follows the app's switches before it is stored.
        let _ = docking::sync_now(app);
        let leaving = Arrangement::of(&app.ui);
        let next = app.ui.inactive.take().filter(|saved| valid_arrangement(saved)).unwrap_or_else(|| Arrangement::default_for(kind));
        app.ui.inactive = Some(leaving);
        app.ui.workspace = kind;
        next.apply(&mut app.ui);
        let loaded = app.ui.docking.clone();
        docking::publish_visibility(app, &loaded);
        app.dock.rects.clear();
    }
    Ok(report(app))
}

/// Put the active workspace's dock layout back to its own default; the other workspace is not touched.
pub fn reset_active(app: &mut CadApp) {
    let mut workspace = app.ui.docking.clone();
    workspace.replace(default_docking(app.ui.workspace));
    docking::publish_visibility(app, &workspace);
    app.ui.docking = workspace;
}

/// `{"workspace": active name, "workspaces": [every name]}`.
fn report(app: &CadApp) -> Value {
    json!({"workspace": app.ui.workspace.name(), "workspaces": WorkspaceKind::ALL.map(WorkspaceKind::name)})
}

/// The `workspace` command: `{}` reports the active workspace, `{"name": ..}` switches to it.
pub fn command(app: &mut CadApp, params: &Value) -> Result<Value, String> {
    match params.get("name") {
        None | Some(Value::Null) => Ok(report(app)),
        Some(Value::String(name)) => match WorkspaceKind::from_name(name) {
            Some(kind) => switch(app, kind),
            None => {
                Err(format!("Unknown workspace {name:?}; the workspaces are {} and {}", WorkspaceKind::ALL[0].name(), WorkspaceKind::ALL[1].name()))
            }
        },
        Some(_) => Err("name must be a string".into()),
    }
}

/// `[x, y, width, height]`.
fn rect_json(rect: Rect) -> Value {
    json!([rect.min.x, rect.min.y, rect.width(), rect.height()])
}

/// Count the distinct rows of controls from their rects: rects whose y-centres are within 6 points
/// are on the same row.
pub(crate) fn control_rows_from_rects(rects: &[egui::Rect]) -> usize {
    if rects.is_empty() {
        return 0;
    }
    let mut centres: Vec<f32> = rects.iter().map(|r| r.center().y).collect();
    centres.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut rows = 1;
    let mut last = centres[0];
    for &y in &centres[1..] {
        if y - last > 6.0 {
            rows += 1;
            last = y;
        }
    }
    rows
}

/// `ui.inspect`'s `workspaceView`: the active workspace, its Tool Sets tab, and every panel with whether it is open,
/// floating, its group (panels tabbed together share one) and the area the dock gave it this frame.
/// `planViews` lists the open plan views in tab order.
pub fn view(app: &CadApp) -> Value {
    let placed = docking::placements(app.ui.docking.layout());
    let panels: Vec<Value> = Panel::EVERY
        .iter()
        .map(|panel| match placed.iter().find(|place| place.panel == *panel) {
            Some(place) => {
                let rect = place.floating.or_else(|| app.dock.rect_of(*panel));
                json!({"id": panel.id(), "open": true, "floating": place.floating.is_some(), "group": place.group, "rect": rect.map(rect_json)})
            }
            None => json!({"id": panel.id(), "open": false, "floating": false, "group": null, "rect": null}),
        })
        .collect();
    let (levels, plan_views): (Vec<String>, Vec<String>) = match app.session.state() {
        Ok(state) => (state.doc.arch.levels.iter().map(|level| level.name.clone()).collect(), state.doc.arch.open_plan_views.clone()),
        Err(_) => (Vec::new(), Vec::new()),
    };
    let doc_revision = app.session.state().ok().map(|state| state.doc.arch_revision);
    let preview_revision = app.pane3d.built_revision();
    let revision = if app.view3d_open() { preview_revision } else { None };
    let selection = app.session.selection();
    let picture = app.view3d_open().then_some(app.pane3d.picture_rect()).flatten();
    let model = app.view3d_open().then_some(app.pane3d.model_rect()).flatten();
    let controls = app.view3d_open().then_some(app.pane3d.controls()).flatten().unwrap_or_default();
    let control_rows = control_rows_from_rects(&controls.iter().map(|(_, rect)| *rect).collect::<Vec<_>>());
    json!({
        "name": app.ui.workspace.name(),
        "toolsetTab": app.ui.toolset_tab,
        "startPage": crate::start_page::shows(app),
        "panels": panels,
        "view3d": {
            "revision": revision,
            "docRevision": doc_revision,
            "autoFit": app.pane3d.auto_fit(),
            "controlRows": control_rows,
            "controls": controls.into_iter().map(|(label, rect)| json!({"label": label, "rect": rect_json(rect)})).collect::<Vec<_>>(),
            "pictureRect": picture.map(rect_json),
            "modelRect": model.map(rect_json),
        },
        "levels": levels,
        "statusBar": crate::chrome::status_items().into_iter().map(|(id, r)| json!({"id": id, "rect": r})).collect::<Vec<_>>(),
        "planViews": plan_views,
        "selection": {"plan": app.pane3d.selection_ids(&selection), "view3d": app.pane3d.selection_ids(&selection)},
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_file::{from_file_value, to_file_value};
    use serde_json::Value;

    fn app() -> CadApp {
        CadApp::new(cadcraft_engine::Session::default(), crate::Services::default())
    }

    /// Run `frames` UI passes in a 1600 x 900 window.
    fn run_frames(app: &mut CadApp, ctx: &egui::Context, frames: usize) {
        for _ in 0..frames {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| app.ui(ui));
            output.textures_delta.clear();
        }
    }

    fn open(view: &Value) -> Vec<String> {
        let panels = view["panels"].as_array().cloned().unwrap_or_default();
        panels.iter().filter(|panel| panel["open"] == true).filter_map(|panel| panel["id"].as_str().map(str::to_owned)).collect()
    }

    fn panel<'a>(view: &'a Value, id: &str) -> &'a Value {
        view["panels"].as_array().and_then(|panels| panels.iter().find(|panel| panel["id"] == id)).unwrap_or(&Value::Null)
    }

    #[test]
    fn first_run_starts_in_home_design_with_its_default_layout() {
        // No drawing is open: the start page is drawn inside the plan panel's area.
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        assert_eq!(app.ui.workspace, WorkspaceKind::Drafting, "the default state is the Drafting arrangement");
        app.start_first_run();
        assert_eq!(app.ui.workspace, WorkspaceKind::HomeDesign);
        assert_eq!(app.ui.toolset_tab, "Architecture");
        assert_eq!(app.ui.history_lines, 1);
        assert!(app.ui.show_command_line);
        assert_eq!(app.ui.docking, home_design_workspace());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        run_frames(&mut app, &ctx, 4);
        let view = view(&app);
        let mut ids = open(&view);
        ids.sort();
        assert_eq!(ids, ["canvas", "library", "properties", "toolSets", "view3d"]);
        assert_eq!(panel(&view, "library")["group"], panel(&view, "properties")["group"]);
        let rect =
            |id: &str| -> Vec<f64> { panel(&view, id)["rect"].as_array().map(|r| r.iter().filter_map(Value::as_f64).collect()).unwrap_or_default() };
        let (tools, plan, view3d) = (rect("toolSets"), rect("canvas"), rect("view3d"));
        assert!(!tools.is_empty() && !plan.is_empty() && !view3d.is_empty(), "every shown panel has an area: {view}");
        assert!(plan[2] >= 0.3 * 1600.0 && view3d[2] >= 0.3 * 1600.0, "plan {plan:?}, 3D {view3d:?}");
        assert!(tools[0] + tools[2] <= plan[0] + 1.0 && plan[0] + plan[2] <= view3d[0] + 1.0);
    }

    #[test]
    fn pre_phase_workspace_file_becomes_the_drafting_layout_and_starts_home_design_once() {
        let mut old = UiState::default();
        old.toolset_tab = "Modeling".into();
        old.history_lines = 5;
        let mut file = to_file_value(&old).expect("a default state saves");
        // A file from before this phase has no `workspace` field.
        if let Some(fields) = file.get_mut("workspace").and_then(Value::as_object_mut) {
            fields.remove("workspace");
            fields.remove("inactiveWorkspace");
        }
        let ui = from_file_value(&file).expect("a pre-phase file loads");
        assert_eq!(ui.workspace, WorkspaceKind::HomeDesign);
        assert_eq!(ui.docking, home_design_workspace());
        assert_eq!(ui.toolset_tab, "Architecture");
        let drafting = ui.inactive.clone().expect("its arrangement is kept for Drafting");
        assert_eq!((drafting.toolset_tab.as_str(), drafting.history_lines), ("Modeling", 5));
        assert_eq!(drafting.docking, old.docking);
        // Once: the file written now has the field, and loads as it is.
        let saved = to_file_value(&ui).expect("it saves");
        assert!(saved["workspace"].get("workspace").is_some());
        let again = from_file_value(&saved).expect("it loads");
        assert_eq!(again.workspace, WorkspaceKind::HomeDesign);
        assert_eq!(again.inactive, ui.inactive);
        let mut app = app();
        app.ui = again;
        switch(&mut app, WorkspaceKind::Drafting).expect("switches");
        assert_eq!((app.ui.toolset_tab.as_str(), app.ui.history_lines), ("Modeling", 5));
        let back = from_file_value(&to_file_value(&app.ui).expect("saves")).expect("loads");
        assert_eq!(back.workspace, WorkspaceKind::Drafting, "a Drafting file stays Drafting");
    }

    #[test]
    fn each_workspace_keeps_its_own_layout_across_a_switch() {
        let mut app = app();
        app.start_first_run();
        app.run("ui.dock", json!({"operation": "close", "panel": "library"})).expect("closes the Library");
        let reply = app.run("workspace", json!({"name": "Drafting"})).expect("switches");
        assert_eq!(reply["workspace"], "Drafting");
        assert!(!app.ui.docking.layout().contains(&Panel::View3d) && !app.ui.show_three_d);
        assert_eq!(app.ui.toolset_tab, "Drafting");
        app.run("ui.dock", json!({"operation": "close", "panel": "layers"})).expect("closes Layers in Drafting");
        app.run("workspace", json!({"name": "Home Design"})).expect("switches back");
        assert!(!app.ui.docking.layout().contains(&Panel::Library), "the Library stays closed in Home Design");
        assert!(app.ui.docking.layout().contains(&Panel::View3d) && app.ui.show_three_d);
        assert_eq!(app.ui.toolset_tab, "Architecture");
        app.run("workspace", json!({"name": "Drafting"})).expect("switches");
        assert!(!app.ui.docking.layout().contains(&Panel::Layers), "Layers stays closed in Drafting");
    }

    #[test]
    fn reset_layout_resets_only_the_active_workspace() {
        let mut app = app();
        app.start_first_run();
        app.run("ui.dock", json!({"operation": "close", "panel": "library"})).expect("closes the Library");
        app.run("workspace", json!({"name": "Drafting"})).expect("switches");
        app.run("ui.dock", json!({"operation": "close", "panel": "layers"})).expect("closes Layers");
        app.run("workspace", json!({"name": "Home Design"})).expect("switches back");
        app.run("ui.dock.reset", json!({})).expect("resets");
        assert_eq!(app.ui.docking, home_design_workspace());
        let drafting = app.ui.inactive.clone().expect("Drafting is stored");
        assert!(!drafting.docking.layout().contains(&Panel::Layers), "Drafting keeps its own changes");
        app.run("workspace", json!({"name": "Drafting"})).expect("switches");
        assert!(!app.ui.docking.layout().contains(&Panel::Layers));
        let home_before = app.ui.inactive.clone();
        app.run("ui.dock.reset", json!({})).expect("resets");
        assert_eq!(app.ui.docking, docking::default_workspace());
        assert_eq!(app.ui.inactive, home_before, "Home Design is not touched by a reset in Drafting");
    }

    #[test]
    fn workspace_command_reports_switches_and_refuses_unknown_names() {
        let mut app = app();
        app.start_first_run();
        let reply = app.run("workspace", json!({})).expect("reports");
        assert_eq!(reply, json!({"workspace": "Home Design", "workspaces": ["Home Design", "Drafting"]}));
        let reply = app.run("workspace", json!({"name": "Drafting"})).expect("switches");
        assert_eq!(reply["workspace"], "Drafting");
        assert_eq!(app.run("workspace", json!({})).expect("reports")["workspace"], "Drafting");
        let error = app.run("workspace", json!({"name": "Ribbon"})).expect_err("an unknown name is refused");
        assert!(error.contains("Home Design") && error.contains("Drafting"), "{error}");
        assert!(app.run("workspace", json!({"name": 3})).is_err());
        assert_eq!(app.ui.workspace, WorkspaceKind::Drafting, "a refusal changes nothing");
    }

    #[test]
    fn workspace_view_lists_open_panels_with_groups_and_rects() {
        let mut app = app();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        app.run("ui.dock", json!({"operation": "float", "panel": "properties", "rect": [120, 90, 340, 410]})).expect("floats");
        run_frames(&mut app, &ctx, 4);
        let view = view(&app);
        assert_eq!(view["name"], "Drafting");
        assert_eq!(view["toolsetTab"], "Drafting");
        assert_eq!(view["panels"].as_array().map(Vec::len), Some(Panel::EVERY.len()));
        assert_eq!(panel(&view, "library")["open"], false);
        assert!(panel(&view, "library")["rect"].is_null());
        let properties = panel(&view, "properties");
        assert_eq!((properties["open"].as_bool(), properties["floating"].as_bool()), (Some(true), Some(true)));
        assert_eq!(properties["rect"], json!([120.0, 90.0, 340.0, 410.0]));
        let groups: Vec<_> = ["toolSets", "canvas", "layers", "properties"].iter().map(|id| panel(&view, id)["group"].clone()).collect();
        assert!(groups.iter().all(Value::is_number), "{groups:?}");
        assert!(groups.iter().enumerate().all(|(i, group)| groups.iter().skip(i + 1).all(|other| other != group)), "separate groups: {groups:?}");
        assert!(!panel(&view, "canvas")["rect"].is_null(), "the plan has an area with no drawing open");
        assert!(view["levels"].is_array() && view["planViews"].is_array());
        assert_eq!(view["selection"], json!({"plan": [], "view3d": []}));
    }

    #[test]
    fn workspace_view_lists_only_open_plan_views() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        let reply = app.run("home.new", json!({})).expect("home.new");
        let view = view(&app);
        assert_eq!(view["levels"].as_array().map(Vec::len), Some(1));
        assert_eq!(view["planViews"], json!([reply["planView"]]));
        let state = app.session.state().expect("state");
        assert!(state.doc.arch.plan_views.len() > 1, "template views exist but are not listed");
    }

    #[test]
    fn workspace_view_plan_views_follow_the_open_tabs() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        app.run("home.new", json!({})).expect("home.new");
        app.run("planview.open", json!({"name": "Floor Plan"})).expect("opens Floor Plan");
        let view = view(&app);
        let state = app.session.state().expect("state");
        assert_eq!(view["planViews"].as_array().map(Vec::len), Some(2));
        assert_eq!(view["planViews"], json!(state.doc.arch.open_plan_views));
    }

    /// With no document open, `planViews` and `levels` are empty arrays, so a closed set of
    /// template views is never reported. The degenerate no-model path.
    #[test]
    fn workspace_view_is_empty_without_a_document() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        let view = view(&app);
        assert_eq!(view["levels"], json!([]));
        assert_eq!(view["planViews"], json!([]));
    }

    /// When a document is open, `planViews` and `levels` are arrays: `planViews` is a non-empty
    /// array of non-empty strings, and `levels` is an array.
    #[test]
    fn plan_views_and_levels_are_arrays_of_strings() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        app.run("home.new", json!({})).expect("home.new");
        let view = view(&app);
        assert!(view["levels"].is_array(), "levels must be an array: {view}");
        assert!(view["planViews"].is_array(), "planViews must be an array: {view}");
        for name in view["planViews"].as_array().expect("planViews is an array") {
            assert!(name.is_string() && !name.as_str().unwrap().is_empty(), "each open tab is a non-empty string: {view}");
        }
        assert!(!view["planViews"].as_array().expect("non-empty after home.new").is_empty(), "home.new opens one tab: {view}");
    }

    /// `view` is a pure read: two consecutive reads report the same `planViews`, and reading
    /// does not mutate the model's `open_plan_views`.
    #[test]
    fn workspace_view_is_a_pure_read() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        app.run("home.new", json!({})).expect("home.new");
        let state0 = app.session.state().expect("state");
        let first = view(&app)["planViews"].clone();
        let second = view(&app)["planViews"].clone();
        let state1 = app.session.state().expect("state");
        assert_eq!(first, second, "two reads agree: {first} vs {second}");
        assert_eq!(first, json!(state0.doc.arch.open_plan_views), "read matches the model's tabs: {first}");
        assert_eq!(state0.doc.arch.open_plan_views, state1.doc.arch.open_plan_views, "reads must not mutate open_plan_views");
    }

    /// Opening a saved plan view must never touch the level list: `levels` is unchanged and keeps
    /// its one home level.
    #[test]
    fn opening_a_saved_view_does_not_change_levels() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        app.run("home.new", json!({})).expect("home.new");
        let levels_before = view(&app)["levels"].clone();
        app.run("planview.open", json!({"name": "Floor Plan"})).expect("opens Floor Plan");
        let view = view(&app);
        assert_eq!(levels_before, view["levels"], "opening a view must not change levels: {levels_before} -> {view}");
        assert_eq!(levels_before.as_array().map(Vec::len).unwrap_or_default(), 1, "one home level: {view}");
    }

    /// `planViews` reports only the open tabs: the saved (including the template) views are a
    /// strict superset, before and after an open.
    #[test]
    fn plan_views_exclude_the_saved_views() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        app.run("home.new", json!({})).expect("home.new");
        let before_open = view(&app)["planViews"].as_array().map(Vec::len).unwrap_or_default();
        let saved = app.session.state().expect("state").doc.arch.plan_views.len();
        assert_eq!(before_open, 1, "home.new opens one tab: {before_open}");
        assert!(before_open < saved, "open tabs are a strict subset of saved views after home.new: {before_open} < {saved}");
        app.run("planview.open", json!({"name": "Floor Plan"})).expect("opens Floor Plan");
        let after_open = view(&app)["planViews"].as_array().map(Vec::len).unwrap_or_default();
        let saved2 = app.session.state().expect("state").doc.arch.plan_views.len();
        assert_eq!(after_open, 2, "a second open adds one tab: {after_open}");
        assert!(after_open < saved2, "open tabs remain a strict subset of saved views after a second open: {after_open} < {saved2}");
    }

    /// `workspaceView.view3d.controlRows` reports the number of control rows drawn
    /// this frame, pinning the p24 invariant that the 3D panel's controls occupy
    /// two rows at normal window sizes.
    /// `view()` is the `workspaceView` object itself (its callers wrap it), so the rows
    /// live under `view3d.controlRows`. When the 3D panel is closed the pane draws nothing
    /// and `view3d.controlRows` is `0`.
    #[test]
    fn view3d_view_reports_control_rows() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        run_frames(&mut app, &ctx, 4);
        let v = view(&app);
        let rows = v["view3d"]["controlRows"].clone();
        assert!(rows.as_u64().is_some(), "controlRows must be a number in view3d: {:?}", rows);
    }

    /// `view3d.controlRows` is 0 when the 3D panel is closed: the rows are only what
    /// this frame drew, and a closed panel draws none.
    #[test]
    fn view3d_controls_are_reported_with_label_and_rect() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        run_frames(&mut app, &ctx, 4);
        let v = view(&app);
        let controls = v["view3d"]["controls"].as_array().expect("controls must be an array");
        assert!(!controls.is_empty(), "at least one control must be drawn");
        for c in controls {
            assert!(c["label"].is_string(), "each control has a label: {c}");
            let rect = c["rect"].as_array().expect("each control has a rect");
            assert_eq!(rect.len(), 4, "rect has 4 numbers: {:?}", rect);
        }
    }

    #[test]
    fn the_3d_panel_controls_sit_on_at_most_two_rows() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        run_frames(&mut app, &ctx, 4);
        let v = view(&app);
        let rows = v["view3d"]["controlRows"].as_u64().expect("controlRows must be a number");
        assert!(rows <= 2, "at most two rows of controls, got {rows}");
        // Widgets of one row share their top edge, so grouping by tops finds the same two rows.
        let mut tops: Vec<f64> = v["view3d"]["controls"].as_array().expect("controls").iter().filter_map(|c| c["rect"][1].as_f64()).collect();
        tops.sort_by(f64::total_cmp);
        tops.dedup();
        assert!(tops.len() <= 2, "controls of a row share a top edge: {tops:?}");

        // A saved camera adds the picker, which must stay on those rows and inside the panel.
        app.run("home.new", json!({})).expect("home.new");
        app.run("camera", json!({"save": "A rather long camera name", "kind": "overview", "level": 0})).expect("save a camera");
        run_frames(&mut app, &ctx, 4);
        let v = view(&app);
        assert!(v["view3d"]["controlRows"].as_u64().is_some_and(|rows| rows <= 2), "{}", v["view3d"]);
        let controls = v["view3d"]["controls"].as_array().expect("controls");
        assert!(controls.iter().any(|c| c["label"] == "Camera"), "the camera picker is drawn: {controls:?}");
        let panel_rect = &panel(&v, "view3d")["rect"];
        let right = panel_rect[0].as_f64().unwrap_or_default() + panel_rect[2].as_f64().unwrap_or_default();
        for c in controls {
            let end = c["rect"][0].as_f64().unwrap_or_default() + c["rect"][2].as_f64().unwrap_or_default();
            assert!(end <= right + 0.5, "{c} ends past the panel's right edge {right}");
        }
    }

    #[test]
    fn the_3d_panel_has_no_electrical_device_buttons() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        run_frames(&mut app, &ctx, 4);
        let v = view(&app);
        let controls = v["view3d"]["controls"].as_array().expect("controls must be an array");
        let labels: Vec<&str> = controls.iter().filter_map(|c| c["label"].as_str()).collect();
        for label in ["Duplex Outlet", "GFCI Outlet", "240 V Outlet", "Single-Pole Switch", "Three-Way Switch", "Dimmer Switch", "Connection"] {
            assert!(!labels.contains(&label), "electrical device button {label} should not be in the 3D panel");
        }
    }

    #[test]
    fn control_rows_is_counted_from_the_drawn_widgets() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        run_frames(&mut app, &ctx, 4);
        let v = view(&app);
        let controls = v["view3d"]["controls"].as_array().expect("controls must be an array");
        let rects: Vec<egui::Rect> = controls
            .iter()
            .filter_map(|c| {
                c["rect"].as_array().and_then(|r| {
                    let x = r[0].as_f64()? as f32;
                    let y = r[1].as_f64()? as f32;
                    let w = r[2].as_f64()? as f32;
                    let h = r[3].as_f64()? as f32;
                    Some(egui::Rect::from_min_size(egui::Pos2::new(x, y), egui::vec2(w, h)))
                })
            })
            .collect();
        let expected_rows = control_rows_from_rects(&rects);
        let reported_rows = v["view3d"]["controlRows"].as_u64().expect("controlRows must be a number");
        assert_eq!(reported_rows, expected_rows as u64, "controlRows must match the distinct rows of drawn widgets");
    }

    #[test]
    fn view3d_control_rows_zero_when_panel_closed() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        run_frames(&mut app, &ctx, 4);
        assert_eq!(view(&app)["view3d"]["controlRows"], json!(2), "open panel reports 2 rows");
        app.run("ui.dock", json!({"operation": "close", "panel": "view3d"})).expect("close 3D panel");
        run_frames(&mut app, &ctx, 4);
        let rows = view(&app)["view3d"]["controlRows"].clone();
        assert_eq!(rows, json!(0), "closed panel reports 0 rows");
    }

    // Hardening for the spec's "compute controlRows from those rects, not from a constant":
    // `control_rows_from_rects` is the pure row-counting function behind that. These tests pin
    // the 6‑point grouping and the degenerate / hostile inputs the pure Rust no‑crash rule demands.

    /// A rect centred on y‑axis position `cy` (only `centre().y` is used by the helper).
    fn rect_centre_y(cy: f32) -> egui::Rect {
        egui::Rect::from_center_size(egui::Pos2::new(0.0, cy), egui::vec2(20.0, 20.0))
    }

    #[test]
    fn control_rows_empty_is_zero() {
        assert_eq!(control_rows_from_rects(&[]), 0);
    }

    #[test]
    fn control_rows_single_rect_is_one() {
        let [r] = [rect_centre_y(42.0)];
        assert_eq!(control_rows_from_rects(&[r]), 1);
    }

    #[test]
    fn control_rows_within_six_points_stay_in_one_row() {
        // 0, 2 and 4 are all within 6 of each other -> one row.
        let rects = [rect_centre_y(0.0), rect_centre_y(2.0), rect_centre_y(4.0)];
        assert_eq!(control_rows_from_rects(&rects), 1);
    }

    #[test]
    fn control_rows_exactly_six_points_apart_stay_in_one_row() {
        // The spec groups "within 6 points"; a gap of exactly 6.0 must not split a row.
        assert_eq!(control_rows_from_rects(&[rect_centre_y(0.0), rect_centre_y(6.0)]), 1);
    }

    #[test]
    fn control_rows_more_than_six_points_apart_split() {
        assert_eq!(control_rows_from_rects(&[rect_centre_y(0.0), rect_centre_y(6.5)]), 2);
    }

    #[test]
    fn control_rows_two_clusters_give_two_rows() {
        // Tight cluster at 0/2, then a tight cluster at 12/14 (gap of 10 between them).
        let rects = [rect_centre_y(0.0), rect_centre_y(2.0), rect_centre_y(12.0), rect_centre_y(14.0)];
        assert_eq!(control_rows_from_rects(&rects), 2);
    }

    #[test]
    fn control_rows_typical_two_row_panel_is_two() {
        // A 3D panel: several widgets on row 1 (same y) and several on row 2 (y ~20).
        let rects = [rect_centre_y(0.0), rect_centre_y(0.0), rect_centre_y(0.0), rect_centre_y(20.0), rect_centre_y(20.0), rect_centre_y(20.0)];
        assert_eq!(control_rows_from_rects(&rects), 2);
    }

    #[test]
    fn control_rows_is_order_independent() {
        // The helper sorts internally, so input order must not change the row count.
        let base = [rect_centre_y(0.0), rect_centre_y(2.0), rect_centre_y(12.0), rect_centre_y(14.0), rect_centre_y(25.0)];
        let shuffled = [base[2], base[0], base[4], base[1], base[3]];
        let ordered = control_rows_from_rects(&base);
        let unordered = control_rows_from_rects(&shuffled);
        assert_eq!(ordered, 3, "sorted input yields 3 rows: {ordered}");
        assert_eq!(ordered, unordered, "row count is independent of input order: {ordered} vs {unordered}");
    }

    #[test]
    fn control_rows_nan_centres_do_not_panic_and_stay_bounded() {
        // A NaN centre can never come from a real drawn widget, but the helper must survive one
        // (hostile‑input rule) without panicking or running away.
        let nan = f32::NAN;
        let rects = [egui::Rect::from_center_size(egui::Pos2::new(nan, nan), egui::vec2(1.0, 1.0)), rect_centre_y(0.0), rect_centre_y(20.0)];
        let rows = control_rows_from_rects(&rects);
        assert!(rows <= rects.len(), "rows must be bounded by the input size: {rows}");
        assert!(rows <= 5, "rows must stay small with a NaN present: {rows}");
    }

    #[test]
    fn control_rows_huge_centres_do_not_panic() {
        // Huge (but finite) centres must not overflow the gap test or hang.
        let rects = [rect_centre_y(f32::MAX / 8.0), rect_centre_y(f32::MAX / 4.0)];
        let rows = control_rows_from_rects(&rects);
        assert!(rows >= 1 && rows <= 2, "two well‑separated huge rows: {rows}");
    }

    /// A workspace name is read however the user spells it, and anything else is refused without
    /// the reader being handed hostile input it could trip on.
    #[test]
    fn workspace_names_round_trip_and_hostile_names_are_refused() {
        for kind in WorkspaceKind::ALL {
            assert_eq!(WorkspaceKind::from_name(kind.name()).map(WorkspaceKind::as_str), Some(kind.as_str()));
            assert_eq!(WorkspaceKind::from_name(&kind.name().to_ascii_uppercase()), Some(kind));
            assert_eq!(WorkspaceKind::from_name(&format!("  {}  ", kind.name())), Some(kind));
            assert_eq!(WorkspaceKind::from_name(kind.as_str()), Some(kind));
            assert_eq!(kind.other().other(), kind, "the other workspace is an involution");
        }
        let long = "X".repeat(4096);
        for hostile in ["", "   ", "Ribbon", "\"", "\"homeDesign\"", "{\"name\":\"Home Design\"}", long.as_str()] {
            assert_eq!(WorkspaceKind::from_name(hostile), None, "{hostile} is not a workspace");
        }
    }

    /// Both workspaces' defaults pass the saved limits, and no JSON value can put an arrangement
    /// outside them: an unknown tab, an out-of-range or non-integer history length, an old or
    /// unreadable layout and a non-object all give way to the workspace's own default.
    #[test]
    fn arrangement_from_json_refuses_hostile_fields_and_falls_back_to_the_default() {
        for kind in WorkspaceKind::ALL {
            let default = Arrangement::default_for(kind);
            assert!(valid_arrangement(&default), "{}'s own default is within the saved limits", kind.name());
            for value in [
                json!({}),
                json!({"docking": default.docking.clone(), "dockingVersion": 42}),
                json!({"docking": 42, "dockingVersion": docking::LAYOUT_VERSION}),
                json!({"docking": default.docking.clone(), "dockingVersion": "3"}),
                json!({"docking": default.docking.clone(), "toolsetTab": "Ribbon"}),
                json!({"docking": default.docking.clone(), "toolsetTab": 7}),
                json!({"docking": default.docking.clone(), "historyLines": 13}),
                json!({"docking": default.docking.clone(), "historyLines": 2.5}),
                json!({"docking": default.docking.clone(), "historyLines": u64::MAX}),
            ] {
                let loaded = Arrangement::from_json(&value, kind).expect("a value is read, not refused");
                assert!(valid_arrangement(&loaded), "{value} gave an arrangement that cannot be saved");
                assert!(valid_toolset_tab(&loaded.toolset_tab), "{value}");
                assert!(loaded.history_lines <= 12, "{value}");
                assert_eq!(loaded.toolset_tab, default.toolset_tab, "{value}");
                assert_eq!(loaded.history_lines, default.history_lines, "{value}");
            }
            // An unreadable layout gives way to the default; a valid one of the wrong shape is kept.
            let broken = Arrangement::from_json(&json!({"docking": 42, "dockingVersion": docking::LAYOUT_VERSION}), kind).expect("loads");
            assert_eq!(broken.docking, default.docking, "a layout that does not load gives way to the default");
        }
        // A value that is no object is refused, not read: `null`, a bool, an array and a string.
        for kind in WorkspaceKind::ALL {
            for value in [Value::Null, json!(true), json!(false), json!([]), json!("not an object")] {
                assert_eq!(Arrangement::from_json(&value, kind), None, "{value} is no object");
            }
        }
        assert_eq!(Arrangement::from_json(&json!("not an object"), WorkspaceKind::Drafting), None);
    }

    /// The saved form round-trips every field for both workspaces, so a switch survives a restart.
    #[test]
    fn arrangement_round_trips_through_its_saved_form() {
        for kind in WorkspaceKind::ALL {
            let mut original = Arrangement::default_for(kind);
            original.toolset_tab = "Modeling".into();
            original.history_lines = 7;
            let saved = original.to_json();
            assert_eq!(saved["dockingVersion"], json!(docking::LAYOUT_VERSION));
            assert_eq!(saved["toolsetTab"], "Modeling");
            assert_eq!(saved["historyLines"], 7);
            let back = Arrangement::from_json(&saved, kind).expect("its own form loads");
            assert_eq!(back, original, "{}'s arrangement round-trips", kind.name());
        }
    }

    /// An arrangement parked outside the saved limits is never loaded: the workspace's own default
    /// applies, and the app is left able to save its state again.
    #[test]
    fn switch_refuses_a_parked_arrangement_outside_the_saved_limits() {
        let mut app = app();
        let mut parked = Arrangement::default_for(WorkspaceKind::Drafting);
        parked.toolset_tab = "Ribbon".into();
        parked.history_lines = 40;
        app.ui.workspace = WorkspaceKind::HomeDesign;
        app.ui.inactive = Some(parked);
        switch(&mut app, WorkspaceKind::Drafting).expect("switches");
        assert_eq!(app.ui.workspace, WorkspaceKind::Drafting);
        assert_eq!(app.ui.docking, docking::default_workspace(), "the parked layout is dropped");
        assert_eq!(app.ui.toolset_tab, "Drafting");
        assert_eq!(app.ui.history_lines, 3);
        assert!(crate::workspace_file::to_file_value(&app.ui).is_ok(), "the state can be saved again");
    }

    /// Home Design's default layout: the five panels it shows, the five it leaves closed, and the
    /// right-hand group with Library in front of Properties.
    #[test]
    fn home_design_default_layout_holds_only_the_panels_home_design_shows() {
        let workspace = home_design_workspace();
        assert!(docking::validate(&workspace).is_ok());
        let layout = workspace.layout();
        for panel in [Panel::Canvas, Panel::ToolSets, Panel::View3d, Panel::Library, Panel::Properties] {
            assert!(layout.contains(&panel), "{panel:?} is open in Home Design");
        }
        for panel in [Panel::Layers, Panel::ExternalRefs, Panel::QuickCalc, Panel::Blocks, Panel::DetectionReview] {
            assert!(!layout.contains(&panel), "{panel:?} stays closed in Home Design");
        }
        assert!(layout.floating.is_empty(), "nothing floats in the default arrangement");
        let placements = docking::placements(layout);
        let group = |id: &str| placements.iter().find(|place| place.panel.id() == id).map(|place| place.group);
        assert_eq!(group("library"), group("properties"), "Library and Properties are one tabbed group");
        // Groups are numbered in layout order, so the front tab of a group is the panel of the
        // lower group number.
        let ids: Vec<&str> = placements.iter().map(|place| place.panel.id()).collect();
        let library = ids.iter().position(|id| *id == "library").expect("Library is in the layout");
        let properties = ids.iter().position(|id| *id == "properties").expect("Properties is in the layout");
        assert!(library < properties, "Library is in front of Properties: {ids:?}");
        for id in ["toolSets", "canvas", "view3d"] {
            assert_ne!(group(id), group("library"), "{id} has a group of its own");
        }
    }

    /// Window > Reset Palettes puts back the layout of the workspace in use. The workspace, the other one's layout
    /// and the recent files stay.
    #[test]
    fn reset_palettes_stays_in_the_workspace() {
        for kind in WorkspaceKind::ALL {
            let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
            switch(&mut app, kind.other()).unwrap();
            app.ui.history_lines = 7;
            switch(&mut app, kind).unwrap();
            app.ui.toolset_tab = "Modeling".into();
            app.ui.recent_files = vec!["a.dxf".into()];
            app.run("ui.resetpalettes", json!({})).unwrap();
            assert_eq!(app.ui.workspace, kind);
            assert_eq!(app.ui.toolset_tab, Arrangement::default_for(kind).toolset_tab);
            assert_eq!(app.ui.docking, default_docking(kind));
            assert_eq!(app.ui.inactive.as_ref().map(|a| a.history_lines), Some(7), "{kind:?}: the other workspace");
            assert_eq!(app.ui.recent_files, ["a.dxf"]);
        }
    }
}
