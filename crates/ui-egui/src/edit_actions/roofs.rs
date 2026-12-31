//! What is done with a selected roof or dormer: gutters on the roof, a dormer or skylight
//! from it, and editing or deleting a dormer that is selected.

use serde_json::json;

use super::{Action, Does, Subject};
use crate::icons::Icon;

pub(super) const ROWS: &[Action] = &[
    Action {
        id: "roofs.gutters",
        label: "Gutters",
        tip: "Gutters along the roof's eaves, meeting on the mitre at outside corners",
        icon: Icon::ArchGutter,
        kinds: &["roof"],
        several: false,
        command: "roof.edit",
        does: gutters,
    },
    Action {
        id: "roofs.dormer",
        label: "Dormer",
        tip: "Put a dormer in the roof's slope",
        icon: Icon::ArchDormer,
        kinds: &["roof"],
        several: false,
        command: "dormer",
        does: add_dormer,
    },
    Action {
        id: "roofs.skylight",
        label: "Skylight",
        tip: "Put a skylight in the roof's slope",
        icon: Icon::ArchSkylight,
        kinds: &["roof"],
        several: false,
        command: "skylight",
        does: add_skylight,
    },
    Action {
        id: "roofs.dormerEdit",
        label: "Edit Dormer",
        tip: "Change the dormer's kind and sizes",
        icon: Icon::ArchDormer,
        kinds: &["dormer"],
        several: false,
        command: "dormer.edit",
        does: edit_dormer,
    },
    Action {
        id: "roofs.dormerDelete",
        label: "Delete Dormer",
        tip: "Take the dormer out of the roof",
        icon: Icon::ArchDormer,
        kinds: &["dormer"],
        several: false,
        command: "dormer.delete",
        does: delete_dormer,
    },
];

/// Turn this roof's gutters on or off; the row is ticked while they are on.
fn gutters(subject: &Subject) -> Does {
    let Some(id) = subject.one() else { return Does::No("Gutters work on one roof at a time") };
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let on = model.roofs.iter().find(|r| cadcraft_doc::arch::roof_label(r.id) == id).is_some_and(|r| r.trim.gutters);
    Does::Run { command: "roof.edit", params: json!({ "id": id, "gutters": !on }), checked: Some(on) }
}

/// Start the dormer tool; it asks where in the slope.
fn add_dormer(_subject: &Subject) -> Does {
    Does::Start("dormer")
}

/// Start the skylight tool; it asks where in the slope.
fn add_skylight(_subject: &Subject) -> Does {
    Does::Start("skylight")
}

/// Edit the selected dormer; `dormer.edit` acts on the selection.
fn edit_dormer(subject: &Subject) -> Does {
    match subject.one() {
        Some(id) => Does::Run { command: "dormer.edit", params: json!({ "id": id }), checked: None },
        None => Does::No("Select one dormer"),
    }
}

/// Delete the selected dormer.
fn delete_dormer(subject: &Subject) -> Does {
    match subject.one() {
        Some(id) => Does::Run { command: "dormer.delete", params: json!({ "id": id }), checked: None },
        None => Does::No("Select one dormer"),
    }
}
