//! The Properties rows of two or more architectural objects at once.
//!
//! A merged row is one every selected object has, with the same key, label and command, that is not
//! read-only and is not part of a set one edit sends whole. Where every object holds the same value
//! the row shows it; where they differ it shows `*VARIES*` and is left alone until text that is no
//! such change is typed into it. An edit is one `arch.each` call over the whole selection, so it is
//! one undo step, or one run of the command that takes a list of ids.

use cadcraft_doc::Handle;
use cadcraft_doc::arch::ArchModel;
use serde_json::{Value, json};

use super::arch_fields::{ArchField, ArchObject, display, edit_call};
use super::{VARIES, number, pick_menu};
use crate::CadApp;

/// Keys of the door hardware rows: one edit sends the whole hardware set, so they are never merged.
const HARDWARE: &[&str] = &["handle", "function", "deadbolt", "hinges", "finish"];

/// One row every selected object has, with the value each of them holds.
#[derive(Clone)]
pub(super) struct Row {
    /// The first object's row: its key, its label and its command stand for all of them.
    pub field: ArchField,
    /// One value per selected object, in the selection's order.
    pub values: Vec<Value>,
    /// The choices every one of them has, for a row entered from a list.
    pub choices: Vec<String>,
}

/// What the Properties palette shows for two or more architectural objects.
#[derive(Clone)]
pub(super) enum Several {
    /// Objects of unlike kinds: nothing in common to show or to edit.
    Unlike,
    /// Objects of one kind, with the rows they have in common.
    One(One),
}

/// The objects of one kind, their ids and their merged rows.
#[derive(Clone)]
pub(super) struct One {
    /// The header's kind, as `arch_fields::describe` titles it.
    pub title: String,
    /// The ids as commands take them.
    pub ids: Vec<String>,
    /// The first object's rows, the merged ones following it.
    pub first: ArchObject,
    pub rows: Vec<Row>,
}

/// Whether the command that edits a row can be run over several objects at once: its own parameter
/// table naming `id` (one object per run) or `ids` (the whole selection in one run).
fn takes(command: &str, name: &str) -> bool {
    cadcraft_engine::cmd::param_paths(command).iter().flatten().any(|(path, _)| path.rsplit('.').next() == Some(name))
}

/// Whether a row of `field` is one that can be merged with the same row of other objects.
fn mergeable(field: &ArchField) -> bool {
    match field.command {
        None => false,
        Some(command) if HARDWARE.contains(&field.key) => false,
        Some(command) => takes(command, "id") || takes(command, "ids"),
    }
}

/// The choices of a list row, as it is entered.
fn options(input: &super::arch_fields::Input) -> Vec<String> {
    match input {
        super::arch_fields::Input::Choice(list) => list.iter().map(|s| (*s).to_string()).collect(),
        super::arch_fields::Input::ChoiceDynamic(list) => list.clone(),
        _ => Vec::new(),
    }
}

/// What the selection of two or more handles holds, or `None` when one of them is no arch object.
pub(super) fn describe(model: &ArchModel, sel: &[Handle]) -> Option<Several> {
    let mut objects: Vec<ArchObject> = Vec::new();
    for h in sel {
        if cadcraft_doc::arch::arch_object(*h).is_none() {
            return None;
        }
        objects.push(super::arch_fields::describe(model, *h)?);
    }
    let Some(first) = objects.first().cloned() else { return None };
    if objects.iter().any(|o| o.title != first.title) {
        return Some(Several::Unlike);
    }
    let mut rows: Vec<Row> = Vec::new();
    for field in &first.fields {
        // `mergeable` reads the command itself: a row with none is not one.
        let Some(command) = field.command.filter(|_| mergeable(field)) else {
            continue;
        };
        let mut values = vec![field.value.clone()];
        let mut choices = options(&field.input);
        let mut same = true;
        for other in objects.iter().skip(1) {
            match other.fields.iter().find(|f| f.key == field.key) {
                Some(theirs) if theirs.label == field.label && theirs.command == Some(command) => {
                    values.push(theirs.value.clone());
                    let theirs = options(&theirs.input);
                    choices.retain(|c| theirs.iter().any(|t| t.eq_ignore_ascii_case(c)));
                }
                _ => {
                    same = false;
                    break;
                }
            }
        }
        if same {
            rows.push(Row { field: field.clone(), values, choices });
        }
    }
    Some(Several::One(One { title: first.title.to_string(), ids: objects.iter().map(|o| o.id.clone()).collect(), first, rows }))
}

/// What the row shows: the value every object holds, or `None` where they differ and `*VARIES*`
/// stands for them.
pub(super) fn shared_text(row: &Row, lunits: i64, luprec: i64) -> Option<String> {
    if row.values.windows(2).any(|w| w[0] != w[1]) {
        return None;
    }
    let field = ArchField { value: row.values.first().cloned().unwrap_or(Value::Null), ..row.field.clone() };
    Some(display(&field, lunits, luprec))
}

/// The command and parameters that set `row` to `value` over the whole selection.
pub(super) fn call(first: &ArchObject, row: &Row, ids: &[String], value: Value) -> Option<(&'static str, Value)> {
    let (command, mut params) = edit_call(first, row.field.key, value)?;
    let Some(map) = params.as_object_mut() else { return None };
    if command == "material" {
        // `material` names its rooms, and takes the finish beside them.
        map.insert("rooms".into(), json!(ids));
        return Some((command, params));
    }
    if map.contains_key("ids") {
        map.insert("ids".into(), json!(ids));
        return Some((command, params));
    }
    if map.remove("id").is_some() {
        // One command over each object, in one undo step.
        return Some(("arch.each", json!({ "command": command, "ids": ids, "params": params })));
    }
    None
}

/// The call a typed edit of `row` queues. Text that is what the row shows — the shared value, or
/// `*VARIES*` where the objects differ — is no change and sends nothing.
pub(super) fn typed_call(
    first: &ArchObject,
    row: &Row,
    ids: &[String],
    typed: &str,
    shown: &str,
    bad: &mut Option<String>,
) -> Option<(&'static str, Value)> {
    if typed == shown {
        return None;
    }
    let value = number(Some(typed.to_string()), bad)?;
    call(first, row, ids, json!(value))
}

/// The merged rows of the current selection, kept while the selection and the drawing stay as they
/// are: with thousands of objects selected, working them out again every frame is slow.
fn kept(ui: &mut egui::Ui, revision: u64, sel: &[Handle], model: &ArchModel) -> Option<Several> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (revision, sel).hash(&mut hasher);
    let key = hasher.finish();
    let id = egui::Id::new("arch_several_rows");
    if let Some((kept_key, several)) = ui.data(|d| d.get_temp::<(u64, Option<Several>)>(id))
        && kept_key == key
    {
        return several;
    }
    let made = describe(model, sel);
    ui.data_mut(|d| d.insert_temp(id, (key, made.clone())));
    made
}

/// Draws the Properties of the architectural objects `sel` when every one of them is one; `true`
/// when the palette drew them.
pub(super) fn section(ui: &mut egui::Ui, app: &mut CadApp, sel: &[Handle], lunits: i64, luprec: i64) -> bool {
    if sel.len() < 2 {
        return false;
    }
    let Ok(doc) = app.session.doc() else { return false };
    let revision = app.session.state().map_or(0, |st| st.revision);
    let Some(several) = kept(ui, revision, sel, &doc.arch) else { return false };
    match several {
        Several::Unlike => {
            super::arch_fields::group(ui, &crate::tf!("{n} objects of different kinds", n = sel.len()).to_string());
        }
        Several::One(one) => {
            super::arch_fields::group(ui, &crate::tf!("{n} x {title}", n = one.ids.len(), title = one.title).to_string());
            let mut bad = None;
            let mut queued = None;
            for row in &one.rows {
                let shared = shared_text(row, lunits, luprec);
                super::arch_fields::named_row(ui, row.field.label, |ui| {
                    let id = ui.scope_id().with(("arch_several", row.field.key));
                    let shown = shared.clone().unwrap_or_else(|| VARIES.to_string());
                    let text = match &row.field.input {
                        super::arch_fields::Input::Length | super::arch_fields::Input::Number => {
                            super::edit_field(ui, id, shown.clone()).and_then(|typed| typed_call(&one.first, row, &one.ids, &typed, &shown, &mut bad))
                        }
                        super::arch_fields::Input::Text => {
                            super::edit_field(ui, id, shown).map(Value::String).and_then(|v| call(&one.first, row, &one.ids, v))
                        }
                        super::arch_fields::Input::Bool => {
                            let on = |v: &Value| v.as_bool() == Some(true);
                            let (any_on, all_on) = (row.values.iter().any(on), row.values.iter().all(on));
                            let mut state = all_on;
                            let box_ = egui::Checkbox::new(&mut state, crate::i18n::t(if all_on { "Yes" } else { "No" }));
                            // Unlike values show the mixed state; the first click sets all to on.
                            let box_ = if any_on != all_on { box_.indeterminate(true) } else { box_ };
                            ui.add(box_).changed().then(|| call(&one.first, row, &one.ids, json!(true))).flatten()
                        }
                        super::arch_fields::Input::Choice(_) | super::arch_fields::Input::ChoiceDynamic(_) => {
                            pick_menu(ui, &shown, row.choices.iter().cloned()).map(|picked| call(&one.first, row, &one.ids, json!(picked))).flatten()
                        }
                    };
                    queued = text;
                });
            }
            if let Some((command, params)) = queued
                && let Err(e) = app.run(command, params)
            {
                app.session.echo(e.to_string());
            }
            super::report_bad(app, bad);
        }
    }
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::Services;
    use cadcraft_doc::arch::{arch_handle, opening_handle};
    use cadcraft_engine::Session;

    /// The handle of the arch object `id` names (`w0`, `o1`, ...), as a selection carries it.
    fn handle_of(id: &str) -> Handle {
        let n = id.trim_start_matches(['w', 'o', 'r']).parse::<u32>().unwrap_or_default();
        if id.starts_with('o') { opening_handle(cadcraft_doc::ArchId(n)) } else { arch_handle(cadcraft_doc::ArchId(n)) }
    }

    /// The handles of `ids`, in the order they are named.
    fn handles(ids: &[&str]) -> Vec<Handle> {
        ids.iter().map(|id| handle_of(id)).collect()
    }

    fn select(app: &mut CadApp, sel: &[Handle]) {
        let hex: Vec<String> = sel.iter().map(|h| h.hex()).collect();
        app.run("select", json!({ "handles": hex })).expect("the selection");
    }

    /// Three walls of unlike heights: the merged Height row reads `*VARIES*`, and typing that back
    /// queues nothing, while a number of its own is read and reaches every wall.
    #[test]
    fn unlike_values_read_varies_and_are_left_alone() {
        let mut app = CadApp::new(Session::new(), Services::default());
        for (n, height) in [(0.0, 2.4), (10.0, 2.6), (20.0, 2.8)] {
            app.run("wall", json!({ "points": [[n, 0.0], [n + 4.0, 0.0]], "height": height })).expect("a wall");
        }
        let sel = handles(&["w0", "w1", "w2"]);
        select(&mut app, &sel);
        let doc = app.session.doc().expect("a drawing").clone();
        let Some(Several::One(one)) = describe(&doc.arch, &sel) else { panic!("three walls are one kind") };
        let row = one.rows.iter().find(|r| r.field.key == "height").expect("a Height row");
        assert!(shared_text(row, 2, 3).is_none(), "unlike heights show no shared value: {:?}", shared_text(row, 2, 3));
        let mut bad = None;
        assert!(typed_call(&one.first, row, &one.ids, VARIES, VARIES, &mut bad).is_none(), "typing the shown word is no change");
        let (command, params) = typed_call(&one.first, row, &one.ids, "2.7", VARIES, &mut bad).expect("a typed height is read");
        assert_eq!(command, "arch.each");
        assert_eq!(params["ids"], json!(one.ids));
        assert_eq!(params["params"]["height"], json!(2.7));
    }

    /// A height typed for three doors is one `arch.each` call, one undo step, over all of them.
    #[test]
    fn a_height_typed_for_three_doors_is_one_undo() {
        let mut app = CadApp::new(Session::new(), Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], "closed": true })).expect("a wall");
        for offset in [1.0, 3.0, 5.0] {
            app.run("door", json!({ "wall": "w0", "offset": offset, "width": 0.9, "height": 2.1, "style": "hinged" })).expect("a door");
        }
        let ids: Vec<Handle> = app.session.doc().expect("a drawing").arch.openings.iter().map(|o| opening_handle(o.id)).collect();
        select(&mut app, &ids);
        let doc = app.session.doc().expect("a drawing").clone();
        let Some(Several::One(one)) = describe(&doc.arch, &ids) else { panic!("three doors are one kind") };
        let row = one.rows.iter().find(|r| r.field.key == "height").expect("a Height row");
        let mut bad = None;
        let (command, params) = typed_call(&one.first, row, &one.ids, "2.2", "2.1000", &mut bad).expect("the edit");
        assert_eq!(command, "arch.each", "one command over each door");
        app.run(command, params).expect("the edit reaches every door");
        for o in &app.session.doc().expect("a drawing").arch.openings {
            assert_eq!(o.height, 2.2, "every door took the typed height");
        }
        app.run("undo", json!({})).expect("undo");
        for o in &app.session.doc().expect("a drawing").arch.openings {
            assert_eq!(o.height, 2.1, "one undo step takes it back from all three");
        }
    }

    /// Rows only some of the objects have are left out: an outside wall carries the roof rows, an
    /// inside one does not, so the merged rows are only those all three walls have.
    #[test]
    fn rows_only_some_have_are_left_out() {
        let mut app = CadApp::new(Session::new(), Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "exterior": true })).expect("an outside wall");
        app.run("wall", json!({ "points": [[0.0, 5.0], [10.0, 5.0]], "exterior": false })).expect("an inside wall");
        app.run("wall", json!({ "points": [[0.0, 9.0], [10.0, 9.0]], "exterior": false })).expect("an inside wall");
        let sel = handles(&["w0", "w1", "w2"]);
        select(&mut app, &sel);
        let doc = app.session.doc().expect("a drawing").clone();
        let Some(Several::One(one)) = describe(&doc.arch, &sel) else { panic!("three walls are one kind") };
        let keys: Vec<&str> = one.rows.iter().map(|r| r.field.key).collect();
        assert!(keys.contains(&"thickness"), "every wall has it");
        assert!(!keys.contains(&"roof"), "only the outside wall has it: {keys:?}");
        assert!(!keys.contains(&"pitch"), "only the outside wall has it: {keys:?}");
        assert!(one.rows.iter().all(|r| r.field.command.is_some()), "a read-only row is left out");
    }

    /// A wall and a door have no kind in common: the palette says so and offers nothing to edit.
    #[test]
    fn a_wall_and_a_door_have_nothing_in_common() {
        let mut app = CadApp::new(Session::new(), Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).expect("a wall");
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged" })).expect("a door");
        let sel = vec![arch_handle(cadcraft_doc::ArchId(0)), opening_handle(cadcraft_doc::ArchId(0))];
        let doc = app.session.doc().expect("a drawing").clone();
        assert!(matches!(describe(&doc.arch, &sel), Some(Several::Unlike)), "unlike kinds");
    }
}
