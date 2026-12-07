//! The workspace file's content: the pure read and write of [`UiState`] as JSON.
//!
//! The native app adds file I/O and timing around these two functions
//! (`apps/cadcraft/src/workspace.rs`); the UI script driver uses them to restart the app from
//! its saved workspace. Drawing data and transient dialogs never enter the file.

use serde_json::{Value, json};

use crate::UiState;

/// The workspace file's JSON, `{"version": 1, "workspace": {..}}`, for `ui`; an error when
/// the state is outside the saved limits (a dock layout that does not validate, an unknown
/// tool set tab, too many collapsed groups, more than 12 history lines).
pub fn to_file_value(ui: &UiState) -> Result<Value, String> {
    crate::docking::validate(&ui.docking)?;
    if !matches!(ui.toolset_tab.as_str(), "Drafting" | "Modeling") {
        return Err("toolsetTab must be Drafting or Modeling".into());
    }
    if ui.collapsed_groups.len() > 64 || ui.collapsed_groups.iter().any(|name| name.len() > 256) {
        return Err("collapsedGroups exceeds the workspace size limit".into());
    }
    if ui.history_lines > 12 {
        return Err("historyLines must be between 0 and 12".into());
    }
    Ok(json!({"version": 1, "workspace": {
        "docking": ui.docking,
        "dockingVersion": crate::docking::LAYOUT_VERSION,
        "showToolsets": ui.show_toolsets,
        "showPalettes": ui.show_palettes,
        "showToolbar": ui.show_toolbar,
        "showFileTabs": ui.show_file_tabs,
        "showStatusBar": ui.show_status_bar,
        "showCommandLine": ui.show_command_line,
        "showViewcube": ui.show_viewcube,
        "showLayerList": ui.show_layer_list,
        "toolsetTab": ui.toolset_tab,
        "collapsedGroups": ui.collapsed_groups,
        "propertiesAll": ui.properties_all,
        "inWindowMenu": ui.in_window_menu,
        "historyLines": ui.history_lines,
        "systemTitleBar": ui.system_title_bar,
    }}))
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
    let (docking, version) = match fields.as_object_mut() {
        Some(fields) => (fields.remove("docking"), fields.remove("dockingVersion")),
        None => (None, None),
    };
    let current = version.and_then(|version| version.as_u64()).is_some_and(|version| version >= u64::from(crate::docking::LAYOUT_VERSION));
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

    #[test]
    fn workspace_file_rejects_an_unsupported_version() {
        assert!(from_file_value(&json!({"version": 2, "workspace": {}})).is_err());
        assert!(from_file_value(&json!({"version": 1})).is_err());
    }
}
