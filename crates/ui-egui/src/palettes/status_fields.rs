//! The Status row of Properties (phase 39): the remodel status of one object, or of several
//! selected at once, set through `arch.status` in one undo step.
//!
//! The row shows what the object *reads as* ([`ArchModel::effective_status`]): an opening
//! without a mark of its own shows its wall's status, and a drawing without any mark shows
//! Existing, the reading an unmarked object takes in a marked drawing. Choosing a value
//! writes the mark; choosing **No mark** takes the object's own mark away again, so an
//! opening follows its wall once more.

use cadcraft_doc::Handle;
use cadcraft_doc::arch::{ArchId, ArchModel, ObjectStatus};
use serde_json::{Value, json};

use super::arch_fields::{ArchField, Input};
use super::{pick_menu, prop_row};

/// (the word `arch.status` takes, what Properties shows for it), in the row's order.
pub(super) const CHOICES: &[(&str, &str)] = &[("existing", "Existing"), ("demolish", "To be demolished"), ("new", "New"), ("none", "No mark")];

/// The `arch.status` word a shown choice names, or the word itself when it is already one.
pub(super) fn word_of(shown: &str) -> Option<&'static str> {
    CHOICES
        .iter()
        .find(|(_, label)| *label == shown)
        .map(|(word, _)| *word)
        .or_else(|| CHOICES.iter().find(|(word, _)| *word == shown).map(|(word, _)| *word))
}

/// One selected object that carries a status: its kind, its id and its label (`w4`).
pub(super) type Target = (&'static str, ArchId, String);

/// The targets `handles` name, or `None` when one of them is no object that carries a status:
/// a room that is no deck, a furnishing, a dimension, or a handle that names nothing.
pub(super) fn targets(model: &ArchModel, handles: &[Handle]) -> Option<Vec<Target>> {
    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        let object = cadcraft_doc::arch::arch_object(*h)?;
        let id = ArchModel::status_key_of(&format!("{}/{}", object.kind, object.label))?.1;
        if !model.has_status_object(object.kind, id) {
            return None;
        }
        out.push((object.kind, id, object.label));
    }
    Some(out)
}

/// What the row shows for `targets`: the status they all read as, `*VARIES*` when they do not
/// all read alike, and Existing before the drawing has any mark.
pub(super) fn shown(model: &ArchModel, targets: &[Target]) -> String {
    let first = targets.first().and_then(|(kind, id, _)| model.effective_status(kind, *id));
    if targets.iter().all(|(kind, id, _)| model.effective_status(kind, *id) == first) {
        return first.map_or_else(|| "Existing".to_string(), |status| status.display().to_string());
    }
    "*VARIES*".to_string()
}

/// The Status row of one object of `kind`, when it carries a status. The key names the kind
/// (`status:roof`, `status:room`, ...) so the edit can send the qualified id: a bare `r0`
/// names the deck when one exists, else the roof.
pub(super) fn status_field(model: &ArchModel, kind: &str, id: ArchId) -> Option<ArchField> {
    if !model.has_status_object(kind, id) {
        return None;
    }
    let value = model.effective_status(kind, id).map_or_else(|| "Existing".to_string(), |status| status.display().to_string());
    Some(ArchField {
        key: match kind {
            "wall" => "status:wall",
            "opening" => "status:opening",
            "roof" => "status:roof",
            "stair" => "status:stair",
            "cabinet" => "status:cabinet",
            "fixture" => "status:fixture",
            "post" => "status:post",
            "room" => "status:room",
            _ => return None,
        },
        label: "Status",
        value: Value::String(value),
        input: Input::Choice(&["Existing", "To be demolished", "New", "No mark"]),
        command: Some("arch.status"),
    })
}

/// Draw the Status row for several selected objects; returns the one `arch.status` call a
/// choice makes, setting every target in one undo step.
pub(super) fn draw_many(ui: &mut egui::Ui, model: &ArchModel, targets: &[Target]) -> Option<(&'static str, Value)> {
    let current = shown(model, targets);
    let mut picked = None;
    prop_row(ui, "Status", |ui| {
        picked = pick_menu(ui, &current, CHOICES.iter().map(|(_, label)| (*label).to_string()));
    });
    picked.and_then(|label| {
        word_of(&label).map(|word| {
            ("arch.status", json!({ "ids": targets.iter().map(|(kind, _, id)| format!("{kind}/{id}")).collect::<Vec<_>>(), "status": word }))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CadApp;
    use cadcraft_engine::Session;
    use serde_json::json;

    fn app() -> CadApp {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true })).expect("a wall");
        app.run("wall", json!({ "points": [[6.0, 0.0], [6.0, 8.0]] })).expect("the inner wall");
        app.run("window", json!({ "wall": "w4", "offset": 2.0, "width": 1.0, "height": 1.2 })).expect("a window");
        app
    }

    fn model(app: &CadApp) -> ArchModel {
        app.session.doc().expect("a drawing").arch.clone()
    }

    #[test]
    fn before_the_first_mark_the_row_reads_existing() {
        let app = app();
        let field = status_field(&model(&app), "wall", ArchId(4)).expect("a Status row");
        assert_eq!(field.value, json!("Existing"));
        assert_eq!(field.command, Some("arch.status"));
        assert!(matches!(field.input, Input::Choice(options) if options == ["Existing", "To be demolished", "New", "No mark"]));
    }

    #[test]
    fn an_unmarked_opening_shows_what_its_wall_reads_as() {
        let mut app = app();
        app.run("arch.status", json!({ "ids": ["w4"], "status": "demolish" })).expect("demolish the wall");
        let field = status_field(&model(&app), "opening", ArchId(0)).expect("a Status row");
        assert_eq!(field.value, json!("To be demolished"), "the opening follows its wall");
        app.run("arch.status", json!({ "ids": ["o0"], "status": "new" })).expect("mark the opening new");
        assert_eq!(status_field(&model(&app), "opening", ArchId(0)).expect("a Status row").value, json!("New"));
        app.run("arch.status", json!({ "ids": ["o0"], "status": "none" })).expect("take its own mark away");
        assert_eq!(
            status_field(&model(&app), "opening", ArchId(0)).expect("a Status row").value,
            json!("To be demolished"),
            "No mark: the opening follows its wall again"
        );
    }

    #[test]
    fn only_objects_that_carry_a_status_get_a_row() {
        let mut app = app();
        app.run("roomdetect", json!({})).expect("rooms");
        let m = model(&app);
        assert!(status_field(&m, "wall", ArchId(0)).is_some());
        assert!(status_field(&m, "room", ArchId(0)).is_none(), "a room that is no deck has no status");
        assert!(status_field(&m, "wall", ArchId(99)).is_none(), "a wall that is not there has no status");
        let handles = [cadcraft_doc::arch::arch_handle(ArchId(0)), cadcraft_doc::arch::room_handle(ArchId(0))];
        assert!(targets(&m, &handles).is_none(), "a room among the selection takes the row away");
        let walls = [cadcraft_doc::arch::arch_handle(ArchId(0)), cadcraft_doc::arch::arch_handle(ArchId(4))];
        assert_eq!(targets(&m, &walls).expect("two walls").len(), 2);
    }

    #[test]
    fn several_targets_show_varies_when_they_do_not_read_alike() {
        let mut app = app();
        app.run("arch.status", json!({ "ids": ["w4"], "status": "demolish" })).expect("demolish");
        let m = model(&app);
        let two = targets(&m, &[cadcraft_doc::arch::arch_handle(ArchId(0)), cadcraft_doc::arch::arch_handle(ArchId(4))]).expect("two walls");
        assert_eq!(shown(&m, &two), "*VARIES*");
        let one = targets(&m, &[cadcraft_doc::arch::arch_handle(ArchId(4))]).expect("one wall");
        assert_eq!(shown(&m, &one), "To be demolished");
    }

    #[test]
    fn word_of_names_each_choice_and_each_word() {
        for (word, label) in CHOICES {
            assert_eq!(word_of(label), Some(*word), "{label}");
            assert_eq!(word_of(word), Some(*word), "{word}");
        }
        assert_eq!(word_of("*VARIES*"), None);
        assert_eq!(word_of("gone"), None);
        let _ = ObjectStatus::Existing;
    }
}
