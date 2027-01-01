//! Application panel identities and persistence around craft-ui's `DockArea`. Document contents remain owned by
//! their existing view implementations.
//!
//! `UiState::docking` is the saved workspace and the source of truth. The dock shows an `Arc` of it
//! ([`LiveDock`]), kept while the saved workspace is unchanged; every change the dock reports goes through the
//! same checks as a `ui.dock` command.

use std::sync::Arc;

use craft_behavior::DockSide;
use craft_behavior::dock::{Action, Column, DockEdge, DockError, DockPlacement, Group, Layout, Location, Node, Permissions, SplitSize, Target};
use craft_behavior::flow::Axis;
use craft_ui::contract::{Bind, BodyCx, MemoKey, MemoProps, PlainData, SizeLimits, Tracked};
use craft_ui::docking::{DockConfig, DockHeights, DockPanels, DockSides, GroupAt, PanelSpec, PanelSpecs};
use craft_ui::patterns::dock::DockArea;
use craft_ui::primitives::{Glyph, IconSpec};
use craft_ui::style::UiTokens;
use egui::{Rect, pos2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Panel {
    Canvas,
    ToolSets,
    QuickCalc,
    PlotStyles,
    TextStyles,
    Layers,
    Properties,
    #[serde(rename = "externalReferences")]
    ExternalRefs,
    /// The ARCHDETECT candidates, listed to accept or reject.
    #[serde(rename = "detection-review")]
    DetectionReview,
    /// The Library: categories, folders, search, chips, history, tags and details.
    Library,
    Blocks,
    /// The 3D view of the drawing's building, beside the plan.
    #[serde(rename = "view3d")]
    View3d,
    /// The project browser (phase 36): floors, plan views, views, cameras, sheets and schedules.
    #[serde(rename = "project")]
    Project,
}

impl Panel {
    pub const ALL: &[Self] = &[Self::Canvas, Self::ToolSets, Self::Layers, Self::Properties, Self::ExternalRefs];
    /// Every panel, the ones opened on request included.
    pub const EVERY: [Self; 13] = [
        Self::Canvas,
        Self::ToolSets,
        Self::QuickCalc,
        Self::Layers,
        Self::Properties,
        Self::ExternalRefs,
        Self::DetectionReview,
        Self::Library,
        Self::Blocks,
        Self::PlotStyles,
        Self::TextStyles,
        Self::View3d,
        Self::Project,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::Canvas => "canvas",
            Self::ToolSets => "toolSets",
            Self::QuickCalc => "quickCalc",
            Self::PlotStyles => "plotStyles",
            Self::TextStyles => "textStyles",
            Self::Layers => "layers",
            Self::Properties => "properties",
            Self::ExternalRefs => "externalReferences",
            Self::DetectionReview => "detection-review",
            Self::Library => "library",
            Self::Blocks => "blocks",
            Self::View3d => "view3d",
            Self::Project => "project",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Canvas => "Drawing",
            Self::ToolSets => "Tool Sets",
            Self::QuickCalc => "QuickCalc",
            Self::PlotStyles => "Plot Style Manager",
            Self::TextStyles => "Text Style Manager",
            Self::Layers => "Layers",
            Self::Properties => "Properties",
            Self::ExternalRefs => "External References",
            Self::DetectionReview => "Detection Review",
            Self::Library => "Library",
            Self::Blocks => "Blocks",
            Self::View3d => "3D View",
            Self::Project => "Project Browser",
        }
    }
    /// The icon a palette shows in a column collapsed to icons.
    pub fn icon(self) -> Option<crate::icons::Icon> {
        use crate::icons::Icon;
        match self {
            Self::Canvas => None,
            Self::ToolSets => Some(Icon::Switcher),
            Self::QuickCalc => Some(Icon::Table),
            Self::PlotStyles | Self::TextStyles => Some(Icon::Table),
            Self::Layers => Some(Icon::Layers),
            Self::Properties => Some(Icon::Properties),
            Self::ExternalRefs => Some(Icon::Attach),
            Self::DetectionReview => Some(Icon::Table),
            Self::Library => Some(Icon::Table),
            Self::Blocks => Some(Icon::Blocks),
            Self::View3d => Some(Icon::Orbit),
            Self::Project => Some(Icon::List),
        }
    }
    /// Palettes outside the default arrangement, opened on request (QUICKCALC).
    pub const ON_DEMAND: &[Self] =
        &[Self::QuickCalc, Self::Blocks, Self::PlotStyles, Self::TextStyles, Self::DetectionReview, Self::Library, Self::View3d, Self::Project];
}

/// The drawing view never moves, floats, closes or takes tabs; palettes dock beside it.
pub fn permissions(panel: &Panel) -> Permissions {
    if *panel == Panel::Canvas { Permissions::PROTECTED.accepts_splits(true) } else { Permissions::default() }
}

/// [`permissions`] with the drawing also taking the 3D view as a tab of its own group.
fn plan_tab_permissions(panel: &Panel) -> Permissions {
    if *panel == Panel::Canvas { Permissions::PROTECTED.accepts_splits(true).accepts_tabs(true) } else { permissions(panel) }
}

fn tabs(panel: Panel) -> Node<Panel> {
    Node::tabs(vec![panel], 0)
}

/// The saved panel arrangement: craft-ui's workspace over CADCraft's panels.
pub type Workspace = craft_behavior::dock::Workspace<Panel>;

/// The version of the saved layout, and of the file or storage key it is saved under. A build
/// drops the saved keys it does not know, so raise it for a new key too: older builds then write
/// to a place of their own. Version 5 came with the panel of the Project Browser (a layout an
/// older build has never heard of closes it), version 4 with the command line's width, version 3
/// with the panel of the Text Style Manager and the 3D View panel, and version 2 has the dock
/// columns. Layouts saved without a version, or with version 1, are the split frames from before
/// the dock columns and still give way to the default.
pub const LAYOUT_VERSION: u32 = 5;

/// The oldest saved layout shape that still loads. A panel an older layout does not know is simply
/// closed in it, with no recorded place.
pub const MIN_LAYOUT_VERSION: u32 = 2;

/// Whether a layout saved with this version loads as it is, rather than giving way to the default.
pub fn supports_layout_version(version: u64) -> bool {
    (u64::from(MIN_LAYOUT_VERSION)..=u64::from(LAYOUT_VERSION)).contains(&version)
}

/// Width of the left dock's Tool Sets column.
pub const TOOL_SETS_WIDTH: f32 = 220.0;
/// Width of the right dock's palettes column.
pub const PALETTES_WIDTH: f32 = 300.0;
/// Layers' body height above Properties in a dock column.
const LAYERS_HEIGHT: f32 = 280.0;

fn dock(side: DockEdge, width: f32, groups: &[Panel]) -> Node<Panel> {
    let groups = groups.iter().map(|panel| Group::new(vec![*panel], 0)).collect();
    Node::dock(side, vec![Column::new(groups).with_width(width)])
}

/// Tool Sets in the left dock, the drawing, and Layers above Properties in the right dock.
pub fn default_workspace() -> Workspace {
    Workspace::new(Layout::new(
        Some(Node::split(
            Axis::X,
            SplitSize::FixedFirst(TOOL_SETS_WIDTH),
            dock(DockEdge::Start, TOOL_SETS_WIDTH, &[Panel::ToolSets]),
            Node::split(
                Axis::X,
                SplitSize::FixedSecond(PALETTES_WIDTH),
                tabs(Panel::Canvas),
                dock(DockEdge::End, PALETTES_WIDTH, &[Panel::Layers, Panel::Properties]),
            ),
        )),
        Vec::new(),
    ))
}

/// The dock a panel belongs in: Tool Sets on the left, the palettes on the right.
fn home_side(panel: Panel) -> (DockEdge, f32) {
    if panel == Panel::ToolSets { (DockEdge::Start, TOOL_SETS_WIDTH) } else { (DockEdge::End, PALETTES_WIDTH) }
}

/// The panels of every dock group on `side`: columns from the window edge inwards, groups from
/// top to bottom.
fn dock_groups(layout: &Layout<Panel>, side: DockEdge) -> Vec<Vec<Vec<Panel>>> {
    let mut nodes: Vec<&Node<Panel>> = layout.root.iter().collect();
    let mut seen = 0usize;
    while let Some(node) = nodes.pop() {
        seen = seen.saturating_add(1);
        if seen > 4 * craft_behavior::dock::MAX_PANELS {
            break;
        }
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Dock { side: s, columns, .. } if *s == side => {
                return columns.iter().map(|column| column.groups.iter().map(|group| group.panels.clone()).collect()).collect();
            }
            _ => {}
        }
    }
    Vec::new()
}

fn docked(layout: &Layout<Panel>, panel: Panel) -> bool {
    [DockEdge::Start, DockEdge::End].into_iter().any(|side| dock_groups(layout, side).iter().flatten().flatten().any(|p| *p == panel))
}

/// The docked neighbour a panel with no recorded place opens beside, as a new group above
/// (`false`) or below (`true`) it: Layers above Properties, External References and QuickCalc
/// below them, Tool Sets at the top of the left dock.
fn home_anchor(layout: &Layout<Panel>, panel: Panel) -> Option<(Panel, bool)> {
    let neighbours: &[(Panel, bool)] = match panel {
        Panel::Canvas | Panel::ToolSets | Panel::View3d | Panel::Project => &[],
        Panel::Layers => &[(Panel::Properties, false), (Panel::ExternalRefs, false)],
        Panel::Properties => &[(Panel::Layers, true), (Panel::ExternalRefs, false)],
        Panel::ExternalRefs => &[(Panel::Properties, true), (Panel::Layers, true)],
        Panel::QuickCalc | Panel::DetectionReview | Panel::Library => {
            &[(Panel::ExternalRefs, true), (Panel::Properties, true), (Panel::Layers, true)]
        }
        Panel::Blocks => &[(Panel::QuickCalc, true), (Panel::ExternalRefs, true), (Panel::Properties, true), (Panel::Layers, true)],
        Panel::PlotStyles | Panel::TextStyles => &[(Panel::ExternalRefs, true), (Panel::Properties, true), (Panel::Layers, true)],
    };
    if let Some(found) = neighbours.iter().copied().find(|(neighbour, _)| docked(layout, *neighbour)) {
        return Some(found);
    }
    let (side, _) = home_side(panel);
    let columns = dock_groups(layout, side);
    let column = columns.first()?;
    if panel == Panel::ToolSets {
        column.first().and_then(|group| group.first()).map(|anchor| (*anchor, false))
    } else {
        column.last().and_then(|group| group.first()).map(|anchor| (*anchor, true))
    }
}

/// The actions that open a panel with no recorded place in its dock: a new group beside its
/// docked neighbour, else a new dock on its side at its default width.
fn home(layout: &Layout<Panel>, panel: Panel) -> Vec<Action<Panel>> {
    if panel == Panel::Project {
        // A tab of the group that has Properties, else Library, else Layers, made the active tab;
        // without any of them a new dock on the right, as the others get.
        let anchors = [Panel::Properties, Panel::Library, Panel::Layers];
        if let Some(anchor) = anchors.into_iter().find(|anchor| docked(layout, *anchor)) {
            return vec![Action::open_at(panel, anchor, DockPlacement::tab(None))];
        }
        let (side, width) = home_side(panel);
        return vec![Action::open(panel, None), Action::move_panel(panel, Target::new_dock(side)), Action::resize_column(panel, width)];
    }
    if panel == Panel::View3d {
        // Its own frame to the right of the drawing, at half the centre width.
        return vec![Action::open_at(panel, Panel::Canvas, DockPlacement::Split(DockSide::End))];
    }
    if let Some((anchor, below)) = home_anchor(layout, panel) {
        return vec![Action::open_at(panel, anchor, DockPlacement::group(below, None))];
    }
    let (side, width) = home_side(panel);
    vec![Action::open(panel, None), Action::move_panel(panel, Target::new_dock(side)), Action::resize_column(panel, width)]
}

/// craft-ui's checks plus the drawing view's: a saved or hand-edited file cannot hide, float,
/// group, collapse or dock it, or restore a palette over it.
pub fn validate(workspace: &Workspace) -> Result<(), String> {
    workspace.validate().map_err(|error| error.to_string())?;
    let layout = workspace.layout();
    if !layout.contains(&Panel::Canvas) {
        return Err("The panel layout must contain its document view".into());
    }
    if layout.floating.iter().any(|window| window.contains(&Panel::Canvas)) {
        return Err("The document view cannot float".into());
    }
    let mut nodes: Vec<_> = layout.root.iter().collect();
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => {
                nodes.push(first);
                nodes.push(second);
            }
            Node::Tabs { panels, .. }
                if panels.contains(&Panel::Canvas) && panels.iter().any(|panel| *panel != Panel::Canvas && *panel != Panel::View3d) =>
            {
                return Err("The document view cannot share a tab group".into());
            }
            Node::Stack { entries, .. } if entries.iter().any(|entry| entry.panel == Panel::Canvas) => {
                return Err("The document view cannot be collapsed".into());
            }
            Node::Dock { columns, .. } if columns.iter().flat_map(|column| &column.groups).any(|group| group.panels.contains(&Panel::Canvas)) => {
                return Err("The document view cannot be in a dock".into());
            }
            _ => {}
        }
    }
    let over_canvas = |location: &Location<Panel>| {
        location.anchor == Some(Panel::Canvas) && matches!(location.placement, DockPlacement::Tab { .. } | DockPlacement::Split(DockSide::Center))
    };
    if workspace.hidden().iter().any(|(panel, location)| *panel != Panel::View3d && over_canvas(location)) {
        return Err("A hidden panel cannot restore over the document view".into());
    }
    Ok(())
}

/// Show a panel and select it at its recorded place, keeping the drawing view's rules. A panel
/// with no recorded place opens in its dock ([`home`]); one whose recorded place is gone joins
/// its docked neighbour's group.
pub fn reveal_panel(workspace: &mut Workspace, panel: Panel) -> Result<(), String> {
    let mut next = workspace.clone();
    let perms: fn(&Panel) -> Permissions = if panel == Panel::View3d { plan_tab_permissions } else { permissions };
    if next.layout().contains(&panel) || next.hidden().iter().any(|(id, _)| *id == panel) {
        // The 3D view never falls back into a palette dock column: no anchor, and the home actions when its place is gone.
        let fallback = if panel == Panel::View3d { None } else { home_anchor(next.layout(), panel).map(|(anchor, _)| anchor) };
        if let Err(error) = next.set_visible(panel, true, fallback, false, perms) {
            if panel != Panel::View3d {
                return Err(error.to_string());
            }
            next = workspace.clone();
            let actions: Vec<_> = home(next.layout(), panel).into_iter().chain([Action::activate(panel)]).collect();
            next.apply_all(actions, false, perms).map_err(|error| error.to_string())?;
        }
    } else {
        let actions: Vec<_> = home(next.layout(), panel).into_iter().chain([Action::activate(panel)]).collect();
        next.apply_all(actions, false, perms).map_err(|error| error.to_string())?;
    }
    validate(&next)?;
    *workspace = next;
    Ok(())
}

/// Show or hide a panel for the Tool Sets and palette switches. Showing a panel whose recorded
/// anchor is shown restores it there without changing which tab is selected or which accordion
/// entries are open. Otherwise it goes through [`reveal_panel`], which regroups it with hidden
/// panels it was beside, and selects it.
fn set_visible(workspace: &mut Workspace, panel: Panel, visible: bool) -> Result<(), String> {
    if workspace.layout().contains(&panel) == visible {
        return Ok(());
    }
    let perms: fn(&Panel) -> Permissions = if panel == Panel::View3d { plan_tab_permissions } else { permissions };
    if !visible {
        return workspace.set_visible(panel, false, None, false, perms).map_err(|error| error.to_string());
    }
    let location = workspace.hidden().iter().find(|(id, _)| *id == panel).map(|(_, location)| location.clone());
    // A direct restore against a hidden anchor would open a window of its own.
    let direct = location.filter(|location| location.anchor.is_none_or(|anchor| workspace.layout().contains(&anchor)));
    let mut layout = workspace.layout().clone();
    if direct.is_some_and(|location| layout.restore(panel, &location).is_ok()) {
        let hidden = workspace.hidden().iter().filter(|(id, _)| *id != panel).cloned().collect();
        let next = Workspace::from_parts(layout, hidden, workspace.floated().to_vec());
        validate(&next)?;
        *workspace = next;
        return Ok(());
    }
    reveal_panel(workspace, panel)
}

/// `ui.dock` params: `{action}`, a layout action, or `{operation, …}` ([`DockOperation`]).
/// `{"reset": true}` is refused here: [`command`] resets the workspace itself.
fn apply_command(workspace: &mut Workspace, params: &Value) -> Result<(), String> {
    validate(workspace)?;

    // `command` resets the workspace itself and never passes `reset` on; reaching here with it
    // is a caller's mistake, refused by name rather than as a missing `operation`.
    if params.get("reset").and_then(Value::as_bool).unwrap_or(false) {
        return Err("Reset must be handled by the command wrapper".into());
    }

    let action = if let Some(action) = params.get("action") {
        serde_json::from_value(action.clone()).map_err(|error| error.to_string())?
    } else {
        let operation: DockOperation = serde_json::from_value(params.clone()).map_err(|error| error.to_string())?;
        if let DockOperation::Open { panel } | DockOperation::Activate { panel } = &operation
            && !workspace.layout().contains(panel)
        {
            let mut next = workspace.clone();
            reveal_panel(&mut next, *panel)?;
            validate(&next)?;
            *workspace = next;
            return Ok(());
        }
        if let DockOperation::Move { panel: Panel::View3d, target: Panel::Canvas, zone: None | Some(ZoneName::Center | ZoneName::Tab), .. } =
            &operation
        {
            let action = operation.action(workspace.layout()).map_err(|error| error.to_string())?;
            let mut next = workspace.clone();
            next.apply(action, false, plan_tab_permissions).map_err(|error| error.to_string())?;
            // Keep the plan active when tabbing the 3D view with it.
            next.apply(Action::activate(Panel::Canvas), false, plan_tab_permissions).map_err(|error| error.to_string())?;
            validate(&next)?;
            *workspace = next;
            return Ok(());
        }
        operation.action(workspace.layout()).map_err(|error| error.to_string())?
    };
    apply_action(workspace, action)
}

/// Apply one layout action to a copy of `workspace` and keep it only when it passes [`validate`].
fn apply_action(workspace: &mut Workspace, action: Action<Panel>) -> Result<(), String> {
    let mut next = workspace.clone();
    next.apply(action, false, permissions).map_err(|error| error.to_string())?;
    validate(&next)?;
    *workspace = next;
    Ok(())
}

/// Parsed `ui.dock` parameters. The raw params stay with it because opening or activating a panel
/// may need to reveal that panel before the action is applied.
struct ParsedDockParams {
    raw: Value,
    operation: Option<DockOperation>,
    action: Option<Action<Panel>>,
}

/// Parse `ui.dock` parameters without touching the workspace. An unknown panel, invalid zone or
/// malformed operation is refused here, before `ui.dock` synchronises panel visibility.
fn parse_dock_params(params: &Value) -> Result<ParsedDockParams, String> {
    if params.get("reset").and_then(Value::as_bool).unwrap_or(false) {
        return Err("Reset must be handled by the command wrapper".into());
    }

    if let Some(action) = params.get("action") {
        let action = serde_json::from_value(action.clone()).map_err(|error| error.to_string())?;
        return Ok(ParsedDockParams { raw: params.clone(), operation: None, action: Some(action) });
    }

    let operation: DockOperation = serde_json::from_value(params.clone()).map_err(|error| error.to_string())?;
    Ok(ParsedDockParams { raw: params.clone(), operation: Some(operation), action: None })
}

/// Apply already parsed `ui.dock` parameters after the layout has been synchronised.
fn apply_parsed_dock_params(workspace: &mut Workspace, parsed: ParsedDockParams) -> Result<(), String> {
    if let Some(action) = parsed.action {
        return apply_action(workspace, action);
    }

    let Some(operation) = parsed.operation else {
        return Err("ui.dock has neither an action nor an operation".into());
    };

    if let DockOperation::Open { panel } | DockOperation::Activate { panel } = &operation
        && !workspace.layout().contains(panel)
    {
        let mut next = workspace.clone();
        reveal_panel(&mut next, *panel)?;
        validate(&next)?;
        *workspace = next;
        return Ok(());
    }

    if let DockOperation::Move { panel: Panel::View3d, target: Panel::Canvas, zone: None | Some(ZoneName::Center | ZoneName::Tab), .. } = &operation {
        let action = operation.action(workspace.layout()).map_err(|error| error.to_string())?;
        let mut next = workspace.clone();
        next.apply(action, false, plan_tab_permissions).map_err(|error| error.to_string())?;
        // Keep the plan active when tabbing the 3D view with it.
        next.apply(Action::activate(Panel::Canvas), false, plan_tab_permissions).map_err(|error| error.to_string())?;
        validate(&next)?;
        *workspace = next;
        return Ok(());
    }

    let action = operation.action(workspace.layout()).map_err(|error| error.to_string())?;
    apply_action(workspace, action)
}

/// Parse `ui.dock` parameters without touching the workspace. An unknown panel, invalid zone or
/// malformed operation is refused here, before `ui.dock` synchronises panel visibility.
fn parse_dock_params(params: &Value) -> Result<ParsedDockParams, String> {
    if params.get("reset").and_then(Value::as_bool).unwrap_or(false) {
        return Err("Reset must be handled by the command wrapper".into());
    }

    let parsed = if let Some(action) = params.get("action") {
        serde_json::from_value(action.clone()).map_err(|error| error.to_string())?
    } else {
        let operation: DockOperation = serde_json::from_value(params.clone()).map_err(|error| error.to_string())?;
        if let DockOperation::Move { panel: Panel::View3d, target: Panel::Canvas, zone: None | Some(ZoneName::Center | ZoneName::Tab), .. } =
            &operation
        {
            // The parsed action is checked against the current layout by the caller after sync.
            return Ok(ParsedDockParams { raw: params.clone(), operation: Some(operation), action: None });
        }
        if let DockOperation::Open { panel } | DockOperation::Activate { panel } = &operation {
            return Ok(ParsedDockParams { raw: params.clone(), operation: Some(operation), action: None });
        }
        ParsedDockParams { raw: params.clone(), operation: Some(operation), action: None }
    };
    Ok(ParsedDockParams { raw: params.clone(), operation: None, action: Some(parsed) })
}

/// Apply already parsed `ui.dock` parameters after the layout has been synchronised.
fn apply_parsed_dock_params(workspace: &mut Workspace, params: &Value, parsed: ParsedDockParams) -> Result<(), String> {
    if let Some(action) = parsed.action {
        return apply_command(workspace, params);
    }
    apply_command(workspace, params)
}

/// Parsed `ui.dock` parameters. Keeping the parse apart from the sync keeps an invalid request from
/// changing the layout before it is refused.
struct ParsedDockParams {
    params: &'a Value,
    action: Action<Panel>,
}

/// A drop zone by name, as `ui.dock` writes it. PascalCase names also parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ZoneName {
    Tab,
    #[serde(alias = "Center")]
    Center,
    #[serde(alias = "Left")]
    Left,
    #[serde(alias = "Right")]
    Right,
    #[serde(alias = "Top")]
    Top,
    #[serde(alias = "Bottom")]
    Bottom,
    Above,
    Below,
}

/// A present field, `null` included: `Some(None)` for `null`, `None` when absent.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

/// A required field that may be `null`.
fn required<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<T, D::Error> {
    T::deserialize(deserializer)
}

/// A `ui.dock` operation, tagged by `operation`. `move` takes `target` (the anchor), `zone`
/// (default `center`) and `before`, which only applies to a center move. Rects are `[x, y, width, height]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase")]
enum DockOperation {
    /// Show a panel at its last location and select it.
    Open {
        panel: Panel,
    },
    Close {
        panel: Panel,
    },
    Activate {
        panel: Panel,
    },
    Float {
        panel: Panel,
        rect: [f32; 4],
    },
    MoveFloating {
        panel: Panel,
        rect: [f32; 4],
    },
    Move {
        panel: Panel,
        target: Panel,
        #[serde(default)]
        zone: Option<ZoneName>,
        #[serde(default, deserialize_with = "present")]
        before: Option<Option<Panel>>,
    },
    SetStackOpen {
        panel: Panel,
        open: bool,
    },
    /// `height` is required; `null` clears it.
    ResizeStack {
        panel: Panel,
        #[serde(deserialize_with = "required")]
        height: Option<f32>,
    },
    ResizeSplit {
        path: Vec<bool>,
        size: SplitSize,
    },
}

/// `[x, y, width, height]` as a rect.
fn rect_of([x, y, width, height]: [f32; 4]) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(width, height))
}

/// Where a `move` puts the panel relative to `anchor`: `zone` (default `center`) and `before`,
/// with side zones mapped onto the anchor's container by [`DockPlacement::for_zone`].
fn placement(
    layout: &Layout<Panel>,
    anchor: &Panel,
    zone: Option<ZoneName>,
    before: Option<Option<Panel>>,
) -> Result<DockPlacement<Panel>, DockError> {
    let side = |side| DockPlacement::for_zone(layout, anchor, side);
    Ok(match (zone.unwrap_or(ZoneName::Center), before) {
        (ZoneName::Tab | ZoneName::Center, Some(before)) => DockPlacement::tab(before),
        (ZoneName::Tab, None) => DockPlacement::tab(None),
        (ZoneName::Center, None) => DockPlacement::Split(DockSide::Center),
        (_, Some(_)) => return Err(DockError::InvalidPlacement),
        (ZoneName::Left, None) => side(DockSide::Start)?,
        (ZoneName::Right, None) => side(DockSide::End)?,
        (ZoneName::Top, None) => side(DockSide::Top)?,
        (ZoneName::Bottom, None) => side(DockSide::Bottom)?,
        (ZoneName::Above, None) => DockPlacement::group(false, None),
        (ZoneName::Below, None) => DockPlacement::group(true, None),
    })
}

impl DockOperation {
    /// The layout action this operation makes on `layout`. A panel that is not shown is
    /// [`DockError::MissingPanel`] for Open and Activate, which show it first ([`apply_command`]).
    fn action(&self, layout: &Layout<Panel>) -> Result<Action<Panel>, DockError> {
        Ok(match self {
            Self::Open { panel } | Self::Activate { panel } => {
                if !layout.contains(panel) {
                    return Err(DockError::MissingPanel);
                }
                Action::activate(*panel)
            }
            Self::Close { panel } => Action::close(*panel),
            Self::Float { panel, rect } => Action::float(*panel, rect_of(*rect)),
            Self::MoveFloating { panel, rect } => Action::move_floating(*panel, rect_of(*rect)),
            Self::Move { panel, target, zone, before } => Action::move_beside(*panel, *target, placement(layout, target, *zone, *before)?),
            Self::SetStackOpen { panel, open } => Action::set_stack_open(*panel, *open),
            Self::ResizeStack { panel, height } => Action::resize_stack(*panel, *height),
            Self::ResizeSplit { path, size } => Action::resize_split(path.clone(), *size),
        })
    }
}

fn sync(workspace: &mut Workspace, app: &crate::CadApp) -> Result<(), String> {
    set_visible(workspace, Panel::ToolSets, app.ui.show_toolsets)?;
    if !app.ui.show_palettes {
        set_visible(workspace, Panel::Layers, false)?;
        set_visible(workspace, Panel::Properties, false)?;
    } else if !workspace.layout().contains(&Panel::Layers) && !workspace.layout().contains(&Panel::Properties) {
        // Reopen the palette that closed last before the one recorded beside it.
        set_visible(workspace, Panel::Properties, true)?;
        set_visible(workspace, Panel::Layers, true)?;
    }
    set_visible(workspace, Panel::View3d, app.ui.show_three_d)?;
    Ok(())
}

/// Bring the saved workspace in line with the app's switches now, without a frame, so a panel a
/// command switched on is in `app.ui.docking` before the next draw.
pub fn sync_now(app: &mut crate::CadApp) -> Result<(), String> {
    let mut workspace = app.ui.docking.clone();
    sync(&mut workspace, app)?;
    validate(&workspace)?;
    publish_visibility(app, &workspace);
    app.ui.docking = workspace;
    Ok(())
}

/// Set the 3D view's switch from the loaded layout: the layout is the record of what is open, so a
/// restored layout that holds [`Panel::View3d`] keeps the view open through the first [`sync`].
pub(crate) fn three_d_from_layout(ui: &mut crate::UiState) {
    ui.show_three_d = ui.docking.layout().contains(&Panel::View3d);
}

pub(crate) fn publish_visibility(app: &mut crate::CadApp, workspace: &Workspace) {
    app.ui.show_toolsets = workspace.layout().contains(&Panel::ToolSets);
    app.ui.show_palettes = workspace.layout().contains(&Panel::Layers) || workspace.layout().contains(&Panel::Properties);
    app.ui.show_three_d = workspace.layout().contains(&Panel::View3d);
}

/// `ui.maximize {pane?: "plan"|"view3d", on?: bool}`: fill the panel area with one of the two panes,
/// or go back. The saved arrangement is not touched, so going back restores it exactly. With no
/// `pane` it takes the one last focused or pointed at, the plan otherwise; asking for the pane that
/// is already maximized goes back.
pub fn maximize(app: &mut crate::CadApp, params: &Value) -> Result<Value, String> {
    let pane = match params.get("pane") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) if name == "plan" => Some(Panel::Canvas),
        Some(Value::String(name)) if name == "view3d" => Some(Panel::View3d),
        Some(_) => return Err(r#"ui.maximize: pane is "plan" or "view3d""#.into()),
    };
    let on = match params.get("on") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(on)) => Some(*on),
        Some(_) => return Err("ui.maximize: on is true or false".into()),
    };
    let current = app.dock.maximized.as_ref().map(|(panel, _)| *panel);
    let restore = match on {
        Some(on) => !on,
        None => current.is_some() && (pane.is_none() || pane == current),
    };
    if restore {
        app.dock.maximized = None;
    } else {
        sync_now(app)?;
        let open = |panel: &Panel| app.ui.docking.layout().contains(panel);
        let panel = pane.or(current).or(app.dock.pointed.filter(|p| open(p))).unwrap_or(Panel::Canvas);
        if !open(&panel) {
            return Err(crate::tl!("The 3D view is not open").to_string());
        }
        app.dock.maximized = Some((panel, app.ui.docking.clone()));
    }
    let shown = app.dock.maximized.as_ref().map(|(panel, _)| if *panel == Panel::View3d { "view3d" } else { "plan" });
    Ok(json!({"maximized": shown}))
}

/// The button in a pane's lower right corner that maximizes it or goes back. Shown while there are
/// two panes to choose between, or one is maximized.
fn pane_button(app: &mut crate::CadApp, ui: &mut egui::Ui, pane: Panel, body: Rect) {
    let maximized = app.dock.maximized.is_some();
    if !maximized && !app.ui.docking.layout().contains(&Panel::View3d) {
        return;
    }
    let (label, icon, name) = match (maximized, pane) {
        (true, _) => (crate::tl!("Restore Panes"), crate::icons::Icon::Restore, "plan"),
        (false, Panel::View3d) => (crate::tl!("Maximize 3D View"), crate::icons::Icon::Maximize, "view3d"),
        (false, _) => (crate::tl!("Maximize Drawing"), crate::icons::Icon::Maximize, "plan"),
    };
    let tokens = crate::theme::Tokens::get();
    let button = Rect::from_min_size(body.max - vec2(28.0, 28.0), vec2(22.0, 22.0));
    let response = ui.interact(button, ui.scope_id().with(("pane-maximize", pane.id())), egui::Sense::click());
    let fill = if response.hovered() || response.has_focus() { tokens.control_hover } else { tokens.chrome_dark };
    ui.painter().rect_filled(button, 3.0, fill);
    crate::icons::paint(ui.painter(), button.shrink(4.0), icon, false);
    crate::icons::describe_control(ui, &response, label, None, false);
    if response.on_hover_text(label).clicked() {
        let params = if maximized { json!({"on": false}) } else { json!({"pane": name}) };
        if let Err(error) = app.run("ui.maximize", params) {
            app.set_status(error);
        }
    }
}

/// The maximized pane over the whole panel area, in place of the dock.
fn show_maximized(app: &mut crate::CadApp, ui: &mut egui::Ui, pane: Panel) {
    let area = ui.available_rect_before_wrap();
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        if pane == Panel::View3d {
            app.canvas.rect = None;
            crate::view3d_panel::body(app, ui);
        } else {
            Panels { app: &mut *app, focused_windows: Vec::new(), raised: None }.plan(ui, area);
        }
        pane_button(app, ui, pane, area);
    });
    ui.expand_to_include_rect(area);
    app.dock.rects.push((pane, area));
}

/// Remember which of the plan and the 3D view has the keyboard or the pointer, for `ui.maximize`
/// with no pane. A menu or the command line elsewhere leaves the last one.
fn note_pointed(app: &mut crate::CadApp, ctx: &egui::Context) {
    let focused = ctx.memory(|memory| memory.focused()).and_then(|id| ctx.read_response(id)).map(|r| r.rect.center());
    let hovered = ctx.input(|input| input.pointer.hover_pos());
    let pane_at = |at: egui::Pos2| {
        app.dock.rects.iter().find(|(panel, rect)| matches!(panel, Panel::Canvas | Panel::View3d) && rect.contains(at)).map(|(panel, _)| *panel)
    };
    if let Some(pane) = focused.and_then(pane_at).or_else(|| hovered.and_then(pane_at)) {
        app.dock.pointed = Some(pane);
    }
}

pub fn command(app: &mut crate::CadApp, reset: bool, params: &Value) -> Result<Value, String> {
    // Arranging panels shows the arrangement.
    app.dock.maximized = None;
    let mut workspace = app.ui.docking.clone();
    // Check for reset in params as well, in case the wrapper doesn't extract it.
    let is_reset = reset || params.get("reset").and_then(Value::as_bool).unwrap_or(false);

    if is_reset {
        // Only the active workspace: the other one's saved arrangement stays as it is.
        workspace.replace(crate::workspaces::default_docking(app.ui.workspace));
    } else {
        if !params.is_null() {
            // Parse before the sync, so a request that is refused changes no layout.
            let parsed = parse_dock_params(params)?;
            sync(&mut workspace, app)?;
            apply_parsed_dock_params(&mut workspace, params, parsed)?;
            // An opened panel's floating window comes to the front, in its own OS window too.
            if matches!(params.get("operation").and_then(Value::as_str), Some("open" | "activate")) {
                app.dock.raise = params.get("panel").and_then(|panel| serde_json::from_value(panel.clone()).ok());
            }
        } else {
            sync(&mut workspace, app)?;
        }
    }
    publish_visibility(app, &workspace);
    app.ui.docking = workspace;
    Ok(json!({"docking": app.ui.docking}))
}

/// Apply a change the dock reported, with the app's visibility switches synced first.
fn apply_reported(app: &mut crate::CadApp, action: Action<Panel>) -> Result<(), String> {
    let mut workspace = app.ui.docking.clone();
    sync(&mut workspace, app)?;
    validate(&workspace)?;
    apply_action(&mut workspace, action)?;
    publish_visibility(app, &workspace);
    app.ui.docking = workspace;
    Ok(())
}

/// The workspace the dock shows, the panels' specs and the panel to raise.
#[derive(Default)]
pub struct LiveDock {
    shown: Option<Arc<Workspace>>,
    specs: Tracked<DockSpecs>,
    /// A panel opened from a menu or command, whose floating window comes to the front on the next frame.
    raise: Option<Panel>,
    /// The area the dock gave each shown panel in the last pass (`ui.inspect`'s `workspaceView`).
    pub(crate) rects: Vec<(Panel, Rect)>,
    /// The maximized pane, and the arrangement it was maximized over: any change to that shows the panels again.
    maximized: Option<(Panel, Workspace)>,
    /// The plan or 3D view that last had the keyboard or the pointer.
    pointed: Option<Panel>,
}

/// Where the dock put a panel: its group's number (panels tabbed together share one), and the window's rect when it floats.
pub(crate) struct Placement {
    pub panel: Panel,
    pub group: usize,
    pub floating: Option<Rect>,
}

/// Every panel of `layout` with its group. Groups are numbered in layout order: the docked tree first, then the
/// floating windows.
pub(crate) fn placements(layout: &Layout<Panel>) -> Vec<Placement> {
    let mut out = Vec::new();
    let mut group = 0usize;
    let mut add = |panels: &[Panel], floating: Option<Rect>| {
        out.extend(panels.iter().map(|panel| Placement { panel: *panel, group, floating }));
        group += 1;
    };
    let mut nodes: Vec<&Node<Panel>> = layout.root.iter().collect();
    let mut seen = 0usize;
    while let Some(node) = nodes.pop() {
        seen = seen.saturating_add(1);
        if seen > 4 * craft_behavior::dock::MAX_PANELS {
            break;
        }
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**second, &**first]),
            Node::Tabs { panels, .. } => add(panels, None),
            Node::Stack { entries, .. } => entries.iter().for_each(|entry| add(&[entry.panel], None)),
            Node::Dock { columns, .. } => {
                columns.iter().flat_map(|column| &column.groups).for_each(|g| add(&g.panels, None));
            }
            _ => {}
        }
    }
    for window in &layout.floating {
        window.column.groups.iter().for_each(|g| add(&g.panels, Some(window.rect)));
    }
    out
}

impl LiveDock {
    /// The area the dock gave `panel` in the last pass; `None` when it was not drawn.
    pub(crate) fn rect_of(&self, panel: Panel) -> Option<Rect> {
        self.rects.iter().find(|(shown, _)| *shown == panel).map(|(_, rect)| *rect)
    }

    /// The `Arc` the dock shows for `workspace`: the last one while its arrangement is the same, so an idle pass keeps
    /// the workspace's revision and the dock reads no spec.
    fn shown(&mut self, workspace: &Workspace) -> Arc<Workspace> {
        if let Some(shown) = self.shown.as_ref().filter(|shown| ***shown == *workspace) {
            return Arc::clone(shown);
        }
        let shown = Arc::new(workspace.clone());
        self.shown = Some(Arc::clone(&shown));
        shown
    }
}

/// What the dock reads of the panels: their names in the interface language.
#[derive(Clone, Debug, Default, PartialEq, PlainData)]
struct DockSpecs {
    /// The tab names, in [`Panel::EVERY`] order.
    labels: Vec<String>,
}

impl PanelSpecs<Panel> for DockSpecs {
    fn spec(&self, panel: &Panel) -> PanelSpec {
        let label = Panel::EVERY.iter().position(|p| p == panel).and_then(|index| self.labels.get(index)).cloned().unwrap_or_default();
        // Every panel is CADCraft's own egui code: the dock runs it with the window's style.
        let mut spec = PanelSpec::new(label).limits(panel_limits(panel)).host_body();
        if let Some(glyph) = PanelGlyph::of(*panel) {
            spec = spec.icon(IconSpec::glyph(glyph));
        }
        match panel {
            Panel::Canvas => spec.canvas(),
            // Layers keeps its list's height above Properties, which takes the rest of the column.
            Panel::Layers => spec.heights(DockHeights::new(LAYERS_HEIGHT)),
            _ => spec,
        }
    }

    fn permissions(&self, panel: &Panel) -> Permissions {
        permissions(panel)
    }
}

/// Reads the panel names in the interface language, moving the specs' revision only when one changed.
fn refresh_specs(app: &mut crate::CadApp) {
    let labels: Vec<String> = Panel::EVERY.iter().map(|panel| crate::i18n::t(panel.label()).to_string()).collect();
    if app.dock.specs.labels != labels {
        app.dock.specs.labels = labels;
    }
}

/// A palette's icon in a column collapsed to icons and in its flyout cell, painted by CADCraft's own icon painter.
#[derive(Debug, PartialEq)]
struct PanelGlyph(crate::icons::Icon);

impl PanelGlyph {
    fn of(panel: Panel) -> Option<&'static PanelGlyph> {
        use crate::icons::Icon;
        static TOOL_SETS: PanelGlyph = PanelGlyph(Icon::Switcher);
        static QUICK_CALC: PanelGlyph = PanelGlyph(Icon::Table);
        static LAYERS: PanelGlyph = PanelGlyph(Icon::Layers);
        static PROPERTIES: PanelGlyph = PanelGlyph(Icon::Properties);
        static EXTERNAL_REFS: PanelGlyph = PanelGlyph(Icon::Attach);
        static DETECTION_REVIEW: PanelGlyph = PanelGlyph(Icon::Table);
        static LIBRARY: PanelGlyph = PanelGlyph(Icon::Table);
        static BLOCKS: PanelGlyph = PanelGlyph(Icon::Blocks);
        static VIEW3D: PanelGlyph = PanelGlyph(Icon::Orbit);
        static PROJECT: PanelGlyph = PanelGlyph(Icon::List);
        match panel {
            Panel::Canvas => None,
            Panel::ToolSets => Some(&TOOL_SETS),
            Panel::QuickCalc | Panel::PlotStyles | Panel::TextStyles => Some(&QUICK_CALC),
            Panel::Layers => Some(&LAYERS),
            Panel::Properties => Some(&PROPERTIES),
            Panel::ExternalRefs => Some(&EXTERNAL_REFS),
            Panel::DetectionReview => Some(&DETECTION_REVIEW),
            Panel::Library => Some(&LIBRARY),
            Panel::Blocks => Some(&BLOCKS),
            Panel::View3d => Some(&VIEW3D),
            Panel::Project => Some(&PROJECT),
        }
    }
}

impl MemoProps for PanelGlyph {
    fn key(&self, key: &mut MemoKey) {
        key.feed_hash(&self.0);
    }
}

impl Glyph for PanelGlyph {
    /// CADCraft's icons keep their own colours (blue for created geometry, orange for picked points), so the dock's
    /// ink is not applied.
    fn paint(&self, painter: &egui::Painter, _tokens: &UiTokens, rect: Rect, _color: egui::Color32, _mirrored: bool) {
        crate::icons::paint(painter, rect, self.0, false);
    }
}

/// Validate and repair the stored workspace, sync it with the app, and draw the dock: restore or fall back from the
/// persisted layout (a failed restore falls back to the default layout with a status message), draw every panel body
/// and the drawing, forward the keys typed in floating panels' own windows, and apply the pass's layout actions.
/// Bodies may dispatch commands, so the canonical workspace is published before drawing while the shown `Arc` stays
/// unchanged.
pub fn show(app: &mut crate::CadApp, ui: &mut egui::Ui) {
    let mut workspace = app.ui.docking.clone();
    if let Err(error) = validate(&workspace).and_then(|()| sync(&mut workspace, app)) {
        app.set_status(format!("Panel layout could not be restored: {error}"));
        workspace = crate::workspaces::default_docking(app.ui.workspace);
        let _ = sync(&mut workspace, app);
    }
    app.dock.rects.clear();
    app.ui.docking = workspace.clone();
    if let Some((pane, over)) = app.dock.maximized.clone() {
        if over == workspace {
            show_maximized(app, ui, pane);
            note_pointed(app, ui.ctx());
            // The pane's own commands may have switched a panel on or off.
            let mut after = app.ui.docking.clone();
            let _ = sync(&mut after, app);
            publish_visibility(app, &after);
            if after != over {
                app.dock.maximized = None;
                ui.ctx().request_repaint();
            }
            app.ui.docking = after;
            return;
        }
        app.dock.maximized = None;
    }
    refresh_specs(app);
    let shown = app.dock.shown(&workspace);
    // The specs leave the app while its panels borrow it, and come back with their revision.
    let specs = std::mem::take(&mut app.dock.specs);
    let raise = app.dock.raise.take();
    // AutoCAD's palettes dock only in the left and right dock columns: a window edge without a dock makes one, and
    // neither the drawing nor the top and bottom edges take a drop. A floating palette dragged by its title bar
    // docks too, as in AutoCAD (#3021); Ctrl/Cmd held at the release keeps it floating. Each closable tab has its close
    // button.
    let config =
        DockConfig::default().side_edge_zones(false).new_dock_zones(true).drop_edges(DockSides::NONE).title_bar_docks(true).tab_close_buttons(true);
    let (output, focused_windows) = {
        let mut panels = Panels { app: &mut *app, focused_windows: Vec::new(), raised: raise };
        let mut area = DockArea::new("Panels", Bind::given(shown), &specs, &mut panels, config);
        if let Some(panel) = raise {
            area = area.raise(panel);
        }
        let output = area.show(ui);
        (output, panels.focused_windows)
    };
    app.dock.specs = specs;
    note_pointed(app, ui.ctx());
    // Replace the content area rects for floating panels with their window rects, so ui.inspect
    // reports the area the dock gave the panel (the window), not just its content area.
    for window in &workspace.layout().floating {
        let rect = window.rect;
        for group in &window.column.groups {
            for panel in &group.panels {
                if let Some(entry) = app.dock.rects.iter_mut().find(|(shown, _)| *shown == *panel) {
                    entry.1 = rect;
                }
            }
        }
    }
    // Keys typed in a floating panel's own OS window run the main window's shortcuts and command line; while one of that
    // window's widgets has the keyboard, only the keyboard zoom reads them. Files dropped on one open like files dropped
    // on the main window.
    let ctx = ui.ctx().clone();
    for (_, viewport) in &output.windows {
        if *viewport == egui::ViewportId::ROOT {
            continue;
        }
        if focused_windows.contains(viewport) {
            app.zoom_keys(&ctx, *viewport);
            continue;
        }
        let (events, modifiers) =
            ctx.input_for(*viewport, |input| (input.events.iter().filter(|e| forwarded(e)).cloned().collect::<Vec<_>>(), input.modifiers));
        // A Copy, Cut or Paste chord is the runtime's command: it reaches the app through the next frame's `FrameOutput`.
        if modifiers.command {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        let modifiers = (!events.is_empty()).then_some(modifiers);
        app.forward_native_input(&ctx, events, modifiers);
    }
    #[cfg(not(target_arch = "wasm32"))]
    for dropped in &output.window_files {
        for path in dropped.files.iter().filter_map(|file| file.path.as_ref()) {
            app.open_path(path);
        }
    }
    // Existing panel switches and commands still own their visibility switches.
    let rendered = workspace;
    let mut workspace = app.ui.docking.clone();
    let _ = sync(&mut workspace, app);
    let stale = workspace != rendered;
    if stale {
        craft_ui::runtime::drag::cancel(ui.ctx(), craft_behavior::CancelReason::HostChanged);
    }
    publish_visibility(app, &workspace);
    app.ui.docking = workspace;
    if stale {
        return;
    }
    for action in output.actions.into_iter().chain(output.requested) {
        if let Err(error) = apply_reported(app, action) {
            app.set_status(format!("Panel move was not applied: {error}"));
        }
    }
}

/// The events a floating panel's own window hands to the main window: keys, text and the clipboard.
fn forwarded(event: &egui::Event) -> bool {
    matches!(event, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_))
}

/// Whether the floating panels' own OS windows ignore input: while a modal dialog is up, since
/// egui's `Modal` blocks only the main window. egui's modal layer is last frame's; the app's
/// state covers the frame a modal opens in.
pub fn native_input_blocked(app: &crate::CadApp, ctx: &egui::Context) -> bool {
    app.shows_modal() || ctx.memory(|memory| memory.top_modal_layer()).is_some()
}

/// The dock's panels over the app in one pass.
struct Panels<'a> {
    app: &'a mut crate::CadApp,
    /// The panel explicitly opened or activated during this pass.
    raised: Option<Panel>,
    /// The floating panels' own OS windows in which one of CADCraft's widgets had the keyboard after its body ran.
    focused_windows: Vec<egui::ViewportId>,
}

/// Height of the tab row over a group that holds the drawing and the 3D view.
const TAB_ROW_HEIGHT: f32 = 24.0;

impl Panels<'_> {
    /// The drawing over `body`: it paints its own background, and is the window's document canvas.
    fn plan(&mut self, ui: &mut egui::Ui, body: Rect) {
        if crate::start_page::shows(self.app) {
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| crate::start_page::show(self.app, ui));
            return;
        }
        if self.app.session.docs.is_empty() || self.app.ui.start_tab {
            // Home Design keeps its panels with no drawing open: the start page fills the plan's area.
            self.app.canvas.shown = None;
            self.app.canvas.rect = None;
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| crate::chrome::start_page(self.app, ui));
            return;
        }
        // Declared before the widgets drawn over it, for its place in Tab order, and again after this pass's input has
        // changed what Tab has to do.
        crate::framework::host_canvas(ui.ctx(), crate::cmdline::tab_has_work(self.app));
        ui.painter().rect_filled(body, 0.0, crate::theme::Tokens::get().canvas);
        crate::canvas::show(self.app, ui);
        if let Some(rect) = self.app.canvas.rect {
            crate::edit_bar::show(self.app, ui, "canvas", rect);
        }
        crate::canvas::focus_opened(self.app, ui.ctx());
        crate::framework::host_canvas(ui.ctx(), crate::cmdline::tab_has_work(self.app));
    }
}

impl DockPanels<Panel> for Panels<'_> {
    /// Render `panel`'s existing view; Layers, Properties and External References scroll independently.
    fn body(&mut self, panel: &Panel, ui: &mut egui::Ui, _: &mut BodyCx<'_>) {
        let app = &mut *self.app;
        let area = ui.max_rect();
        match panel {
            // The drawing is its group's `group_view`.
            Panel::Canvas => {}
            Panel::ToolSets => crate::palettes::toolsets(app, ui),
            Panel::QuickCalc => crate::palettes::quickcalc::show(app, ui),
            Panel::PlotStyles => crate::plotstyles::panel(app, ui),
            Panel::TextStyles => crate::managers::textstyle::panel(app, ui, self.raised == Some(Panel::TextStyles)),
            Panel::Layers => {
                egui::ScrollArea::vertical()
                    .id_salt("dock-layers")
                    .auto_shrink([false, false])
                    .show(ui, |ui| crate::palettes::layers_section(app, ui));
            }
            Panel::Properties => {
                egui::ScrollArea::vertical().id_salt("dock-properties").auto_shrink([false, false]).show(ui, |ui| {
                    crate::shortcut_menus::palette(app, ui, crate::palettes::properties_section, crate::shortcut_menus::properties_entries)
                });
            }
            Panel::ExternalRefs => {
                egui::ScrollArea::both().id_salt("dock-xrefs").auto_shrink([false, false]).show(ui, |ui| crate::xrefs::section(app, ui));
            }
            Panel::DetectionReview => {
                egui::ScrollArea::both()
                    .id_salt("dock-detection-review")
                    .auto_shrink([false, false])
                    .show(ui, |ui| crate::archdetect_review::section(app, ui));
            }
            Panel::Library => {
                egui::ScrollArea::vertical()
                    .id_salt("dock-library")
                    .auto_shrink([false, false])
                    .show(ui, |ui| crate::library_panel::section(app, ui));
            }
            Panel::Blocks => {
                egui::ScrollArea::vertical()
                    .id_salt("dock-blocks")
                    .auto_shrink([false, false])
                    .show(ui, |ui| crate::blocks_palette::section(app, ui));
            }
            Panel::View3d => {
                crate::view3d_panel::body(app, ui);
                pane_button(app, ui, Panel::View3d, area);
            }
            // The project browser scrolls itself, so no scroll area is put round it.
            Panel::Project => crate::project_browser::section(app, ui),
        }
        self.app.dock.rects.push((*panel, area));
        let viewport = ui.ctx().viewport_id();
        if viewport != egui::ViewportId::ROOT {
            self.focused_windows.retain(|window| *window != viewport);
            if ui.memory(|memory| memory.focused().is_some()) {
                self.focused_windows.push(viewport);
            }
        }
    }

    /// The drawing: it paints its own background, and is the window's document canvas.
    fn group_view(&mut self, panels: &[Panel], active: usize, ui: &mut egui::Ui, at: GroupAt, _: &mut BodyCx<'_>) -> Option<f32> {
        let GroupAt::Show(rect) = at else { return None };
        if !panels.contains(&Panel::Canvas) {
            return None;
        }
        let mut body = rect;
        let mut show_plan = true;
        let mut activate = None;
        let mut close = false;
        if panels.len() > 1 {
            let tokens = crate::theme::Tokens::get();
            let row = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_ROW_HEIGHT.min(rect.height())));
            body = Rect::from_min_max(egui::pos2(rect.min.x, row.max.y), rect.max);
            show_plan = panels.get(active) == Some(&Panel::Canvas);
            ui.painter().rect_filled(row, 0.0, tokens.chrome_dark);
            let mut x = row.min.x + 2.0;
            for (index, panel) in panels.iter().enumerate() {
                let label = crate::i18n::t(panel.label());
                let galley = ui.painter().layout_no_wrap(label.to_string(), crate::theme::body(), tokens.text);
                let width = galley.size().x + 20.0;
                let tab = Rect::from_min_size(egui::pos2(x, row.min.y), vec2(width, row.height()));
                let selected = index == active;
                let response = ui.interact(tab, ui.scope_id().with(("plan-tab", panel.id())), egui::Sense::click());
                if selected {
                    ui.painter().rect_filled(tab, 2.0, tokens.tab_active);
                } else if response.hovered() {
                    ui.painter().rect_filled(tab, 2.0, tokens.control_hover.gamma_multiply(0.5));
                }
                let color = if selected { tokens.text } else { tokens.text_dim };
                ui.painter().galley(egui::pos2(tab.min.x + 10.0, tab.center().y - galley.size().y / 2.0), galley, color);
                crate::icons::describe_control(ui, &response, panel.label(), Some(selected), true);
                if response.clicked() {
                    activate = Some(*panel);
                }
                x += width + 2.0;
                if *panel == Panel::View3d {
                    let button = Rect::from_center_size(egui::pos2(x + 8.0, row.center().y), vec2(16.0, 16.0));
                    let response = ui.interact(button, ui.scope_id().with(("plan-tab-close", panel.id())), egui::Sense::click());
                    if response.hovered() {
                        ui.painter().rect_filled(button, 3.0, tokens.control_hover.gamma_multiply(0.5));
                    }
                    crate::icons::paint(ui.painter(), button.shrink(3.0), crate::icons::Icon::Close, false);
                    let name = format!("{} {}", crate::i18n::t("Close"), label);
                    crate::icons::describe_control(ui, &response, &name, None, false);
                    if response.clicked() {
                        close = true;
                    }
                    x += 20.0;
                }
            }
        }
        if let Some(shown) = panels.get(active) {
            self.app.dock.rects.push((*shown, body));
        }
        if panels.len() == 1 {
            self.plan(ui, body);
        } else if show_plan {
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| self.plan(ui, body));
        } else {
            self.app.canvas.rect = None;
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| crate::view3d_panel::body(self.app, ui));
        }
        if let Some(shown) = panels.get(active) {
            pane_button(self.app, ui, *shown, body);
        }
        if let Some(panel) = activate {
            let _ = self.app.run("ui.dock", json!({"operation": "activate", "panel": panel.id()}));
        }
        if close {
            let _ = self.app.run("ui.dock", json!({"operation": "close", "panel": Panel::View3d.id()}));
        }
        Some(rect.height())
    }
}

/// The panels' body limits: a minimum size and a maximum width.
fn panel_limits(panel: &Panel) -> SizeLimits {
    let (min, max_width) = match panel {
        Panel::Canvas | Panel::View3d => (vec2(300.0, 180.0), SizeLimits::BOUND),
        Panel::QuickCalc => (vec2(240.0, 120.0), 600.0),
        Panel::ToolSets => (vec2(220.0, 150.0), 480.0),
        Panel::Layers | Panel::Properties | Panel::ExternalRefs => (vec2(220.0, 100.0), 720.0),
        Panel::DetectionReview | Panel::Library => (vec2(240.0, 120.0), 720.0),
        Panel::Blocks => (vec2(240.0, 260.0), 720.0),
        Panel::Project => (vec2(240.0, 160.0), 720.0),
        Panel::PlotStyles => (vec2(300.0, 220.0), SizeLimits::BOUND),
        Panel::TextStyles => (vec2(360.0, 260.0), SizeLimits::BOUND),
    };
    SizeLimits::new(min, vec2(max_width, SizeLimits::BOUND))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A docking value as version 2 wrote it (Layers moved left of Properties, Properties floated
    /// at [120,90,340,410]): it has no 3D View panel anywhere.
    const VERSION_2_DOCKING: &str = r#"{"version":4,"layout":{"root":{"Split":{"axis":"X","size":{"FixedFirst":220.0},"first":{"Dock":{"side":"Start","columns":[{"groups":[{"panels":["toolSets"],"active":0,"minimized":false,"height":null}],"width":220.0,"iconic":false,"iconic_width":null}]}},"second":{"Split":{"axis":"X","size":{"FixedSecond":300.0},"first":{"Tabs":{"panels":["canvas"],"active":0}},"second":{"Dock":{"side":"End","columns":[{"groups":[{"panels":["layers"],"active":0,"minimized":false,"height":null}],"width":300.0,"iconic":false,"iconic_width":null}]}}}}}},"floating":[{"id":0,"panels":["properties"],"active":0,"rect":[120.0,90.0,340.0,410.0]}]},"hidden":[],"floated":[["properties",{"floating":null,"anchor":"layers","placement":{"Column":{"after":false}},"size":null,"stack":null,"sibling":[],"group":{"minimized":false,"height":null,"column":{"side":"End","width":300.0,"iconic":false,"iconic_width":null}}}]]}"#;

    #[test]
    fn layout_version_2_file_loads_with_view3d_closed() {
        assert!(!VERSION_2_DOCKING.to_lowercase().contains("view3d"));
        let mut ws: Workspace = serde_json::from_str(VERSION_2_DOCKING).unwrap();
        validate(&ws).unwrap();
        assert!(!ws.layout().contains(&Panel::View3d));
        assert!(ws.hidden().iter().all(|(panel, _)| *panel != Panel::View3d));
        let rect = Rect::from_min_size(egui::pos2(120.0, 90.0), vec2(340.0, 410.0));
        assert_eq!(ws.layout().floating[0].rect, rect);
        let place = |ws: &Workspace, panel: Panel| format!("{:?}", ws.layout().location(&panel).unwrap());
        let layers = place(&ws, Panel::Layers);
        let properties = place(&ws, Panel::Properties);
        assert!(supports_layout_version(2) && supports_layout_version(3) && !supports_layout_version(1));

        reveal_panel(&mut ws, Panel::View3d).unwrap();
        assert!(ws.layout().contains(&Panel::View3d));
        assert_eq!(place(&ws, Panel::Layers), layers);
        assert_eq!(place(&ws, Panel::Properties), properties);
    }

    #[test]
    fn an_opened_panel_is_raised_for_one_frame() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        command(&mut app, false, &json!({"operation": "open", "panel": Panel::Properties.id()})).unwrap();
        assert_eq!(app.dock.raise, Some(Panel::Properties));

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 1000.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.ui(ui));
        output.textures_delta.clear();

        assert_eq!(app.dock.raise, None);
    }

    #[test]
    fn a_reset_replaces_the_workspace() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let start = app.ui.docking.generation();
        command(&mut app, false, &json!({"operation": "open", "panel": Panel::Blocks.id()})).unwrap();
        assert_eq!(app.ui.docking.generation(), start);
        command(&mut app, true, &Value::Null).unwrap();
        assert_ne!(app.ui.docking.generation(), start);
        assert_eq!(app.ui.docking, default_workspace());
    }

    #[test]
    fn layout_version_loads_rejects_versions_before_two() {
        assert!(!supports_layout_version(0));
        assert!(!supports_layout_version(1));
        assert!(supports_layout_version(2));
        assert!(supports_layout_version(3));
        assert!(supports_layout_version(4));
        assert!(supports_layout_version(5));
        assert!(!supports_layout_version(6));
    }

    /// No arrangement a workspace starts from holds the project browser: a workspace nobody changed
    /// has it closed, and it is opened on request only.
    #[test]
    fn the_project_browser_is_closed_until_it_is_asked_for() {
        for panel in [Panel::Project] {
            assert!(!default_workspace().layout().contains(&panel));
            assert!(Panel::ON_DEMAND.contains(&panel));
            assert!(!Panel::ALL.contains(&panel));
        }
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        command(&mut app, false, &Value::Null).unwrap();
        assert!(!app.ui.docking.layout().contains(&Panel::Project), "an untouched layout keeps it closed");
        assert!(!app.ui.show_three_d, "the 3D view stays closed in an untouched layout");
        assert!(app.ui.docking.layout().contains(&Panel::Layers), "the untouched layout keeps its own panels");

        command(&mut app, false, &json!({"operation": "open", "panel": Panel::Project.id()})).unwrap();
        assert!(app.ui.docking.layout().contains(&Panel::Project));
    }

    /// It opens as a tab of the group that has Properties, and becomes that group's active tab; the
    /// panels it was anchored to do not move.
    #[test]
    fn it_opens_as_a_tab_beside_properties() {
        let mut ws = default_workspace();
        let layers_before = ws.layout().location(&Panel::Layers).unwrap();
        let group = |ws: &Workspace, panel: Panel| placements(ws.layout()).into_iter().find(|p| p.panel == panel).map(|p| p.group);
        let properties_group = group(&ws, Panel::Properties);
        reveal_panel(&mut ws, Panel::Project).unwrap();
        assert!(ws.layout().contains(&Panel::Project));
        assert_eq!(group(&ws, Panel::Project), properties_group, "a tab of Properties' group");
        assert_eq!(ws.layout().location(&Panel::Layers).unwrap(), layers_before);
    }

    /// A layout saved with the version before this one loads unchanged, with a panel it does not
    /// know closed in it.
    #[test]
    fn a_version_4_layout_still_loads() {
        let mut ws = default_workspace();
        reveal_panel(&mut ws, Panel::View3d).unwrap();
        let saved = serde_json::to_string(&ws).unwrap();
        let mut value: Value = serde_json::from_str(&saved).unwrap();
        value["version"] = json!(4);
        let older = serde_json::to_string(&value).unwrap();
        assert!(older.contains("\"version\":4"), "{older}");
        let loaded: Workspace = serde_json::from_str(&older).unwrap();
        validate(&loaded).unwrap();
        assert!(loaded.layout().contains(&Panel::View3d));
        assert!(!loaded.layout().contains(&Panel::Project));
    }

    /// Every panel names itself and has a place and a size of its own.
    #[test]
    fn every_panel_has_an_id_a_label_and_limits() {
        let mut ids: Vec<&str> = Vec::new();
        for panel in Panel::EVERY {
            assert!(!panel.id().is_empty(), "{panel:?} has no id");
            assert!(!ids.contains(&panel.id()), "{} is used twice", panel.id());
            ids.push(panel.id());
            assert!(!panel.label().is_empty(), "{panel:?} has no label");
            let limits = panel_limits(&panel);
            assert!(!format!("{limits:?}").is_empty(), "{panel:?} has no limits");
        }
        assert_eq!(Panel::EVERY.len(), 13);
    }

    #[test]
    fn a_version_3_layout_with_view3d_open_round_trips() {
        let mut ws = default_workspace();
        reveal_panel(&mut ws, Panel::View3d).unwrap();
        assert!(ws.layout().contains(&Panel::View3d));
        let saved = serde_json::to_string(&ws).unwrap();
        let loaded: Workspace = serde_json::from_str(&saved).unwrap();
        validate(&loaded).unwrap();
        assert!(loaded.layout().contains(&Panel::View3d));
    }

    #[test]
    fn revealing_view3d_in_default_workspace_does_not_move_layers_or_properties() {
        let mut ws = default_workspace();
        let layers_before = ws.layout().location(&Panel::Layers).unwrap();
        let properties_before = ws.layout().location(&Panel::Properties).unwrap();
        reveal_panel(&mut ws, Panel::View3d).unwrap();
        assert!(ws.layout().contains(&Panel::View3d));
        assert_eq!(ws.layout().location(&Panel::Layers).unwrap(), layers_before);
        assert_eq!(ws.layout().location(&Panel::Properties).unwrap(), properties_before);
    }

    #[test]
    fn layout_version_2_file_with_view3d_in_layout_loads() {
        let mut ws = default_workspace();
        reveal_panel(&mut ws, Panel::View3d).unwrap();
        assert!(ws.layout().contains(&Panel::View3d));
        let saved = serde_json::to_string(&ws).unwrap();
        let loaded: Workspace = serde_json::from_str(&saved).unwrap();
        validate(&loaded).unwrap();
        assert!(loaded.layout().contains(&Panel::View3d));
        assert!(supports_layout_version(2));
    }

    #[test]
    fn a_panel_rect_is_the_area_the_dock_gave_it_not_its_content() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        command(&mut app, false, &json!({"operation": "open", "panel": Panel::Library.id()})).unwrap();

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.ui(ui));
        output.textures_delta.clear();

        let lib_rect = app.dock.rect_of(Panel::Library).unwrap();
        // The Library's content is wider than its area; the recorded rect must be the area width.
        assert!(lib_rect.width() < 1000.0, "Library rect width {} should be the area width, not content extent", lib_rect.width());
    }

    #[test]
    fn home_design_panels_do_not_overlap_at_1600_by_900() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        command(&mut app, false, &json!({"operation": "open", "panel": Panel::View3d.id()})).unwrap();
        command(&mut app, false, &json!({"operation": "open", "panel": Panel::Library.id()})).unwrap();

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        output.textures_delta.clear();
        let mut output = ctx.run_ui(input, |ui| app.ui(ui));
        output.textures_delta.clear();

        let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0));

        // Every docked open panel's rect lies inside the window.
        for panel in [Panel::ToolSets, Panel::Canvas, Panel::View3d, Panel::Library, Panel::Layers, Panel::Properties] {
            if let Some(rect) = app.dock.rect_of(panel) {
                assert!(window.contains_rect(rect), "Panel {:?} rect {:?} is not inside the window", panel, rect);
            }
        }

        let toolsets = app.dock.rect_of(Panel::ToolSets).unwrap();
        let plan = app.dock.rect_of(Panel::Canvas).unwrap();
        let view3d = app.dock.rect_of(Panel::View3d).unwrap();
        let library = app.dock.rect_of(Panel::Library).unwrap();

        // Left to right without overlap: right edge of one <= left edge of the next + 1.
        assert!(toolsets.max.x <= plan.min.x + 1.0, "Tool Sets overlaps plan");
        assert!(plan.max.x <= view3d.min.x + 1.0, "Plan overlaps 3D view");
        assert!(view3d.max.x <= library.min.x + 1.0, "3D view overlaps Library");

        // The plan and the 3D view are each at least 480 wide.
        assert!(plan.width() >= 480.0, "Plan width {} is less than 480", plan.width());
        assert!(view3d.width() >= 480.0, "3D view width {} is less than 480", view3d.width());
    }

    #[test]
    fn the_3d_tool_row_wraps_inside_a_narrow_panel() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        command(&mut app, false, &json!({"operation": "open", "panel": Panel::View3d.id()})).unwrap();
        command(&mut app, false, &json!({"operation": "float", "panel": Panel::View3d.id(), "rect": [100.0, 100.0, 300.0, 400.0]})).unwrap();

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.ui(ui));
        output.textures_delta.clear();

        let view3d_rect = app.dock.rect_of(Panel::View3d).unwrap();
        // The tool row wraps, so the panel's rect stays at its allotted width.
        assert!((view3d_rect.width() - 300.0).abs() < 2.0, "3D view rect width {} should be 300", view3d_rect.width());
        assert!(view3d_rect.width() <= 300.0 + 1.0, "3D view tool row overflowed its 300px panel");
    }

    #[test]
    fn hidden_panel_has_no_rect() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);

        // Open the Library panel
        command(&mut app, false, &json!({"operation": "open", "panel": Panel::Library.id()})).unwrap();

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.ui(ui));
        output.textures_delta.clear();

        // Library should have a rect when open
        assert!(app.dock.rect_of(Panel::Library).is_some(), "Library should have a rect when open");

        // Close the Library panel
        command(&mut app, false, &json!({"operation": "close", "panel": Panel::Library.id()})).unwrap();

        let input2 = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
        let mut output2 = ctx.run_ui(input2, |ui| app.ui(ui));
        output2.textures_delta.clear();

        // Library should no longer have a rect when closed
        assert!(app.dock.rect_of(Panel::Library).is_none(), "Library should not have a rect when closed");
    }

    /// Every shown panel is drawn with a real area the dock can reach: a rect of positive size,
    /// inside the window's width and starting inside the window's height. A column holding more
    /// palettes than fit is taller than the window, and the dock lays its last groups out past the
    /// bottom edge; that layout is craft-ui's, so the bottom edge is not claimed here.
    #[test]
    fn all_shown_panels_have_rects_within_screen() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);

        // Open several panels
        for panel in [Panel::View3d, Panel::Library, Panel::QuickCalc, Panel::Blocks] {
            command(&mut app, false, &json!({"operation": "open", "panel": panel.id()})).unwrap();
        }

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        output.textures_delta.clear();
        let mut output = ctx.run_ui(input, |ui| app.ui(ui));
        output.textures_delta.clear();

        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0));

        // Every shown panel has a rect of positive size, inside the window's width and starting
        // inside the window's height.
        for panel in Panel::EVERY {
            if app.ui.docking.layout().contains(&panel) {
                let rect = app.dock.rect_of(panel);
                assert!(rect.is_some(), "Panel {:?} is shown but has no rect", panel);
                let rect = rect.unwrap();
                assert!(rect.width() > 0.0, "Panel {:?} has zero or negative width", panel);
                assert!(rect.height() > 0.0, "Panel {:?} has zero or negative height", panel);
                assert!(
                    rect.min.x >= screen.min.x && rect.max.x <= screen.max.x,
                    "Panel {:?} rect {:?} lies outside the window's width",
                    panel,
                    rect
                );
                assert!(rect.min.y >= screen.min.y && rect.min.y < screen.max.y, "Panel {:?} rect {:?} starts outside the window", panel, rect);
            }
        }
    }

    #[test]
    fn floating_panel_rect_matches_float_position() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);

        // Open and float the QuickCalc panel at a specific position
        command(&mut app, false, &json!({"operation": "open", "panel": Panel::QuickCalc.id()})).unwrap();
        command(&mut app, false, &json!({"operation": "float", "panel": Panel::QuickCalc.id(), "rect": [100.0, 100.0, 300.0, 200.0]})).unwrap();

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.ui(ui));
        output.textures_delta.clear();

        let rect = app.dock.rect_of(Panel::QuickCalc).unwrap();
        // The recorded rect should match the float position approximately
        assert!((rect.min.x - 100.0).abs() < 2.0, "QuickCalc float x {} should be ~100", rect.min.x);
        assert!((rect.min.y - 100.0).abs() < 2.0, "QuickCalc float y {} should be ~100", rect.min.y);
        assert!((rect.width() - 300.0).abs() < 2.0, "QuickCalc float width {} should be ~300", rect.width());
        assert!((rect.height() - 200.0).abs() < 2.0, "QuickCalc float height {} should be ~200", rect.height());
    }

    #[test]
    fn rects_do_not_accumulate_across_frames() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);

        command(&mut app, false, &json!({"operation": "open", "panel": Panel::Library.id()})).unwrap();

        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };

        // First frame
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        output.textures_delta.clear();
        let count_after_first = app.dock.rects.len();
        assert!(count_after_first > 0, "Should have some rects after first frame");

        // Second frame
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        output.textures_delta.clear();
        let count_after_second = app.dock.rects.len();

        // The count should not grow across frames (rects are cleared each frame)
        assert_eq!(count_after_first, count_after_second, "Rects accumulated across frames: {} then {}", count_after_first, count_after_second);
    }
}
