//! The project browser's one list ([`project.list`]) and the helpers the other project commands
//! share with it.
//!
//! `project.list {}` reports every floor, plan view, view, camera, sheet, layout, schedule and saved
//! view of the drawing, each with the group it sits in, in the project browser's order. It reads
//! nothing it does not report and changes nothing, so it records no undo step.
//!
//! [`item_param`] reads the `item` parameter the other project commands take (`"plan:Floor Plan"`)
//! and [`row_of`] gives the row of the project browser for one of them.

use cadcraft_doc::{Drawing, Space};
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::{CommandSpec, bad};
use crate::error::Result;

const CMD: &str = "project.list";

/// The command specs of the project browser: `project.list`.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new(CMD, "List Project Items", run_list).noundo()]
}

/// An item of the project browser: its own name for it, such as `"plan:Floor Plan"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProjectRef {
    item: String,
}

impl ProjectRef {
    /// The string this item is named by.
    pub fn as_str(&self) -> &str {
        &self.item
    }
}

/// The words of an item's kind, as a refusal names it. The words a `kind:` prefix may take.
fn kind_in_words(prefix: &str) -> Option<&'static str> {
    Some(match prefix.to_ascii_lowercase().as_str() {
        "floor" | "plan" | "planview" => "floor",
        "plan-view" | "planview-item" => "plan view",
        "view" => "view",
        "camera" => "camera",
        "sheet" => "sheet",
        "layout" => "layout",
        "schedule" => "schedule",
        "saved" | "savedview" | "saved-view" => "saved view",
        _ => return None,
    })
}

/// The rows of the project browser for the drawing as it is in `s`.
fn rows(s: &Session) -> Vec<Value> {
    let Ok(d) = s.doc() else { return Vec::new() };
    let space: Space = s.layout_space();
    cadcraft_doc::arch::project::project_items(&d, &space).iter().map(row_json).collect()
}

/// The prefix an item's name is written with, such as `"plan:"`.
fn item_prefix(group: &'static str) -> &'static str {
    match group {
        "floors" => "floor",
        "plans" | "framing" => "plan",
        "views" => "view",
        "cameras" => "camera",
        "sheets" => "sheet",
        "layouts" => "layout",
        "schedules" => "schedule",
        "savedViews" => "saved",
        _ => "item",
    }
}

/// The name the project browser gives an item: the prefix of its group and its own name, such as
/// `"plan:Floor Plan"`. Every reader of a project command goes by this one function.
fn item_name(item: &cadcraft_doc::arch::project::ProjectItem) -> String {
    format!("{}:{}", item_prefix(group_key(item.group)), item.name.trim())
}

/// The row of the project browser of one item.
fn row_json(item: &cadcraft_doc::arch::project::ProjectItem) -> Value {
    json!({
        "item": item_name(item),
        "group": group_key(item.group),
        "kind": format!("{:?}", item.item.kind),
        "name": item.name,
        "note": item.note,
        "level": item.level,
        "open": item.open,
        "active": item.active,
        "pinned": item.pinned,
    })
}

/// `project.list {}`: what the project browser lists, and the groups with their counts.
fn run_list(s: &mut Session, _p: &Value) -> Result<Value> {
    let Ok(d) = s.doc() else { return Ok(json!({"items": [], "groups": []})) };
    let space: Space = s.layout_space();
    let listed = cadcraft_doc::arch::project::project_items(&d, &space);
    let items: Vec<Value> = listed.iter().map(row_json).collect();
    let groups = group_rows(&listed);
    Ok(json!({"items": items, "groups": groups}))
}

/// The `item` parameter of a project command: `{"item": "plan:Floor Plan"}`. A value that is not a
/// string, a kind that is not known, or an item that is not in the drawing is refused, naming the
/// parameter and, for one that is not there, the kind and the name.
pub(super) fn item_param(cmd: &str, d: &Drawing, p: &Value) -> Result<ProjectRef> {
    let Some(v) = p.get("item") else { return Err(bad(cmd, "`item` is required")) };
    let text = v.as_str().ok_or_else(|| bad(cmd, "`item` must be a name from project.list, such as plan:Floor Plan"))?;
    let text = text.trim();
    let (prefix, name) = text.split_once(':').ok_or_else(|| bad(cmd, "`item` must be a name from project.list, such as plan:Floor Plan"))?;
    let name = name.trim();
    let words = kind_in_words(prefix.trim()).ok_or_else(|| bad(cmd, "`item` must be a name from project.list, such as plan:Floor Plan"))?;
    if name.is_empty() {
        return Err(bad(cmd, "`item` must be a name from project.list, such as plan:Floor Plan"));
    }
    let item = ProjectRef { item: text.to_string() };
    if !present(d, &item) {
        return Err(bad(cmd, format!("`item`: there is no {words} `{name}`")));
    }
    Ok(item)
}

/// Whether the project browser holds `item`, by the name it gives it.
fn present(d: &Drawing, item: &ProjectRef) -> bool {
    let space: Space = Space::Model;
    cadcraft_doc::arch::project::project_items(d, &space).iter().any(|i| same(&item_name(i), item.as_str()))
}

/// Two names of the project browser that are the same item: the same, whatever the case.
fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The row of the project browser of `item`, as the other project commands report it.
pub(super) fn row_of(s: &Session, item: &ProjectRef) -> Value {
    let Ok(d) = s.doc() else { return json!({}) };
    let space: Space = s.layout_space();
    cadcraft_doc::arch::project::project_items(&d, &space)
        .iter()
        .map(row_json)
        .find(|row| row.get("item").and_then(Value::as_str) == Some(item.as_str()))
        .unwrap_or_else(|| json!({"item": item.as_str()}))
}

const GROUP_ROWS: [(&str, &str); 9] = [
    ("floors", "Floors"),
    ("plans", "Plan Views"),
    ("framing", "Framing Plans"),
    ("views", "Views"),
    ("cameras", "Cameras"),
    ("sheets", "Sheets"),
    ("layouts", "Layouts"),
    ("schedules", "Schedules"),
    ("savedViews", "Saved Views"),
];

/// The project browser's JSON key for a group.
fn group_key(group: cadcraft_doc::arch::project::ProjectGroup) -> &'static str {
    let debug = format!("{group:?}");
    match debug.as_str() {
        "Floors" | "Floor" => "floors",
        "Plans" | "PlanViews" | "Plan" => "plans",
        "Framing" => "framing",
        "Views" => "views",
        "Cameras" => "cameras",
        "Sheets" => "sheets",
        "Layouts" => "layouts",
        "Schedules" => "schedules",
        "SavedViews" | "Saved" => "savedViews",
        _ => "other",
    }
}

/// The group summary for `items`: every group, in the project browser's order, with its count.
fn group_rows(items: &[cadcraft_doc::arch::project::ProjectItem]) -> Vec<Value> {
    let mut counts = [0_usize; GROUP_ROWS.len()];
    for item in items {
        if let Some(at) = GROUP_ROWS.iter().position(|(group, _)| group_key(item.group) == *group) {
            counts[at] += 1;
        }
    }
    GROUP_ROWS.iter().zip(counts).map(|((group, name), count)| json!({"group": group, "name": name, "count": count})).collect()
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
        for group in ["floors", "plans", "framing", "views", "cameras", "sheets", "layouts", "schedules", "savedViews"] {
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
        assert!(e.contains("there is no floor `Nope`"), "{e}");
        let e = item_param("project.open", &d, &json!({"item": "camera:Nope"})).unwrap_err().to_string();
        assert!(e.contains("there is no camera `Nope`"), "{e}");
        let ok = item_param("project.open", &d, &json!({"item": "plan:Floor Plan"})).unwrap();
        assert_eq!(ok.as_str(), "plan:Floor Plan");
    }
}
