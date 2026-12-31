//! What is done with a selected wall.

use serde_json::json;

use super::{Action, Does, Subject};
use crate::icons::Icon;

pub(super) const ROWS: &[Action] = &[Action {
    id: "walls.gable",
    label: "Gable End",
    tip: "Whether this wall ends in a gable",
    icon: Icon::ArchRoof,
    kinds: &["wall"],
    several: false,
    command: "wall.gable",
    does: gable,
}];

/// Turn this wall's gable end on or off; the row is ticked while it is on.
fn gable(subject: &Subject) -> Does {
    let Some(id) = subject.one() else { return Does::No("Gable End works on one wall at a time") };
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let on = model
        .walls
        .iter()
        .find(|w| cadcraft_doc::arch::wall_label(w.id) == id)
        .is_some_and(|w| matches!(w.roof_directive, cadcraft_doc::arch::RoofDirective::Gable));
    Does::Run { command: "wall.gable", params: json!({ "id": id, "gable": !on }), checked: Some(on) }
}
