//! `project.open`, `project.rename` and `project.delete` (phase 36): one command for any item of the project
//! browser ([`super::project`]). Each runs the command of the item's own kind through
//! [`crate::cmd::run_within`], inside the same undo step, and passes its refusal on. Every refusal of its own
//! comes before the first change.

use cadcraft_doc::Drawing;
use cadcraft_doc::arch::project::{ProjectKind, ProjectRef};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::project::{in_words, item_param, row_of};
use super::project_seen::bounds_of;
use crate::Session;
use crate::cmd::{CommandSpec, bad, run_within};
use crate::error::Result;

const OPEN: &str = "project.open";
const RENAME: &str = "project.rename";
const DELETE: &str = "project.delete";

/// The longest name an item is given.
const LONGEST: usize = 128;
/// How much more than a view or a schedule is shown round it, of its longer side.
const MARGIN: f64 = 0.05;

/// `project.open`, `project.rename` and `project.delete`.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(OPEN, "Open Project Item", run_open),
        CommandSpec::new(RENAME, "Rename Project Item", run_rename),
        CommandSpec::new(DELETE, "Delete Project Item", run_delete),
    ]
}

/// The number of a floor, by which its own commands know it.
fn level_of(item: &ProjectRef) -> u32 {
    item.key.parse().unwrap_or_default()
}

/// `project.open {item}`: show it.
fn run_open(s: &mut Session, params: &Value) -> Result<Value> {
    let d = s.doc()?;
    let item = item_param(OPEN, d, params)?;
    let (name, mut in_the_plan) = (item.key.as_str(), true);
    let (command, own) = match item.kind {
        ProjectKind::Level => ("level.show", json!({"level": level_of(&item)})),
        ProjectKind::Plan => ("planview.open", json!({"name": name})),
        ProjectKind::View | ProjectKind::Schedule => {
            let b = bounds_of(d, &item).ok_or_else(|| bad(OPEN, format!("`item`: {name} has nothing to show")))?;
            let more = MARGIN * b.width().max(b.height());
            let (a, c) = (b.min - Vec2::new(more, more), b.max + Vec2::new(more, more));
            ("zoom.window", json!({"p1": [a.x, a.y], "p2": [c.x, c.y]}))
        }
        ProjectKind::Saved => {
            // One of a layout goes there by itself.
            in_the_plan = d.views.iter().find(|v| v.name == name).is_some_and(|v| v.layout.is_none());
            ("view", json!({"option": "restore", "name": name}))
        }
        ProjectKind::Camera | ProjectKind::Sheet | ProjectKind::Layout => {
            in_the_plan = false;
            let of_its_kind = match item.kind {
                ProjectKind::Camera => "camera.use",
                ProjectKind::Sheet => "sheet.open",
                _ => "layout.set",
            };
            (of_its_kind, json!({"name": name}))
        }
    };
    if in_the_plan && s.layout_space().is_paper() {
        run_within(s, "layout.set", &json!({"name": "Model"}))?;
    }
    run_within(s, command, &own)?;
    Ok(row_of(s, &item))
}

/// Whether another one of the kind of `item` is called `name`, for the kinds whose own commands do not look.
fn taken(d: &Drawing, item: &ProjectRef, name: &str) -> bool {
    let same = |n: &str| n.trim().eq_ignore_ascii_case(name);
    let (arch, own) = (&d.arch, item.to_string());
    let other = |kind: ProjectKind, key: String| ProjectRef { kind, key }.to_string() != own;
    match item.kind {
        ProjectKind::View => arch.views.iter().any(|v| same(&v.name) && other(item.kind, cadcraft_doc::arch::view_label(v.id))),
        ProjectKind::Schedule => arch.schedules.iter().any(|v| same(&v.name) && other(item.kind, cadcraft_doc::arch::schedule_label(v.id))),
        ProjectKind::Level => arch.levels.iter().any(|v| same(&v.name) && other(item.kind, v.index.to_string())),
        _ => false,
    }
}

/// `project.rename {item, name}`.
fn run_rename(s: &mut Session, params: &Value) -> Result<Value> {
    let d = s.doc()?;
    let item = item_param(RENAME, d, params)?;
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    if !(1..=LONGEST).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(bad(RENAME, "`name` must hold 1 to 128 characters"));
    }
    if taken(d, &item, &name) {
        return Err(bad(RENAME, format!("`name`: another {} is called `{name}`", in_words(item.kind))));
    }
    let old = item.key.as_str();
    let (command, own) = match item.kind {
        ProjectKind::Plan => ("planview.edit", json!({"name": old, "rename": name})),
        ProjectKind::Sheet => ("sheet.edit", json!({"name": old, "rename": name})),
        ProjectKind::Camera => ("camera.edit", json!({"name": old, "rename": name})),
        ProjectKind::Layout => ("layout.rename", json!({"from": old, "to": name})),
        ProjectKind::View => ("view.edit", json!({"id": old, "name": name})),
        ProjectKind::Schedule => ("schedule.edit", json!({"id": old, "name": name})),
        ProjectKind::Level => ("level.edit", json!({"level": level_of(&item), "name": name})),
        ProjectKind::Saved => return Err(bad(RENAME, "`item`: a saved view cannot be renamed: save it again under the new name")),
    };
    run_within(s, command, &own)?;
    // Views, schedules and floors are known by what does not change.
    let by_name = !matches!(item.kind, ProjectKind::View | ProjectKind::Schedule | ProjectKind::Level);
    let now = ProjectRef { kind: item.kind, key: if by_name { name.clone() } else { item.key.clone() } };
    if by_name && s.doc()?.arch.project_pins.contains(&item.to_string()) {
        let doc = s.doc_mut()?;
        doc.arch.rename_pin(item.kind, &item.key, &name);
        doc.touch_arch();
    }
    Ok(json!({"item": now.to_string(), "name": name}))
}

/// `project.delete {item}`.
fn run_delete(s: &mut Session, params: &Value) -> Result<Value> {
    let item = item_param(DELETE, s.doc()?, params)?;
    let name = item.key.as_str();
    let (command, own) = match item.kind {
        ProjectKind::Level => ("level.delete", json!({"level": level_of(&item)})),
        ProjectKind::Plan => ("planview.delete", json!({"name": name})),
        ProjectKind::View => ("view.delete", json!({"id": name})),
        ProjectKind::Camera => ("camera.delete", json!({"name": name})),
        ProjectKind::Sheet => ("sheet.delete", json!({"name": name})),
        ProjectKind::Layout => ("layout.delete", json!({"name": name})),
        ProjectKind::Schedule => ("schedule.delete", json!({"id": name})),
        ProjectKind::Saved => ("view", json!({"option": "delete", "names": [name]})),
    };
    run_within(s, command, &own)?;
    Ok(json!({"deleted": item.to_string()}))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// A house of two floors with something of every kind.
    fn house() -> Session {
        crate::cmd::arch::sheet_camera::tests::ensure_renderer();
        let mut s = Session::new();
        for (c, p) in [
            ("wall", json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "thickness": 0.2, "height": 2.7})),
            ("roomdetect", json!({})),
            ("level", json!({"above": 0, "name": "Upper"})),
            ("planview", json!({"name": "Furniture", "open": false})),
            ("section", json!({"from": [4, -2], "to": [4, 8], "name": "Cut A"})),
            ("elevation", json!({"side": "south"})),
            ("camera", json!({"name": "Front", "kind": "orbit", "azimuth": 200})),
            ("camera", json!({"name": "Garden", "kind": "orbit", "azimuth": 20})),
            ("schedule", json!({"kind": "room", "at": [20, 0]})),
            ("sheet", json!({"name": "A1", "views": [{"view": "Furniture", "scale": 100}, {"camera": "Front", "width": 120}]})),
            ("view", json!({"option": "save", "name": "Corner"})),
        ] {
            s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"));
        }
        s
    }

    const EVERY: [(&str, &str); 8] = [
        ("plan:Furniture", "Beds"),
        ("camera:Front", "Street"),
        ("sheet:A1", "P1"),
        ("layout:Layout1", "Sketch"),
        ("view:v0", "Long cut"),
        ("schedule:sc0", "All rooms"),
        ("level:1", "First floor"),
        ("saved:Corner", "X"),
    ];

    fn rows(s: &mut Session) -> Vec<Value> {
        s.execute("project.list", &json!({})).unwrap()["items"].as_array().unwrap().clone()
    }

    fn active(s: &mut Session, item: &str) -> bool {
        rows(s).iter().any(|r| r["item"] == item && r["active"] == true)
    }

    fn act(s: &mut Session, command: &str, p: Value) -> Result<Value> {
        s.execute(command, &p)
    }

    #[test]
    fn every_kind_opens() {
        let mut s = house();
        for (item, _) in EVERY {
            let r = act(&mut s, OPEN, json!({"item": item})).unwrap_or_else(|e| panic!("{item}: {e}"));
            assert_eq!(r["item"], item);
            if ["plan", "camera", "sheet", "layout", "level"].contains(&item.split(':').next().unwrap()) {
                assert!(active(&mut s, item), "{item}: {r}");
            }
        }
        act(&mut s, OPEN, json!({"item": "sheet:A1"})).unwrap();
        let e = act(&mut s, OPEN, json!({"item": "plan:Nope"})).unwrap_err().to_string();
        assert!(e.contains("Nope") && active(&mut s, "sheet:A1"), "the sheet is not left for what is not there: {e}");
    }

    #[test]
    fn every_kind_but_a_saved_view_is_renamed() {
        let mut s = house();
        act(&mut s, "camera.use", json!({"name": "Front"})).unwrap();
        for (item, name) in EVERY {
            let r = act(&mut s, RENAME, json!({"item": item, "name": name}));
            if item == "saved:Corner" {
                assert!(r.unwrap_err().to_string().contains("saved view"));
                continue;
            }
            let (r, kind) = (r.unwrap_or_else(|e| panic!("{item}: {e}")), item.split(':').next().unwrap());
            let now = if ["view", "schedule", "level"].contains(&kind) { item.to_string() } else { format!("{kind}:{name}") };
            assert_eq!(r, json!({"item": now, "name": name}));
            assert!(rows(&mut s).iter().any(|r| r["item"] == now.as_str() && r["name"] == name), "{now}");
        }
        assert!(active(&mut s, "camera:Street"));
        let before = s.doc().unwrap().clone();
        for (item, name, word) in [
            ("view:v1", "Long cut", "another view"),
            ("level:0", "first floor", "another floor"),
            ("plan:Beds", " ", "`name`"),
            ("camera:Street", "Garden", "Garden"),
        ] {
            let e = act(&mut s, RENAME, json!({"item": item, "name": name})).unwrap_err().to_string();
            assert!(e.contains(word), "{item}: {e}");
            assert_eq!(*s.doc().unwrap(), before, "{item}: a refusal changes nothing");
        }
    }

    /// A camera keeps its sheet, its place and what was not saved of it when it is renamed.
    #[test]
    fn a_sheet_keeps_its_camera_when_that_is_renamed() {
        let mut s = house();
        act(&mut s, "camera.use", json!({"name": "Front"})).unwrap();
        act(&mut s, "camera.orbit", json!({"azimuthBy": 15})).unwrap();
        let mut want = s.doc().unwrap().arch.camera_by_name("Front").unwrap().clone();
        act(&mut s, RENAME, json!({"item": "camera:Front", "name": "Street"})).unwrap();
        want.name = "Street".into();
        want.saved.as_mut().unwrap().name = "Street".into();
        let arch = &s.doc().unwrap().arch;
        assert_eq!(arch.camera_by_name("Street"), Some(&want));
        assert_eq!(arch.active_camera.as_deref(), Some("Street"));
        let shows =
            |n: &str| arch.sheets[0].views.iter().any(|v| matches!(&v.source, cadcraft_doc::arch::SheetSource::Camera { name, .. } if name == n));
        assert!(shows("Street") && !shows("Front"));
    }

    #[test]
    fn a_section_opened_from_a_sheet_shows_in_the_plan() {
        let mut s = house();
        act(&mut s, OPEN, json!({"item": "sheet:A1"})).unwrap();
        act(&mut s, OPEN, json!({"item": "view:v0"})).unwrap();
        assert!(!s.layout_space().is_paper());
        let item = ProjectRef::parse("view:v0").unwrap();
        let (b, at) = (bounds_of(s.doc().unwrap(), &item).unwrap(), s.execute("view.get", &json!({})).unwrap());
        for (k, want) in [(0, (b.min.x + b.max.x) / 2.0), (1, (b.min.y + b.max.y) / 2.0)] {
            assert!((at["center"][k].as_f64().unwrap() - want).abs() < 1e-6, "{at}, {b:?}");
        }
        assert!(at["height"].as_f64().unwrap() > b.height());
    }

    /// (A saved view brings its layers back, which is a change.)
    #[test]
    fn opening_a_sheet_leaves_no_undo_step() {
        for item in ["sheet:A1", "layout:Layout1", "view:v0", "schedule:sc0"] {
            let mut s = house();
            act(&mut s, OPEN, json!({"item": item})).unwrap();
            s.undo().unwrap();
            assert!(rows(&mut s).iter().all(|r| r["item"] != "saved:Corner"), "{item}: what is undone is the step before, the saved view");
        }
    }

    #[test]
    fn every_kind_is_deleted_and_comes_back_with_one_undo() {
        for (item, _) in EVERY {
            let mut s = house();
            let r = act(&mut s, DELETE, json!({"item": item})).unwrap_or_else(|e| panic!("{item}: {e}"));
            assert_eq!(r, json!({"deleted": item}));
            assert!(rows(&mut s).iter().all(|r| r["item"] != item), "{item} is gone");
            s.execute("u", &json!({})).unwrap();
            assert!(rows(&mut s).iter().any(|r| r["item"] == item), "{item} is back");
        }
    }
}
