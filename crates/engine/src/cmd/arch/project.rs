//! The project browser's one list ([`project.list`]) and the helpers the other project commands
//! share with it.
//!
//! `project.list {}` reports every floor, plan view, view, camera, sheet, layout, schedule and saved
//! view of the drawing, each with the group it sits in, in the project browser's order. It reads
//! nothing it does not report and changes nothing, so it records no undo step.
//!
//! [`item_param`] reads the `item` parameter the other project commands take (`"plan:Floor Plan"`)
//! and [`row_of`] gives the row of the project browser for one of them.

use cadcraft_doc::arch::project::{ProjectGroup, ProjectItem, ProjectKind, ProjectRef, project_items};
use cadcraft_doc::{Drawing, Space};
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::{CommandSpec, bad};
use crate::error::Result;

const CMD: &str = "project.list";

/// Every group, in the order of the project browser.
const GROUPS: [ProjectGroup; 9] = [
    ProjectGroup::Pinned,
    ProjectGroup::Floors,
    ProjectGroup::Plans,
    ProjectGroup::Views,
    ProjectGroup::Cameras,
    ProjectGroup::Sheets,
    ProjectGroup::Schedules,
    ProjectGroup::Framing,
    ProjectGroup::Saved,
];

/// The command specs of the project browser: `project.list`.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new(CMD, "List Project Items", run_list).noundo()]
}

/// The kind of an item as a refusal names it.
pub(super) fn in_words(kind: ProjectKind) -> &'static str {
    match kind {
        ProjectKind::Level => "floor",
        ProjectKind::Plan => "plan view",
        ProjectKind::View => "view",
        ProjectKind::Camera => "camera",
        ProjectKind::Sheet => "sheet",
        ProjectKind::Layout => "layout",
        ProjectKind::Schedule => "schedule",
        ProjectKind::Saved => "saved view",
    }
}

/// The row of one item.
fn row_json(i: &ProjectItem) -> Value {
    json!({
        "item": i.item.to_string(),
        "group": i.group.key(),
        "kind": i.item.kind.key(),
        "name": i.name,
        "note": i.note,
        "level": i.level,
        "open": i.open,
        "active": i.active,
        "pinned": i.pinned,
    })
}

/// `project.list {}`: what the project browser lists, and the groups with their counts.
fn run_list(s: &mut Session, _p: &Value) -> Result<Value> {
    let listed = project_items(&*s.doc()?, &s.layout_space());
    let count = |g: ProjectGroup| listed.iter().filter(|i| i.group == g).count();
    let groups: Vec<Value> = GROUPS.iter().map(|g| json!({"group": g.key(), "name": g.name(), "count": count(*g)})).collect();
    Ok(json!({"items": listed.iter().map(row_json).collect::<Vec<_>>(), "groups": groups}))
}

/// The `item` parameter of a project command, `{"item": "plan:Floor Plan"}`, with its key as the drawing spells it.
/// What is no name of an item, or of one that is not in the drawing, is refused.
pub(super) fn item_param(cmd: &str, d: &Drawing, p: &Value) -> Result<ProjectRef> {
    item_under(cmd, d, p, "item")
}

/// The same under another name than `item`.
pub(super) fn item_under(cmd: &str, d: &Drawing, p: &Value, key: &str) -> Result<ProjectRef> {
    let asked = p.get(key).and_then(Value::as_str).and_then(|t| ProjectRef::parse(t.trim()));
    let asked = asked.ok_or_else(|| bad(cmd, format!("`{key}` must be a name from project.list, such as plan:Floor Plan")))?;
    let same = |i: &ProjectRef| i.kind == asked.kind && i.key.trim().eq_ignore_ascii_case(asked.key.trim());
    let found = project_items(d, &Space::Model).into_iter().map(|i| i.item).find(same);
    found.ok_or_else(|| bad(cmd, format!("`{key}`: there is no {} `{}`", in_words(asked.kind), asked.key.trim())))
}

/// The row of `item`, as the other project commands report it.
pub(super) fn row_of(s: &Session, item: &ProjectRef) -> Value {
    let Ok(d) = s.doc() else { return json!({}) };
    let rows = project_items(&d, &s.layout_space());
    rows.iter().find(|i| i.item == *item).map_or_else(|| json!({"item": item.to_string()}), row_json)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    /// A square house with rooms, so plan views, sheets and cameras all have something to show.
    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]]})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    /// The names the project browser lists under one item prefix, in its order.
    fn listed(s: &mut Session, prefix: &str) -> Vec<String> {
        s.execute("project.list", &json!({})).unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["item"].as_str().is_some_and(|i| i.starts_with(prefix)))
            .map(|r| r["name"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The names the project browser lists in one group, in its order. The sheets are those of
    /// their own group: a layout of the drawing is in the group of the layouts.
    fn in_group(s: &mut Session, group: &str) -> Vec<String> {
        s.execute("project.list", &json!({})).unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["group"].as_str() == Some(group))
            .map(|r| r["name"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The names a group's own list command gives, in its order.
    fn own(s: &mut Session, cmd: &str) -> Vec<String> {
        let r = s.execute(cmd, &json!({})).unwrap();
        let key = match cmd {
            "planview.list" => "planViews",
            "sheet.list" => "sheets",
            _ => "cameras",
        };
        r[key].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap_or_default().to_string()).collect()
    }

    /// What the project browser lists is what the old list commands list.
    #[test]
    fn the_list_has_what_the_old_lists_have() {
        let mut s = house();
        s.execute("elevation", &json!({"side": "south"})).unwrap();
        s.execute("camera", &json!({"name": "Front", "kind": "orbit", "azimuth": 0.0})).unwrap();
        s.execute("sheet", &json!({"name": "Cover", "views": [{"view": "Floor Plan", "scale": 100}]})).unwrap();
        let p = s.execute("project.list", &json!({})).unwrap();
        assert!(!p["items"].as_array().unwrap().is_empty(), "{p}");
        for group in ["pinned", "floors", "plans", "views", "cameras", "sheets", "schedules", "framing", "saved"] {
            assert!(p["groups"].as_array().unwrap().iter().any(|g| g["group"].as_str() == Some(group)), "no group `{group}` in {p}");
        }
        let plans: Vec<String> = p["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["item"].as_str().is_some_and(|i| i.starts_with("plan:")))
            .map(|r| r["name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(plans, own(&mut s, "planview.list"), "the plan views are the same, in the same order");
        // The group also holds the drawing's own layouts, which are no sheet, so what is judged is that the
        // sheets `sheet.list` names are those of the group, in the order the group lists them.
        let sheets = own(&mut s, "sheet.list");
        let group = in_group(&mut s, "sheets");
        assert!(!sheets.is_empty() && group.iter().zip(sheets.iter()).all(|(g, sh)| g == sh), "{group:?} against {sheets:?}");
        assert_eq!(listed(&mut s, "camera:"), own(&mut s, "camera.list"), "the cameras are the same, in the same order");
    }

    /// A change to the drawing is a change in the list: a plan view, a camera and a sheet join it,
    /// and leaving again takes them out.
    #[test]
    fn the_list_follows_every_change() {
        let mut s = house();
        let before = listed(&mut s, "plan:");
        s.execute("planview", &json!({"name": "My Plan", "open": false})).unwrap();
        assert_eq!(listed(&mut s, "plan:").len(), before.len() + 1);
        assert!(listed(&mut s, "plan:").contains(&"My Plan".to_string()));
        s.execute("planview.delete", &json!({"name": "My Plan"})).unwrap();
        assert_eq!(listed(&mut s, "plan:"), before, "a deleted plan view leaves the list");

        s.execute("camera", &json!({"name": "Side", "kind": "orbit", "azimuth": 30.0})).unwrap();
        assert!(listed(&mut s, "camera:").contains(&"Side".to_string()));
        s.execute("camera.delete", &json!({"name": "Side"})).unwrap();
        assert!(!listed(&mut s, "camera:").contains(&"Side".to_string()));

        s.execute("sheet", &json!({"name": "A-1", "views": [{"view": "Floor Plan", "scale": 100}]})).unwrap();
        assert!(listed(&mut s, "sheet:").contains(&"A-1".to_string()));
        s.execute("sheet.delete", &json!({"name": "A-1"})).unwrap();
        assert!(!listed(&mut s, "sheet:").contains(&"A-1".to_string()));

        // The groups are all there whatever the drawing holds, counts included.
        let g = s.execute("project.list", &json!({})).unwrap()["groups"].as_array().unwrap().clone();
        assert_eq!(g.len(), 9, "{g:?}");
        assert!(g.iter().any(|x| x["count"].as_u64() == Some(0)), "an empty group is listed too: {g:?}");
    }

    /// Opening a sheet shows the sheet, not the plan under it, so the plan is no longer the active
    /// one in the list and the sheet is open.
    #[test]
    fn a_sheet_open_makes_the_plan_under_it_inactive() {
        let mut s = house();
        s.execute("sheet", &json!({"name": "Plans", "views": [{"view": "Floor Plan", "scale": 100}]})).unwrap();
        s.execute("planview.open", &json!({"name": "Floor Plan"})).unwrap();
        let row = |s: &mut Session, item: &str| {
            s.execute("project.list", &json!({})).unwrap()["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["item"].as_str() == Some(item))
                .cloned()
                .unwrap_or_else(|| panic!("no row for {item}"))
        };
        assert!(row(&mut s, "plan:Floor Plan")["active"].as_bool().unwrap(), "the open plan view is active");
        assert!(!row(&mut s, "sheet:Plans")["open"].as_bool().unwrap(), "the sheet is not open yet");
        s.execute("sheet.open", &json!({"name": "Plans"})).unwrap();
        assert!(!row(&mut s, "plan:Floor Plan")["active"].as_bool().unwrap(), "opening the sheet takes the plan out of active");
        assert!(row(&mut s, "sheet:Plans")["open"].as_bool().unwrap(), "the sheet is open");
    }

    /// A value that is not a name, a kind that is not known, or a name that is not in the drawing is
    /// refused, naming the parameter.
    #[test]
    fn an_unknown_item_is_named() {
        let s = house();
        let d = s.doc().unwrap();
        for item in ["nonsense:Floor Plan", ":", "plan:", "plan :"] {
            let e = item_param("project.open", &d, &json!({"item": item})).unwrap_err().to_string();
            assert!(e.contains("`item`"), "{item}: {e}");
        }
        let e = item_param("project.open", &d, &json!({"item": 5})).unwrap_err().to_string();
        assert!(e.contains("`item` must be a name from project.list"), "{e}");
        let e = item_param("project.open", &d, &json!({})).unwrap_err().to_string();
        assert!(e.contains("`item`"), "{e}");
        let e = item_param("project.open", &d, &json!({"item": "plan:Nope"})).unwrap_err().to_string();
        assert!(e.contains("there is no plan view `Nope`"), "{e}");
        let e = item_param("project.open", &d, &json!({"item": "camera:Nope"})).unwrap_err().to_string();
        assert!(e.contains("there is no camera `Nope`"), "{e}");
        let ok = item_param("project.open", &d, &json!({"item": "plan:Floor Plan"})).unwrap();
        assert_eq!(ok.to_string(), "plan:Floor Plan");
    }
}
