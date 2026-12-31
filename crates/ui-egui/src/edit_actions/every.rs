//! What every selected arch object has in common.

use serde_json::json;

use super::{Action, Does, Subject, edit, ALL};
use crate::icons::Icon;

pub(super) const ROWS: &[Action] = &[
    Action { id: "all.settings", label: "Settings", tip: "Open the Properties of the selection", icon: Icon::Properties, kinds: ALL, several: true, command: "ui.dock", does: settings },
    Action { id: "all.copy", label: "Copy", tip: "Copy the selected objects", icon: Icon::Copy, kinds: ALL, several: true, command: "copy", does: copy },
    Action { id: "all.move", label: "Move", tip: "Move the selected objects", icon: Icon::Move, kinds: ALL, several: true, command: "move", does: start("move") },
    Action { id: "all.delete", label: "Delete", tip: "Delete the selected objects", icon: Icon::Erase, kinds: ALL, several: true, command: "erase.selection", does: delete },
    Action { id: "all.default", label: "Set as Default", tip: "Save what is selected as the drawing's default of its kind", icon: Icon::MakeCurrent, kinds: &["cabinet", "furnishing", "door", "window"], several: false, command: "arch.default", does: default },
    Action { id: "all.rotate", label: "Rotate", tip: "Turn the furnishing", icon: Icon::Rotate, kinds: &["furnishing"], several: false, command: "rotate", does: start("rotate") },
    Action { id: "all.replace", label: "Replace from Library", tip: "Replace the furnishing with another item from the library", icon: Icon::Import, kinds: &["furnishing"], several: false, command: "library.place", does: start("library.place") },
];

fn settings(_subject: &Subject) -> Does {
    Does::Run { command: "ui.dock", params: json!({ "operation": "open", "panel": "properties" }), checked: None }
}

fn copy(subject: &Subject) -> Does {
    Does::Start("copy")
    .let_ignore(subject)
}

fn delete(subject: &Subject) -> Does {
    if subject.ids.len() > 1 {
        return Does::Start("erase");
    }
    Does::Run { command: "erase.selection", params: json!({}), checked: None }
}

fn default(subject: &Subject) -> Does {
    edit(subject, "arch.default", json!({}))
}

/// A row that only starts a tool.
fn start(command: &'static str) -> fn(&Subject) -> Does {
    |_| Does::Start(command)
}
//! What every selected arch object has in common.

use serde_json::json;

use super::{Action, Does, Subject, edit, ALL};
use crate::icons::Icon;

pub(super) const ROWS: &[Action] = &[
    Action { id: "all.settings", label: "Settings", tip: "Open the Properties of the selection", icon: Icon::Properties, kinds: ALL, several: true, command: "ui.dock", does: settings },
    Action { id: "all.copy", label: "Copy", tip: "Copy the selected objects", icon: Icon::Copy, kinds: ALL, several: true, command: "copy", does: start("copy") },
    Action { id: "all.move", label: "Move", tip: "Move the selected objects", icon: Icon::Move, kinds: ALL, several: true, command: "move", does: start("move") },
    Action { id: "all.delete", label: "Delete", tip: "Delete the selected objects", icon: Icon::Erase, kinds: ALL, several: true, command: "erase.selection", does: delete },
    Action { id: "all.default", label: "Set as Default", tip: "Save what is selected as the drawing's default of its kind", icon: Icon::MakeCurrent, kinds: &["cabinet", "furnishing", "door", "window"], several: false, command: "arch.default", does: default },
    Action { id: "all.rotate", label: "Rotate", tip: "Turn the furnishing", icon: Icon::Rotate, kinds: &["furnishing"], several: false, command: "rotate", does: start("rotate") },
    Action { id: "all.replace", label: "Replace from Library", tip: "Replace the furnishing with another item from the library", icon: Icon::Import, kinds: &["furnishing"], several: false, command: "library.place", does: start("library.place") },
];

/// Open the Properties of the selection.
fn settings(_subject: &Subject) -> Does {
    Does::Run { command: "ui.dock", params: json!({ "operation": "open", "panel": "properties" }), checked: None }
}

/// Delete takes the selection away with it, whatever makes it.
fn delete(subject: &Subject) -> Does {
    if subject.ids.len() > 1 {
        return Does::Start("erase");
    }
    Does::Run { command: "erase.selection", params: json!({}), checked: None }
}

/// Save the one selected object as the drawing's default of its kind.
fn default(subject: &Subject) -> Does {
    edit(subject, "arch.default", json!({}))
}

/// A row that only starts a tool.
fn start(command: &'static str) -> fn(&Subject) -> Does {
    |_| Does::Start(command)
}
