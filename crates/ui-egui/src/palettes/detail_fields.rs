//! The Properties rows of the phase-40 details: shutters and window boxes on an opening,
//! the kinds and sizes of a dormer or skylight, and a corner window's join.
//!
//! Each row names the command that sets it (`opening.edit`, `dormer.edit`, `opening.corner`,
//! `opening.uncorner`), so a change in the palette is the same undo step as typing the command.
//! A row that only reads (a corner window's partner) has no command.

use cadcraft_doc::arch::{Dormer, DormerKind, Opening, opening_label};
use serde_json::{Value, json};

use super::arch_fields::{ArchField, Input, fields};
use super::arch_fields::whole_number;

const DORMER: &[super::arch_fields::Spec] = &[
    ("overhang", "Overhang", "overhang", Input::Length),
    ("windowWidth", "Window width", "window_width", Input::Length),
    ("windowHeight", "Window height", "window_height", Input::Length),
];

/// The shutter rows of a window or an outside door: always the row that adds or takes the pair
/// away, and its sizes only while it has one.
pub(super) fn shutter_rows(o: &Opening) -> Vec<ArchField> {
    let mut rows = vec![ArchField {
        key: "shutters",
        label: "Shutters",
        value: json!(o.shutters.as_ref().map_or("none", |s| s.kind.key())),
        input: Input::Choice(&["none", "louvred", "panelled", "boardAndBatten"]),
        command: Some("opening.edit"),
    }];
    if let Some(s) = &o.shutters {
        rows.push(ArchField { key: "shutterWidth", label: "Shutter width", value: json!(s.width), input: Input::Length, command: Some("opening.edit") });
        rows.push(ArchField {
            key: "shutterMaterial",
            label: "Shutter material",
            value: json!(s.material),
            input: Input::Text,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "shutterHardware",
            label: "Shutter hardware",
            value: json!(s.hardware),
            input: Input::Bool,
            command: Some("opening.edit"),
        });
    }
    rows
}

/// The window box rows of a window: always the row that adds or takes the box
/// away, and its sizes only while it has one.
pub(super) fn window_box_rows(o: &Opening) -> Vec<ArchField> {
    let mut rows = vec![ArchField {
        key: "windowBox",
        label: "Window box",
        value: json!(o.window_box.as_ref().map_or("none", |_| "default")),
        input: Input::Choice(&["none", "default"]),
        command: Some("opening.edit"),
    }];
    if let Some(b) = &o.window_box {
        rows.push(ArchField {
            key: "windowBoxWidth",
            label: "Window box width",
            value: json!(b.width),
            input: Input::Length,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "windowBoxDepth",
            label: "Window box depth",
            value: json!(b.depth),
            input: Input::Length,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "windowBoxHeight",
            label: "Window box height",
            value: json!(b.height),
            input: Input::Length,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "windowBoxMaterial",
            label: "Window box material",
            value: json!(b.material),
            input: Input::Text,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "windowBoxPlants",
            label: "Window box plants",
            value: json!(b.plants.as_ref().map(|p| p.item.clone())),
            input: Input::Text,
            command: Some("opening.edit"),
        });
    }
    rows
}

/// A corner window's rows: who it is joined with, the join itself (take it apart), and the
/// post between the two panes. Shown only while the window is joined; the partner row reads
/// only, and the post row finds its partner in that row when it is edited.
pub(super) fn corner_rows(o: &Opening) -> Vec<ArchField> {
    let Some(corner) = &o.corner else { return Vec::new() };
    vec![
        ArchField {
            key: "cornerPartner",
            label: "Joined with",
            value: json!(opening_label(corner.other)),
            input: Input::Text,
            command: None,
        },
        ArchField {
            key: "corner",
            label: "Corner",
            value: json!("joined"),
            input: Input::Choice(&["joined", "apart"]),
            command: Some("opening.uncorner"),
        },
        ArchField {
            key: "cornerPost",
            label: "Corner post",
            value: json!(corner.post),
            input: Input::Length,
            command: Some("opening.corner"),
        },
    ]
}

/// A dormer's kind and the sizes that kind has; a skylight's width and length.
pub(super) fn dormer_rows(d: &Dormer) -> Vec<ArchField> {
    let command = Some("dormer.edit");
    if d.kind == DormerKind::Skylight {
        return fields(d, &[("width", "Width", "width", Input::Length), ("length", "Length", "window_height", Input::Length)], command);
    }
    let mut rows = fields(d, &[("kind", "Kind", "kind", Input::Choice(&["gable", "hip", "shed", "arched", "eyebrow"]))], command);
    rows.extend(fields(d, &[("width", "Width", "width", Input::Length)], command));
    if d.kind != DormerKind::Eyebrow {
        rows.extend(fields(d, &[("wallHeight", "Wall height", "wall_height", Input::Length)], command));
    }
    let slope = if d.kind.is_curved() { ("rise", "Rise", "rise", Input::Length) } else { ("pitch", "Pitch rise", "pitch", Input::Number) };
    rows.extend(fields(d, &[slope], command));
    rows.extend(fields(d, DORMER, command));
    rows
}

pub(super) fn window_box_payload_from_fields(obj: &super::arch_fields::ArchObject) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for field in &obj.fields {
        match field.key {
            "windowBoxWidth" => {
                out.insert("width".into(), whole_number(field.value.clone()));
            }
            "windowBoxDepth" => {
                out.insert("depth".into(), whole_number(field.value.clone()));
            }
            "windowBoxHeight" => {
                out.insert("height".into(), whole_number(field.value.clone()));
            }
            "windowBoxMaterial" => {
                out.insert("material".into(), field.value.clone());
            }
            "windowBoxPlants" => {
                if let Some(item) = field.value.as_str() {
                    out.insert("plants".into(), json!({ "item": item }));
                }
            }
            _ => {}
        }
    }
    out
}

pub(super) fn shutter_payload_from_fields(obj: &super::arch_fields::ArchObject) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for field in &obj.fields {
        match field.key {
            "shutters" => {
                if let Some(s) = field.value.as_str() {
                    out.insert("kind".into(), Value::String(s.to_string()));
                }
            }
            "shutterWidth" => {
                out.insert("width".into(), whole_number(field.value.clone()));
            }
            "shutterMaterial" => {
                out.insert("material".into(), field.value.clone());
            }
            "shutterHardware" => {
                out.insert("hardware".into(), Value::Bool(field.value.as_bool().unwrap_or(false)));
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CadApp;
    use cadcraft_engine::Session;
    use serde_json::json;

    fn app() -> CadApp {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true })).expect("a wall");
        app.run("window", json!({ "wall": "w0", "offset": 8.0, "width": 1.2, "height": 1.2, "sill": 0.9 })).expect("window o0");
        app.run("window", json!({ "wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9 })).expect("window o1");
        app
    }

    fn model(app: &CadApp) -> cadcraft_doc::arch::ArchModel {
        app.session.doc().expect("a drawing").arch.clone()
    }

    fn field<'a>(rows: &'a [ArchField], key: &str) -> &'a ArchField {
        rows.iter().find(|f| f.key == key).unwrap_or_else(|| panic!("no {key} row in {rows:?}"))
    }

    #[test]
    fn a_corner_window_shows_its_partner_its_join_and_its_post() {
        let mut app = app();
        app.run("opening.corner", json!({ "ids": ["o0", "o1"], "post": 0.05 })).expect("join at the corner");
        let m = model(&app);
        let o = m.openings.iter().find(|o| o.id.0 == 0).expect("o0");
        let rows = corner_rows(o);
        assert_eq!(field(&rows, "cornerPartner").value, json!("o1"));
        assert_eq!(field(&rows, "cornerPartner").command, None, "the partner reads only");
        assert_eq!(field(&rows, "corner").value, json!("joined"));
        assert_eq!(field(&rows, "cornerPost").value, json!(0.05));
        let obj = super::super::arch_fields::describe(&m, cadcraft_doc::arch::opening_handle(cadcraft_doc::ArchId(0))).expect("describe o0");
        let call = super::super::arch_fields::edit_call(&obj, "corner", json!("apart")).expect("apart edits");
        assert_eq!(call, ("opening.uncorner", json!({ "id": "o0" })));
        assert!(super::super::arch_fields::edit_call(&obj, "corner", json!("joined")).is_none(), "choosing joined again queues nothing");
        let call = super::super::arch_fields::edit_call(&obj, "cornerPost", json!(0.1)).expect("post edits");
        assert_eq!(call, ("opening.corner", json!({ "ids": ["o0", "o1"], "post": 0.1 })));
    }

    #[test]
    fn an_ordinary_window_has_no_corner_rows() {
        let app = app();
        let m = model(&app);
        let o = m.openings.iter().find(|o| o.id.0 == 0).expect("o0");
        assert!(corner_rows(o).is_empty());
    }

    #[test]
    fn dormer_rows_name_the_kind_and_its_sizes() {
        let mut app = app();
        app.run("roofauto", json!({ "style": "gable", "pitch": 9, "overhang": 0.3 })).expect("a roof");
        app.run("dormer", json!({ "at": [5.0, 0.8], "kind": "gable", "width": 2.0 })).expect("a dormer");
        let m = model(&app);
        let d = m.dormers.first().expect("the dormer");
        let rows = dormer_rows(d);
        assert_eq!(field(&rows, "kind").value, json!("gable"));
        assert_eq!(field(&rows, "width").value, json!(2.0));
        assert!(rows.iter().any(|f| f.key == "wallHeight"), "a gable dormer has a wall height");
    }

    #[test]
    fn shutter_and_box_rows_follow_the_opening() {
        let mut app = app();
        app.run("opening.edit", json!({ "id": "o0", "shutters": { "kind": "louvred" }, "windowBox": {} })).expect("dress o0");
        let m = model(&app);
        let o = m.openings.iter().find(|o| o.id.0 == 0).expect("o0");
        assert_eq!(field(&shutter_rows(o), "shutters").value, json!("louvred"));
        assert!(shutter_rows(o).iter().any(|f| f.key == "shutterWidth"));
        assert_eq!(field(&window_box_rows(o), "windowBox").value, json!("default"));
        assert!(window_box_rows(o).iter().any(|f| f.key == "windowBoxDepth"));
        let bare = m.openings.iter().find(|o| o.id.0 == 1).expect("o1");
        assert_eq!(field(&shutter_rows(bare), "shutters").value, json!("none"));
        assert!(!shutter_rows(bare).iter().any(|f| f.key == "shutterWidth"));
    }
}
