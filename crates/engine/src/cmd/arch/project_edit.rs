//! `project.open`, `project.rename` and `project.delete` (phase 36).
//!
//! The project browser ([`super::project`]) lists every floor, plan view, view, camera, sheet,
//! layout, schedule, framing drawing and saved view of the drawing once, each with a name of its
//! own. These three commands take any item and run the command of its own kind, so nothing has to
//! be told of a change and the browser needs no second path.
//!
//! Each one goes through [`crate::cmd::run_within`] and never through `Session::execute`, which
//! would make an undo step of its own. Every refusal happens before the first change, so a refused
//! call leaves the drawing as it was.

use serde_json::{Value, json};

use cadcraft_doc::Drawing;

use super::{project, project_seen};
use crate::{
    EngineError, Session,
    cmd::{CommandSpec, bad},
};

/// Longest name a project item is given.
const MAX_NAME: usize = 128;

/// `project.open`, `project.rename` and `project.delete`.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("project.open", "Open Project Item", run_open),
        CommandSpec::new("project.rename", "Rename Project Item", run_rename),
        CommandSpec::new("project.delete", "Delete Project Item", run_delete),
    ]
}

/// Run the command of one kind inside this call, so that one call is one undo step.
fn run(s: &mut Session, command: &'static str, params: &Value) -> Result<Value, EngineError> {
    crate::cmd::run_within(s, command, params)
}

/// The `name` a project item is given: trimmed, 1 to 128 characters, no control characters.
fn checked_name(cmd: &str, params: &Value) -> Result<String, EngineError> {
    let given = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let name = given.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(bad(cmd, "`name` must hold 1 to 128 characters"));
    }
    Ok(name.to_string())
}

/// What follows the kind's prefix of an item's key (`"view:v0"` gives `"v0"`): the id the command of
/// that kind takes.
fn target_of(item: &project::Item) -> &str {
    item.key.split_once(':').map_or(item.key.as_str(), |(_, rest)| rest)
}

/// The item of the project under a name of its own, after it was renamed.
fn under(item: &project::Item, prefix: &str, name: &str) -> Value {
    match item.key.split_once(':') {
        // A view and a schedule are found by their id, which does not change.
        Some(_) if matches!(item.kind, project::ItemKind::View | project::ItemKind::Schedule) => json!({ "item": item.key }),
        Some((kind, _)) => json!({ "item": format!("{kind}:{name}") }),
        None => json!({ "item": name }),
    }
}

/// The index of the floor an item names, found by its name.
fn level_index(cmd: &str, doc: &Drawing, item: &project::Item) -> Result<usize, EngineError> {
    doc.arch.levels.iter().position(|l| l.name == item.name).ok_or_else(|| bad(cmd, format!("`item`: no floor called `{}`", item.name)))
}

/// Whether a sheet or layout that is open is left before this kind is shown. A saved view that
/// belongs to a layout goes there as `view restore` does itself, so it is left out of the list.
fn leaves_the_sheet(kind: &project::ItemKind) -> bool {
    matches!(kind, project::ItemKind::Level | project::ItemKind::PlanView | project::ItemKind::View | project::ItemKind::Schedule)
}

/// Whether the drawing is shown in a sheet or a layout of its own.
fn in_a_sheet(s: &Session) -> bool {
    s.doc().is_ok_and(|d| d.active_layout.is_some())
}

/// Leave the sheet or layout that is open, so that what is opened shows in the plan.
fn leave_sheet(s: &mut Session) -> Result<(), EngineError> {
    if in_a_sheet(s) {
        run(s, "layout.set", &json!({ "name": "Model" }))?;
    }
    Ok(())
}

/// The corners of what an item shows, grown by five per cent of the longer side. `zoom.object` does
/// nothing for a view: it looks only among the drawing's entities.
fn corners(cmd: &str, doc: &Drawing, item: &project::Item) -> Result<([f64; 2], [f64; 2]), EngineError> {
    let [[x0, y0], [x1, y1]] = project_seen::bounds_of(doc, item).ok_or_else(|| bad(cmd, format!("`item`: {} has nothing to show", item.name)))?;
    let grow = (x1 - x0).abs().max((y1 - y0).abs()) * 0.05;
    Ok(([x0 - grow, y0 - grow], [x1 + grow, y1 + grow]))
}

/// `project.open {item}`: make one item of the project the shown one.
fn run_open(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    const CMD: &str = "project.open";
    let item = project::item_param(CMD, params)?;
    // The item is read before the first change, so a view or a schedule is looked at for what it
    // shows before the sheet that is open is left.
    if matches!(item.kind, project::ItemKind::View | project::ItemKind::Schedule) {
        let (first, second) = {
            let doc = s.doc()?;
            corners(CMD, &doc, &item)?
        };
        leave_sheet(s)?;
        // Nothing of the drawing changes here, so there is no undo step.
        run(s, "zoom.window", &json!({ "p1": first, "p2": second }))?;
        let doc = s.doc()?;
        return Ok(project::row_of(&doc, &item));
    }
    if leaves_the_sheet(&item.kind) {
        leave_sheet(s)?;
    }
    let (command, own) = match &item.kind {
        project::ItemKind::Level => {
            let index = {
                let doc = s.doc()?;
                level_index(CMD, &doc, &item)?
            };
            ("level.show", json!({ "level": index }))
        }
        project::ItemKind::PlanView => ("planview.open", json!({ "name": item.name })),
        project::ItemKind::Camera => ("camera.use", json!({ "name": item.name })),
        project::ItemKind::Sheet => ("sheet.open", json!({ "name": item.name })),
        project::ItemKind::Layout => ("layout.set", json!({ "name": item.name })),
        // A saved view is restored by the command that restores it, which goes to its own layout.
        project::ItemKind::Saved => ("view", json!({ "option": "restore", "name": item.name })),
    };
    run(s, command, &own)?;
    let doc = s.doc()?;
    Ok(project::row_of(&doc, &item))
}

/// `project.rename {item, name}`: give one item a name of its own.
fn run_rename(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    const CMD: &str = "project.rename";
    let item = project::item_param(CMD, params)?;
    let name = checked_name(CMD, params)?;
    if matches!(item.kind, project::ItemKind::Saved) {
        return Err(bad(CMD, "a saved view cannot be renamed: save it again under the new name"));
    }
    // A view, a schedule and a floor are looked for before the first change: their own commands do
    // not look for a name another of the kind already has.
    let taken = {
        let doc = s.doc()?;
        match &item.kind {
            project::ItemKind::View => doc.arch.views.iter().any(|v| v.name == name),
            project::ItemKind::Schedule => doc.arch.schedules.iter().any(|s| s.name == name),
            project::ItemKind::Level => doc.arch.levels.iter().any(|l| l.name == name),
            _ => false,
        }
    };
    if taken {
        return Err(bad(CMD, format!("`name`: another of these is called `{name}`")));
    }
    let (command, own) = match &item.kind {
        project::ItemKind::PlanView => ("planview.edit", json!({ "name": item.name, "rename": name })),
        project::ItemKind::Sheet => ("sheet.edit", json!({ "name": item.name, "rename": name })),
        project::ItemKind::Layout => ("layout.rename", json!({ "from": item.name, "to": name })),
        project::ItemKind::View => ("view.edit", json!({ "id": target_of(&item), "name": name })),
        project::ItemKind::Schedule => ("schedule.edit", json!({ "id": target_of(&item), "name": name })),
        project::ItemKind::Level => {
            let index = {
                let doc = s.doc()?;
                level_index(CMD, &doc, &item)?
            };
            ("level.edit", json!({ "level": index, "name": name }))
        }
        // The camera's own command does the renaming, so the sheets that show it and the active
        // camera follow its name.
        project::ItemKind::Camera => ("camera.edit", json!({ "name": item.name, "rename": name })),
        project::ItemKind::Saved => return Err(bad(CMD, "a saved view cannot be renamed: save it again under the new name")),
    };
    run(s, command, &own)?;
    // The pin follows the name, also when the command that ran did the renaming itself.
    {
        let mut doc = s.doc_mut()?;
        doc.arch.rename_pin(&item.name, &name);
    }
    let params = under(&item, "kind", &name);
    let item = project::item_param(CMD, &params)?;
    let doc = s.doc()?;
    Ok(json!({ "item": project::row_of(&doc, &item), "name": name }))
}

/// `project.delete {item}`: take one item out of the drawing.
fn run_delete(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    const CMD: &str = "project.delete";
    let item = project::item_param(CMD, params)?;
    let name = item.name.clone();
    let (command, own) = match &item.kind {
        project::ItemKind::Level => {
            let index = {
                let doc = s.doc()?;
                level_index(CMD, &doc, &item)?
            };
            ("level.delete", json!({ "level": index }))
        }
        project::ItemKind::PlanView => ("planview.delete", json!({ "name": item.name })),
        project::ItemKind::View => ("view.delete", json!({ "id": target_of(&item) })),
        project::ItemKind::Camera => ("camera.delete", json!({ "name": item.name })),
        project::ItemKind::Sheet => ("sheet.delete", json!({ "name": item.name })),
        project::ItemKind::Layout => ("layout.delete", json!({ "name": item.name })),
        project::ItemKind::Schedule => ("schedule.delete", json!({ "id": target_of(&item) })),
        project::ItemKind::Saved => ("view", json!({ "option": "delete", "names": [name] })),
    };
    // A refusal of the command of its own kind is passed on as it is.
    run(s, command, &own)?;
    Ok(json!({ "deleted": name }))
}
