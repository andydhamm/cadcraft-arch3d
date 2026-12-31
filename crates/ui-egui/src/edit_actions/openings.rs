//! What is done with a selected door or window.

use cadcraft_doc::arch::opening_type::DoorOperation;
use serde_json::{Value, json};

use super::{Action, Does, Subject};
use crate::icons::Icon;

pub(super) const ROWS: &[Action] = &[Action {
    id: "openings.hardware",
    label: "Hardware",
    tip: "The hardware this door is fitted with",
    icon: Icon::Gear,
    kinds: &["door"],
    several: false,
    command: "opening.edit",
    does: hardware,
}];

/// The sets a door can be fitted with: (label, the `hardware` value that fits it).
const SETS: &[(&str, Option<&str>)] = &[
    ("No Hardware", None),
    ("Passage knob set", Some("hardware:door-passage-knob")),
    ("Privacy knob set", Some("hardware:door-privacy-knob")),
    ("Entry knob set", Some("hardware:door-entry-knob")),
    ("Passage lever set", Some("hardware:door-passage-lever")),
    ("Privacy lever set", Some("hardware:door-privacy-lever")),
    ("Entry lever set", Some("hardware:door-entry-lever")),
    ("Handleset", Some("hardware:door-entry-handleset")),
    ("Deadbolt", Some("hardware:door-deadbolt")),
];

/// Whether this door is a door whose leaves swing: hardware only makes sense on one.
fn swings(subject: &Subject) -> bool {
    let Some(id) = subject.one() else { return false };
    subject.model().is_some_and(|model| {
        model.openings.iter().any(|o| {
            cadcraft_doc::arch::opening_label(o.id) == id
                && matches!(o.kind, cadcraft_doc::arch::OpeningKind::Door)
                && o.door_type().is_some_and(|d| d.operation == DoorOperation::Swing)
        })
    })
}

/// The hardware this door is fitted with, as a submenu of `opening.edit`.
fn hardware(subject: &Subject) -> Does {
    if !swings(subject) {
        return Does::No("This door has no hardware");
    }
    let Some(id) = subject.one() else { return Does::No("Select one object") };
    let choices = SETS
        .iter()
        .map(|(label, set)| {
            let value: Value = match set {
                Some(set) => json!(set.to_string()),
                None => Value::Null,
            };
            (
                (*label).to_string(),
                None,
                Does::Run { command: "opening.edit", params: json!({ "id": id, "hardware": value }), checked: None },
            )
        })
        .collect();
    Does::Choose { command: "opening.edit", choices }
}
