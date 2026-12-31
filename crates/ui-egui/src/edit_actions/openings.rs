//! What is done with a selected door or window.

use cadcraft_doc::arch::opening_type::DoorOperation;
use serde_json::{Value, json};

use super::{Action, Does, Subject};
use crate::icons::Icon;

pub(super) const ROWS: &[Action] = &[
    Action {
        id: "openings.hardware",
        label: "Hardware",
        tip: "The hardware this door is fitted with",
        icon: Icon::Gear,
        kinds: &["door"],
        several: false,
        command: "opening.edit",
        does: hardware,
    },
    Action {
        id: "openings.shutters",
        label: "Shutters",
        tip: "A pair of shutters beside the frame, on the outside face",
        icon: Icon::ArchShutter,
        kinds: &["window", "door"],
        several: false,
        command: "opening.edit",
        does: shutters,
    },
    Action {
        id: "openings.windowBox",
        label: "Window box",
        tip: "A box under the sill, on the outside face",
        icon: Icon::ArchWindowBox,
        kinds: &["window"],
        several: false,
        command: "opening.edit",
        does: window_box,
    },
    Action {
        id: "openings.corner",
        label: "Join at a Corner",
        tip: "Join two windows at an outside corner, glass to glass or with a thin post",
        icon: Icon::ArchCorner,
        kinds: &["window"],
        several: false,
        command: "opening.corner",
        does: corner,
    },
    Action {
        id: "openings.uncorner",
        label: "Take Apart at a Corner",
        tip: "Take a corner window apart into two ordinary windows",
        icon: Icon::ArchCorner,
        kinds: &["window"],
        several: false,
        command: "opening.uncorner",
        does: uncorner,
    },
];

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

/// The shutters of a window or an outside door, as a submenu of `opening.edit`: a kind, or none.
fn shutters(subject: &Subject) -> Does {
    let Some(id) = subject.one() else { return Does::No("Select one object") };
    let choices = [
        ("No shutters", None),
        ("Louvred shutters", Some("louvred")),
        ("Panelled shutters", Some("panelled")),
        ("Board and batten shutters", Some("boardAndBatten")),
    ]
    .into_iter()
    .map(|(label, kind)| {
        let value: Value = match kind {
            Some(kind) => json!({ "kind": kind }),
            None => Value::Null,
        };
        (label.to_string(), None, Does::Run { command: "opening.edit", params: json!({ "id": id, "shutters": value }), checked: None })
    })
    .collect();
    Does::Choose { command: "opening.edit", choices }
}

/// The window box of a window, as a submenu of `opening.edit`: the default box, or none.
fn window_box(subject: &Subject) -> Does {
    let Some(id) = subject.one() else { return Does::No("Select one object") };
    let choices = [("No window box", None), ("Window box", Some(()))]
        .into_iter()
        .map(|(label, present)| {
            let value: Value = match present {
                Some(()) => json!({}),
                None => Value::Null,
            };
            (label.to_string(), None, Does::Run { command: "opening.edit", params: json!({ "id": id, "windowBox": value }), checked: None })
        })
        .collect();
    Does::Choose { command: "opening.edit", choices }
}

/// Start the corner tool: it picks the two windows, then a post width.
fn corner(_subject: &Subject) -> Does {
    Does::Start("opening.corner")
}

/// Take a corner window apart; greyed, with the reason, when it is not joined.
fn uncorner(subject: &Subject) -> Does {
    let Some(id) = subject.one() else { return Does::No("Select one object") };
    let joined = subject.model().is_some_and(|model| {
        model.openings.iter().any(|o| cadcraft_doc::arch::opening_label(o.id) == id && o.corner.is_some())
    });
    if !joined {
        return Does::No("This window is not joined at a corner");
    }
    Does::Run { command: "opening.uncorner", params: json!({ "id": id }), checked: None }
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
            ((*label).to_string(), None, Does::Run { command: "opening.edit", params: json!({ "id": id, "hardware": value }), checked: None })
        })
        .collect();
    Does::Choose { command: "opening.edit", choices }
}
