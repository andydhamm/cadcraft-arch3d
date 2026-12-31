//! The workspace file's content: the pure read and write of [`UiState`] as JSON.
//!
//! The native app adds file I/O and timing around these two functions
//! (`apps/cadcraft/src/workspace.rs`); the UI script driver uses them to restart the app from
//! its saved workspace. Drawing data and transient dialogs never enter the file.

use serde_json::{Value, json};

use crate::UiState;
use crate::workspaces::{Arrangement, WorkspaceKind};

/// The workspace file's JSON, `{"version": 1, "workspace": {..}}`, for `ui`; an error when
/// the state is outside the saved limits (a dock layout that does not validate, an unknown
/// tool set tab, too many collapsed groups, more than 12 history lines).
pub fn to_file_value(ui: &UiState) -> Result<Value, String> {
    crate::docking::validate(&ui.docking)?;
    if !crate::workspaces::valid_toolset_tab(&ui.toolset_tab) {
        return Err("toolsetTab must be Architecture, Drafting or Modeling".into());
    }
    if let Some(saved) = &ui.inactive {
        crate::docking::validate(&saved.docking)?;
        if !crate::workspaces::valid_toolset_tab(&saved.toolset_tab) {
            return Err("the other workspace's toolsetTab is invalid".into());
        }
        if saved.history_lines > 12 {
            return Err("the other workspace's historyLines exceeds the limit".into());
        }
    }
    if ui.collapsed_groups.len() > 64 || ui.collapsed_groups.iter().any(|name| name.len() > 256) {
        return Err("collapsedGroups exceeds the workspace size limit".into());
    }
    if ui.hidden_tools.len() > 1024 || ui.hidden_tools.iter().any(|tool| tool.len() > 256) {
        return Err("hiddenTools exceeds the workspace size limit".into());
    }
    if ui.history_lines > 12 {
        return Err("historyLines must be between 0 and 12".into());
    }
    let mut file = json!({"version": 1, "workspace": {
        "workspace": ui.workspace.name(),
        "docking": ui.docking,
        "dockingVersion": crate::docking::LAYOUT_VERSION,
        "showToolsets": ui.show_toolsets,
        "showPalettes": ui.show_palettes,
        "showToolbar": ui.show_toolbar,
        "showFileTabs": ui.show_file_tabs,
        "showEditBar": ui.show_edit_bar,
        "showStatusBar": ui.show_status_bar,
        "showCommandLine": ui.show_command_line,
        "showViewcube": ui.show_viewcube,
        "showLayerList": ui.show_layer_list,
        "toolsetTab": ui.toolset_tab,
        "collapsedGroups": ui.collapsed_groups,
        "propertiesAll": ui.properties_all,
        "inWindowMenu": ui.in_window_menu,
        "historyLines": ui.history_lines,
        "cmdlineWidth": ui.cmdline_width,
        "systemTitleBar": ui.system_title_bar,
    }});
    if let (Some(saved), Some(fields)) = (&ui.inactive, file.get_mut("workspace").and_then(Value::as_object_mut)) {
        fields.insert("inactiveWorkspace".into(), saved.to_json());
    }
    if let (false, Some(fields)) = (ui.hidden_tools.is_empty(), file.get_mut("workspace").and_then(Value::as_object_mut)) {
        fields.insert("hiddenTools".into(), json!(ui.hidden_tools));
    }
    Ok(file)
}

/// The [`UiState`] a parsed workspace file describes. A layout from before the current dock
/// shape (saved without `dockingVersion`, or an invalid one) gives way to the default; a dialog
/// or the start tab in an old or hand-edited file is dropped.
pub fn from_file_value(value: &Value) -> Result<UiState, String> {
    if value.get("version").and_then(Value::as_u64) != Some(1) {
        return Err("unsupported workspace version".into());
    }
    let workspace = value.get("workspace").filter(|value| value.is_object()).ok_or("missing workspace object")?;
    // Dock schemas can evolve independently of the other saved workspace preferences.
    // Recover only this optional field; runtime UiState deserialization remains strict.
    let mut fields = workspace.clone();
    let (docking, version, active, inactive) = match fields.as_object_mut() {
        Some(fields) => (fields.remove("docking"), fields.remove("dockingVersion"), fields.remove("workspace"), fields.remove("inactiveWorkspace")),
        None => (None, None, None, None),
    };
    if let Some(version) = &version {
        if version.as_u64().is_none() {
            return Err("dockingVersion must be an integer".into());
        }
    }
    let current = match version {
        Some(version) => version.as_u64().is_some_and(crate::docking::supports_layout_version),
        None => false, // No version means old layout, give way to default
    };
    let mut ui: UiState = serde_json::from_value(fields).map_err(|error| format!("invalid workspace: {error}"))?;
    if let Some(docking) = docking.filter(|_| current)
        && let Ok(docking) = serde_json::from_value::<crate::docking::Workspace>(docking)
        && crate::docking::validate(&docking).is_ok()
    {
        ui.docking = docking;
    }
    ui.dialog = None;
    ui.start_tab = false;
    to_file_value(&ui)?;
    match active {
        Some(name) => {
            ui.workspace = name.as_str().and_then(WorkspaceKind::from_name).ok_or("unknown workspace")?;
            ui.inactive = inactive.and_then(|saved| Arrangement::from_json(&saved, ui.workspace.other()));
        }
        // Saved before workspaces: the arrangement is Drafting's, and the app starts in Home Design this once (the file
        // written next has the field).
        None => {
            let drafting = Arrangement::of(&ui);
            crate::workspaces::enter_home_design(&mut ui, Some(drafting));
        }
    }
    crate::docking::three_d_from_layout(&mut ui);
    to_file_value(&ui)?;
    Ok(ui)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_file_round_trips_a_ui_state() {
        let mut ui = UiState::default();
        ui.show_palettes = false;
        ui.toolset_tab = "Modeling".into();
        ui.collapsed_groups = vec!["Solid".into()];
        ui.history_lines = 5;
        ui.dialog = Some("layers".into());
        let value = to_file_value(&ui).expect("a default-based state saves");
        let back = from_file_value(&value).expect("the saved file loads");
        assert_eq!(to_file_value(&back).ok(), Some(value));
        assert!(back.dialog.is_none() && !back.show_palettes);
    }

    fn app_from(ui: UiState) -> crate::CadApp {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        app.ui = ui;
        app
    }

    #[test]
    fn a_saved_layout_with_the_3d_view_reopens_with_it() {
        let mut ui = UiState::default();
        crate::workspaces::enter_home_design(&mut ui, Some(Arrangement::default_for(WorkspaceKind::Drafting)));
        let value = to_file_value(&ui).expect("Home Design saves");
        let back = from_file_value(&value).expect("the saved file loads");
        assert!(back.show_three_d);
        assert!(back.docking.layout().contains(&crate::docking::Panel::View3d));
        let mut app = app_from(back);
        crate::docking::sync_now(&mut app).expect("the loaded layout syncs");
        assert!(app.ui.docking.layout().contains(&crate::docking::Panel::View3d));
    }

    #[test]
    fn a_saved_layout_without_the_3d_view_reopens_without_it() {
        let mut ui = UiState::default();
        ui.workspace = WorkspaceKind::Drafting;
        ui.docking = crate::workspaces::default_docking(WorkspaceKind::Drafting);
        ui.show_three_d = true; // a stale switch must not outvote the layout
        let value = to_file_value(&ui).expect("Drafting saves");
        let back = from_file_value(&value).expect("the saved file loads");
        assert!(!back.show_three_d);
        assert!(!back.docking.layout().contains(&crate::docking::Panel::View3d));
        let mut app = app_from(back);
        crate::docking::sync_now(&mut app).expect("the loaded layout syncs");
        assert!(!app.ui.docking.layout().contains(&crate::docking::Panel::View3d));
    }

    #[test]
    fn workspace_file_rejects_an_unsupported_version() {
        assert!(from_file_value(&json!({"version": 2, "workspace": {}})).is_err());
        assert!(from_file_value(&json!({"version": 1})).is_err());
    }

    #[test]
    fn workspace_file_rejects_non_object_workspace() {
        // Hostile input: workspace is not an object
        let err = from_file_value(&json!({"version": 1, "workspace": "not an object"})).unwrap_err();
        assert!(err.contains("missing workspace object"), "Expected error about missing workspace object, got: {err}");

        let err = from_file_value(&json!({"version": 1, "workspace": []})).unwrap_err();
        assert!(err.contains("missing workspace object"), "Expected error about missing workspace object, got: {err}");
    }

    #[test]
    fn workspace_file_handles_invalid_docking_version_gracefully() {
        // Hostile input: dockingVersion is a string instead of integer
        let mut ui = UiState::default();
        ui.show_palettes = false;
        let mut file = to_file_value(&ui).unwrap();
        file["workspace"]["dockingVersion"] = json!("not an integer");

        let err = from_file_value(&file).unwrap_err();
        assert!(err.contains("dockingVersion must be an integer"), "Expected error about dockingVersion type, got: {err}");
    }

    #[test]
    fn workspace_file_round_trips_inactive_workspace() {
        // Round trip: Ensure inactive workspace data survives serialization
        let mut ui = UiState::default();
        ui.workspace = WorkspaceKind::HomeDesign;

        // Create a distinct inactive arrangement
        let mut inactive = Arrangement::default_for(WorkspaceKind::Drafting);
        inactive.toolset_tab = "Modeling".into();
        inactive.history_lines = 5;

        ui.inactive = Some(inactive.clone());

        let value = to_file_value(&ui).expect("a state with inactive workspace saves");
        let back = from_file_value(&value).expect("the saved file loads");

        assert_eq!(back.workspace, WorkspaceKind::HomeDesign);
        assert!(back.inactive.is_some(), "Inactive workspace should be present");

        let back_inactive = back.inactive.unwrap();
        assert_eq!(back_inactive.toolset_tab, "Modeling");
        assert_eq!(back_inactive.history_lines, 5);
    }

    // The layout is the record of the 3D view (spec): the switch is never stored, so after a
    // restart `show_three_d` must be re-derived from the saved layout, regardless of what a
    // stale switch was. Home Design's saved layout carries the 3D view, so the switch comes back.

    #[test]
    fn a_home_design_round_trip_forces_the_3d_switch_on_from_the_layout() {
        let mut ui = UiState::default();
        crate::workspaces::enter_home_design(&mut ui, Some(Arrangement::default_for(WorkspaceKind::Drafting)));
        // A stale switch: the saved layout keeps the 3D view but its switch is off.
        ui.show_three_d = false;
        let value = to_file_value(&ui).expect("an inconsistent Home Design state saves");
        let back = from_file_value(&value).expect("the saved file loads");
        assert!(back.docking.layout().contains(&crate::docking::Panel::View3d), "the saved layout keeps the 3D view");
        assert!(back.show_three_d, "the switch must be derived from the saved layout");
        let mut app = app_from(back);
        crate::docking::sync_now(&mut app).expect("the loaded layout syncs");
        assert!(app.ui.docking.layout().contains(&crate::docking::Panel::View3d), "the 3D view survives the restart");
        assert!(app.ui.show_three_d, "the 3D switch survives the restart");
    }

    #[test]
    fn an_inactive_workspace_layout_does_not_set_the_active_3d_switch() {
        // Active is Drafting (no 3D view); the other workspace, parked in `inactive`, is Home
        // Design (which carries the 3D view). The switch must follow the ACTIVE layout only.
        let mut ui = UiState::default();
        ui.workspace = WorkspaceKind::Drafting;
        ui.docking = crate::workspaces::default_docking(WorkspaceKind::Drafting);
        ui.inactive = Some(Arrangement::default_for(WorkspaceKind::HomeDesign));
        ui.show_three_d = true; // stale; must not be lifted by the other workspace's layout
        assert!(!ui.docking.layout().contains(&crate::docking::Panel::View3d), "Drafting's active layout has no 3D view");
        let value = to_file_value(&ui).expect("a two-workspace state saves");
        let back = from_file_value(&value).expect("the two-workspace file loads");
        assert!(
            back.inactive.as_ref().is_some_and(|a| a.docking.layout().contains(&crate::docking::Panel::View3d)),
            "the inactive (Home Design) layout keeps the 3D view"
        );
        assert!(!back.docking.layout().contains(&crate::docking::Panel::View3d), "the active layout has no 3D view");
        assert!(!back.show_three_d, "the 3D switch follows the active layout, not the inactive one");
    }

    #[test]
    fn a_file_with_a_broken_docking_leaves_the_3d_switch_off() {
        // Hostile input: a `docking` value that does not describe a layout is discarded, so the
        // loaded state falls back to the default layout, which has no 3D view. The switch must
        // follow that (off) and no panic may occur.
        let value = json!({"version": 1, "workspace": {
            "docking": 42,
            "workspace": "Drafting"
        }});
        let back = from_file_value(&value).expect("a file with a broken docking loads");
        assert!(!back.docking.layout().contains(&crate::docking::Panel::View3d), "the fallback layout has no 3D view");
        assert!(!back.show_three_d, "the 3D switch follows the (View3d-less) fallback layout");
    }

    #[test]
    fn workspace_file_falls_back_on_old_version_without_workspace_field() {
        // Migration: A v1 file without a "workspace" field (pre-workspace) should default to Drafting
        // and start in Home Design.
        let mut ui = UiState::default();
        ui.show_palettes = false;

        // Manually construct a JSON that looks like an old file (no "workspace" key in the object)
        let mut file = json!({"version": 1, "workspace": {
            "showToolsets": true,
            "showPalettes": false,
            "toolsetTab": "Drafting"
        }});

        let back = from_file_value(&file).expect("old format loads");

        // The app should start in Home Design (active workspace)
        assert_eq!(back.workspace, WorkspaceKind::HomeDesign);
        // The old arrangement should be stored as inactive (Drafting)
        assert!(back.inactive.is_some());
        let inactive = back.inactive.unwrap();
        assert_eq!(inactive.toolset_tab, "Drafting");
    }

    #[test]
    fn workspace_file_rejects_too_many_history_lines() {
        let mut ui = UiState::default();
        ui.history_lines = 13;
        let err = to_file_value(&ui).unwrap_err();
        assert!(err.contains("historyLines"), "Expected error about historyLines, got: {err}");
    }

    #[test]
    fn workspace_file_rejects_invalid_inactive_workspace_tab() {
        let mut ui = UiState::default();
        ui.workspace = WorkspaceKind::HomeDesign;
        let mut inactive = Arrangement::default_for(WorkspaceKind::Drafting);
        inactive.toolset_tab = "InvalidTab".into();
        ui.inactive = Some(inactive);

        let err = to_file_value(&ui).unwrap_err();
        assert!(err.contains("toolsetTab"), "Expected error about toolsetTab in inactive workspace, got: {err}");
    }

    /// Tools taken out of the Tool Sets palette stay out after a restart; a file that hides none has no field for it.
    #[test]
    fn workspace_file_keeps_the_hidden_tools() {
        let mut ui = UiState::default();
        assert!(to_file_value(&ui).expect("saves")["workspace"].get("hiddenTools").is_none());
        ui.hidden_tools = vec!["line".into(), "wall".into()];
        let back = from_file_value(&to_file_value(&ui).expect("saves")).expect("loads");
        assert_eq!(back.hidden_tools, ["line", "wall"]);
        ui.hidden_tools = vec!["x".repeat(300)];
        assert!(to_file_value(&ui).is_err(), "a name past the limit");
    }

    #[test]
    fn workspace_file_handles_empty_collapsed_groups() {
        let mut ui = UiState::default();
        ui.collapsed_groups = Vec::new();
        let value = to_file_value(&ui).expect("empty collapsed groups saves");
        let back = from_file_value(&value).expect("empty collapsed groups loads");
        assert!(back.collapsed_groups.is_empty());
    }

    #[test]
    fn workspace_file_rejects_inactive_history_lines_too_high() {
        let mut ui = UiState::default();
        ui.workspace = WorkspaceKind::HomeDesign;
        let mut inactive = Arrangement::default_for(WorkspaceKind::Drafting);
        inactive.history_lines = 13;
        ui.inactive = Some(inactive);

        let err = to_file_value(&ui).unwrap_err();
        assert!(err.contains("historyLines"), "Expected error about historyLines in inactive workspace, got: {err}");
    }

    #[test]
    fn workspace_file_rejects_inactive_invalid_docking() {
        let mut ui = UiState::default();
        ui.workspace = WorkspaceKind::HomeDesign;
        let mut inactive = Arrangement::default_for(WorkspaceKind::Drafting);
        ui.inactive = Some(inactive.clone());
        to_file_value(&ui).expect("a valid inactive arrangement saves");

        // A parked layout with no document view must not be written out.
        inactive.docking = crate::docking::Workspace::new(craft_behavior::dock::Layout::new(None, Vec::new()));
        ui.inactive = Some(inactive);
        let err = to_file_value(&ui).unwrap_err();
        assert!(err.contains("document view"), "{err}");
    }

    /// A hand-edited or older `inactiveWorkspace` is read but not trusted: its tab, history length
    /// and layout give way to the other workspace's default, and the state loads saveable.
    #[test]
    fn workspace_file_drops_an_inactive_arrangement_outside_the_saved_limits() {
        let mut ui = UiState::default();
        crate::workspaces::enter_home_design(&mut ui, Some(Arrangement::default_for(WorkspaceKind::Drafting)));
        let mut file = to_file_value(&ui).expect("Home Design saves");
        let parked = serde_json::to_value(ui.inactive.as_ref().expect("the Drafting arrangement is kept")).expect("it serializes");
        file["workspace"]["inactiveWorkspace"] = json!({
            "docking": parked["docking"],
            "dockingVersion": 1,
            "toolsetTab": "Ribbon",
            "historyLines": 40,
        });
        let back = from_file_value(&file).expect("the file loads");
        assert_eq!(back.workspace, WorkspaceKind::HomeDesign);
        let inactive = back.inactive.as_ref().expect("a Drafting arrangement is kept").clone();
        assert!(crate::workspaces::valid_arrangement(&inactive), "{inactive:?}");
        assert_eq!(inactive.toolset_tab, "Drafting");
        assert_eq!(inactive.history_lines, 3);
        assert!(to_file_value(&back).is_ok(), "the loaded state can be saved again");
    }

    #[test]
    fn workspace_file_preserves_inactive_workspace_on_round_trip() {
        let mut ui = UiState::default();
        ui.workspace = WorkspaceKind::HomeDesign;
        let mut inactive = Arrangement::default_for(WorkspaceKind::Drafting);
        inactive.toolset_tab = "Modeling".into();
        inactive.history_lines = 5;
        ui.inactive = Some(inactive);

        let value = to_file_value(&ui).expect("saves");
        let back = from_file_value(&value).expect("loads");

        assert_eq!(back.workspace, WorkspaceKind::HomeDesign);
        let back_inactive = back.inactive.expect("inactive present");
        assert_eq!(back_inactive.toolset_tab, "Modeling");
        assert_eq!(back_inactive.history_lines, 5);
    }
}
