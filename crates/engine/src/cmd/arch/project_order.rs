//! `project.order` and `project.pin`: the order of what the project browser lists, and what stands at its top; and the
//! pins of things that other commands rename or delete ([`settle`]).
//!
//! The order of a group is that of the drawing's own list of such things. Everything that refers to one of them does
//! so by its name or its id, never by its place in the list, so moving one breaks nothing. The places looked up here
//! are used at once and never stored.

use std::sync::Arc;

use cadcraft_doc::arch::project::{ProjectGroup, ProjectItem, ProjectKind, ProjectRef, project_items};
use cadcraft_doc::arch::{ArchModel, PlanKind, schedule_label, view_label};
use cadcraft_doc::{Drawing, Space};
use serde_json::{Value, json};

use super::project::{item_param, item_under, row_of};
use crate::cmd::{CommandSpec, bad, run_within};
use crate::{Result, Session};

const ORDER: &str = "project.order";
const PIN: &str = "project.pin";

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new(ORDER, "Order Project Item", run_order), CommandSpec::new(PIN, "Pin Project Item", run_pin)]
}

/// The row of `item`, which is in the drawing.
fn listed(d: &Drawing, item: &ProjectRef) -> Option<ProjectItem> {
    project_items(d, &Space::Model).into_iter().find(|i| i.item == *item)
}

/// `list` with the one at `from` put directly before the one at `before`, or behind the last one that is `like` it.
/// `None` when that is where it stands.
fn moved<T: Clone>(list: &[T], from: usize, before: Option<usize>, like: impl Fn(&T) -> bool) -> Option<Vec<T>> {
    let to = match before {
        // Counted after it is taken out.
        Some(at) if at > from => at - 1,
        Some(at) => at,
        None => list.iter().rposition(like)?,
    };
    if to == from {
        return None;
    }
    let mut out = list.to_vec();
    let one = out.remove(from);
    out.insert(to, one);
    Some(out)
}

/// The same for a list whose things are told apart by `key`.
fn reordered<T: Clone>(
    list: &[T],
    key: impl Fn(&T) -> String,
    (item, before): (&ProjectRef, Option<&ProjectRef>),
    like: impl Fn(&T, &T) -> bool,
) -> Option<Vec<T>> {
    let place = |of: &ProjectRef| list.iter().position(|x| key(x) == of.key);
    let from = place(item)?;
    let one = list.get(from)?;
    moved(list, from, before.and_then(place), |x| like(x, one))
}

fn run_order(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let item = item_param(ORDER, d, p)?;
    let before = p.get("before").filter(|v| !v.is_null()).map(|_| item_under(ORDER, d, p, "before")).transpose()?;
    if item.kind == ProjectKind::Level {
        return Err(bad(ORDER, "`item`: floors stand in the order of their height"));
    }
    let row = |of: &ProjectRef, key: &str| listed(d, of).ok_or_else(|| bad(ORDER, format!("`{key}`: {of} is not in the list")));
    let one = row(&item, "item")?;
    if let Some(before) = &before {
        may_stand_before(&one, &row(before, "before")?).map_err(|why| bad(ORDER, format!("`before`: {why}")))?;
    }
    let to = (&item, before.as_ref());
    let arch = &d.arch;
    if one.pinned {
        let pin = |p: &String| ProjectRef::parse(p).map_or_else(String::new, |r| r.to_string());
        let (one, next) = (item.to_string(), before.as_ref().map(ToString::to_string));
        let place = |of: &str| arch.project_pins.iter().position(|p| pin(p) == of);
        if let Some(pins) = place(&one).and_then(|from| moved(&arch.project_pins, from, next.as_deref().and_then(place), |_| true)) {
            s.doc_mut()?.arch.project_pins = pins;
        }
        return Ok(row_of(s, &item));
    }
    match item.kind {
        ProjectKind::Plan => {
            let same =
                |a: &cadcraft_doc::arch::PlanView, b: &cadcraft_doc::arch::PlanView| (a.kind == PlanKind::Framing) == (b.kind == PlanKind::Framing);
            if let Some(list) = reordered(&arch.plan_views, |v| v.name.clone(), to, same) {
                s.doc_mut()?.arch.plan_views = list;
            }
        }
        ProjectKind::View => {
            if let Some(list) = reordered(&arch.views, |v| view_label(v.id), to, |a, b| a.framing == b.framing) {
                s.doc_mut()?.arch.views = list;
            }
        }
        ProjectKind::Camera => {
            if let Some(list) = reordered(&arch.cameras, |c| c.name.clone(), to, |_, _| true) {
                s.doc_mut()?.arch.cameras = list;
            }
        }
        ProjectKind::Schedule => {
            if let Some(list) = reordered(&arch.schedules, |x| schedule_label(x.id), to, |_, _| true) {
                s.doc_mut()?.arch.schedules = list;
            }
        }
        ProjectKind::Saved => {
            if let Some(list) = reordered(&d.views, |v| v.name.clone(), to, |_, _| true) {
                s.doc_mut()?.views = list;
            }
        }
        ProjectKind::Sheet => {
            // Its tab goes with it.
            let names: Vec<String> = arch.sheets.iter().map(|x| x.name.clone()).collect();
            let place = reordered(&names, Clone::clone, to, |_, _| true).and_then(|list| list.iter().position(|n| *n == item.key));
            if let Some(place) = place {
                run_within(s, "sheet.edit", &json!({ "name": item.key, "order": place }))?;
            }
        }
        ProjectKind::Layout => order_layouts(s, to)?,
        ProjectKind::Level => {}
    }
    Ok(row_of(s, &item))
}

/// Why `item` cannot stand directly before `next`.
fn may_stand_before(item: &ProjectItem, next: &ProjectItem) -> std::result::Result<(), String> {
    let (one, other) = (&item.item, &next.item);
    if item.pinned != next.pinned {
        let (is, not) = if item.pinned { (one, other) } else { (other, one) };
        return Err(format!("{is} is pinned and {not} is not"));
    }
    if item.pinned {
        return Ok(());
    }
    if (one.kind, other.kind) == (ProjectKind::Layout, ProjectKind::Sheet) {
        return Err(format!("sheets stand before layouts: {one} cannot go before {other}"));
    }
    if item.group != next.group {
        return Err(format!("{other} is in another group than {one}"));
    }
    if one.kind != other.kind {
        return Err(format!("{other} is not of the kind of {one}"));
    }
    Ok(())
}

/// The layouts that are no sheet, by their places in the drawing's list, in the order of their tabs.
fn own_layouts(d: &Drawing) -> Vec<usize> {
    let is_sheet = |name: &str| d.arch.sheets.iter().any(|x| x.name.eq_ignore_ascii_case(name));
    let mut out: Vec<usize> = d.layouts.iter().enumerate().filter(|(_, l)| !is_sheet(&l.name)).map(|(i, _)| i).collect();
    out.sort_by_key(|i| d.layouts[*i].tab_order);
    out
}

/// The layouts that are no sheet stand in the new order, each on a tab of its own above the tabs of the
/// sheets: a sheet keeps its own tab, and no plain layout takes one that would sort it among them.
fn order_layouts(s: &mut Session, to: (&ProjectRef, Option<&ProjectRef>)) -> Result<()> {
    let d = s.doc()?;
    let now = own_layouts(d);
    let Some(list) = reordered(&now, |i| d.layouts[*i].name.clone(), to, |_, _| true) else { return Ok(()) };
    // The highest tab of the sheets, so that every layout below stands behind them and no two tie.
    let mut tab = d
        .layouts
        .iter()
        .filter(|l| d.arch.sheets.iter().any(|x| x.name.eq_ignore_ascii_case(&l.name)))
        .map(|l| l.tab_order)
        .fold(0, |top, t| top.max(t))
        .saturating_add(1);
    let d = s.doc_mut()?;
    for i in list {
        d.layouts[i].tab_order = tab;
        tab = tab.saturating_add(1);
    }
    Ok(())
}

fn run_pin(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let item = item_param(PIN, d, p)?;
    let on = match p.get("on").filter(|v| !v.is_null()) {
        None => true,
        Some(v) => v.as_bool().ok_or_else(|| bad(PIN, "`on` must be true or false"))?,
    };
    if item.kind == ProjectKind::Level {
        return Err(bad(PIN, "`item`: floors are at the top anyway: they are not pinned"));
    }
    if listed(d, &item).is_some_and(|i| i.pinned) != on {
        if on && d.arch.project_pins.len() >= ArchModel::MAX_PINS {
            return Err(bad(PIN, format!("`item`: a drawing has at most {} pins", ArchModel::MAX_PINS)));
        }
        let pins = &mut s.doc_mut()?.arch.project_pins;
        let pin = item.to_string();
        if on { pins.push(pin) } else { pins.retain(|p| *p != pin) }
    }
    Ok(row_of(s, &item))
}

/// The keys of everything of `kind`, in the order of the drawing's own list.
fn keys(d: &Drawing, kind: ProjectKind) -> Vec<String> {
    let arch = &d.arch;
    match kind {
        ProjectKind::Level => arch.levels.iter().map(|l| l.index.to_string()).collect(),
        ProjectKind::Plan => arch.plan_views.iter().map(|v| v.name.clone()).collect(),
        ProjectKind::View => arch.views.iter().map(|v| view_label(v.id)).collect(),
        ProjectKind::Camera => arch.cameras.iter().map(|c| c.name.clone()).collect(),
        ProjectKind::Sheet => arch.sheets.iter().map(|x| x.name.clone()).collect(),
        // By their places in the list: a renamed one keeps that, whatever its tab.
        ProjectKind::Layout => {
            d.layouts.iter().map(|l| l.name.clone()).filter(|n| !arch.sheets.iter().any(|x| x.name.eq_ignore_ascii_case(n))).collect()
        }
        ProjectKind::Schedule => arch.schedules.iter().map(|x| schedule_label(x.id)).collect(),
        ProjectKind::Saved => d.views.iter().map(|v| v.name.clone()).collect(),
    }
}

/// What `pin` is called after a command: itself, its new name, or nothing when what it was on is gone.
fn follows(pin: &ProjectRef, before: Option<&Drawing>, now: &Drawing) -> Option<ProjectRef> {
    let names = keys(now, pin.kind);
    let called = |key: &String| Some(ProjectRef { kind: pin.kind, key: key.clone() });
    if names.contains(&pin.key) {
        return Some(pin.clone());
    }
    if let Some(same) = names.iter().find(|n| n.eq_ignore_ascii_case(&pin.key)) {
        return called(same);
    }
    // A view and a schedule are called by their ids, which no command changes.
    if matches!(pin.kind, ProjectKind::View | ProjectKind::Schedule | ProjectKind::Level) {
        return None;
    }
    let old = keys(before?, pin.kind);
    let new = names.get(old.iter().position(|n| *n == pin.key)?)?;
    // In its place in a list as long as before stands one that was not there: it has got another name.
    if old.len() == names.len() && !old.contains(new) { called(new) } else { None }
}

/// After every command: a pin on something that was renamed gets the new name, one on something that is gone goes.
pub(crate) fn settle(s: &mut Session, before: Option<&Arc<Drawing>>) {
    let Ok(now) = s.doc() else { return };
    if now.arch.project_pins.is_empty() {
        return;
    }
    let one = |text: &String| match ProjectRef::parse(text) {
        Some(pin) => follows(&pin, before.map(|b| &**b), now).map(|r| r.to_string()),
        None => None,
    };
    let pins: Vec<String> = now.arch.project_pins.iter().filter_map(one).collect();
    if pins != now.arch.project_pins
        && let Ok(d) = s.doc_mut()
    {
        d.arch.project_pins = pins;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    /// A house with plan views, cameras, two sheets, two layouts and a schedule.
    fn house() -> Session {
        let mut s = Session::new();
        for (id, p) in [
            ("wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true })),
            ("roomdetect", json!({})),
            ("planview", json!({ "name": "Alpha", "open": false })),
            ("planview", json!({ "name": "Beta", "open": false })),
            ("camera", json!({ "name": "Side", "kind": "full", "eye": [1, 1, 2], "target": [0, 0, 1] })),
            ("camera", json!({ "name": "Back", "kind": "full", "eye": [1, 9, 2], "target": [0, 0, 1] })),
            ("sheet", json!({ "name": "A1", "camera": "Side" })),
            ("sheet", json!({ "name": "A2", "camera": "Back" })),
        ] {
            s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        s
    }

    fn items(s: &mut Session, start: &str) -> Vec<String> {
        let r = s.execute("project.list", &json!({})).unwrap();
        let all = r["items"].as_array().unwrap().iter().map(|i| i["item"].as_str().unwrap().to_string());
        all.filter(|i| i.starts_with(start)).collect()
    }

    fn order(s: &mut Session, item: &str, before: Option<&str>) -> Value {
        s.execute(ORDER, &json!({ "item": item, "before": before })).unwrap_or_else(|e| panic!("{item}: {e}"))
    }

    fn pins(s: &Session) -> Vec<String> {
        s.doc().unwrap().arch.project_pins.clone()
    }

    #[test]
    fn an_item_goes_before_another_of_its_group() {
        let mut s = house();
        for (start, one, next) in
            [("plan:", "plan:Beta", "plan:Alpha"), ("camera:", "camera:Back", "camera:Side"), ("sheet:", "sheet:A2", "sheet:A1")]
        {
            let was = items(&mut s, start);
            let r = order(&mut s, one, Some(next));
            assert_eq!(r["item"], one);
            let now = items(&mut s, start);
            let at = |list: &[String], of: &str| list.iter().position(|i| i == of).unwrap();
            assert_eq!(at(&now, one) + 1, at(&now, next), "{now:?}");
            // Where it is already: no step to undo.
            let here = s.doc().unwrap().arch.clone();
            order(&mut s, one, Some(next));
            order(&mut s, one, Some(one));
            s.execute("undo", &json!({})).unwrap();
            assert_ne!(s.doc().unwrap().arch, here);
            assert_eq!(items(&mut s, start), was);
        }
        // To the end of its own group: the framing plans behind it stay where they are.
        s.execute("framing", &json!({ "enabled": true })).unwrap();
        s.execute("framing.plan", &json!({})).unwrap();
        s.execute("planview", &json!({ "name": "Gamma", "open": false })).unwrap();
        order(&mut s, "plan:Alpha", None);
        let r = s.execute("project.list", &json!({})).unwrap();
        let plans: Vec<&str> = r["items"].as_array().unwrap().iter().filter(|i| i["group"] == "plans").map(|i| i["item"].as_str().unwrap()).collect();
        assert_eq!(plans.last(), Some(&"plan:Alpha"), "{plans:?}");
    }

    #[test]
    fn floors_and_other_groups_are_refused() {
        let mut s = house();
        let layout = items(&mut s, "layout:").first().cloned().unwrap();
        s.execute(PIN, &json!({ "item": "plan:Beta" })).unwrap();
        for (item, before, words) in [
            ("level:0", "level:0", "floors stand in the order of their height"),
            ("camera:Side", "plan:Alpha", "`before`: plan:Alpha is in another group than camera:Side"),
            (layout.as_str(), "sheet:A1", "sheets stand before layouts"),
            ("sheet:A1", layout.as_str(), "is not of the kind of sheet:A1"),
            ("plan:Alpha", "plan:Beta", "plan:Beta is pinned and plan:Alpha is not"),
            ("plan:Alpha", "plan:Nope", "`before`: there is no"),
            ("plan:Nope", "plan:Alpha", "`item`: there is no"),
        ] {
            let e = s.execute(ORDER, &json!({ "item": item, "before": before })).unwrap_err().to_string();
            assert!(e.contains(words), "{item} before {before}: {e}");
        }
        let e = s.execute(PIN, &json!({ "item": "level:0" })).unwrap_err().to_string();
        assert!(e.contains("floors are at the top anyway"), "{e}");
    }

    #[test]
    fn a_pin_follows_a_rename_by_the_old_command() {
        let mut s = house();
        for item in ["plan:Alpha", "sheet:A1", "camera:Side", "plan:Beta"] {
            s.execute(PIN, &json!({ "item": item })).unwrap();
            s.execute(PIN, &json!({ "item": item })).unwrap();
        }
        s.execute("planview.edit", &json!({ "name": "Alpha", "rename": "Other" })).unwrap();
        s.execute("sheet.edit", &json!({ "name": "A1", "rename": "P1" })).unwrap();
        s.execute("camera.edit", &json!({ "name": "Side", "rename": "Street" })).unwrap();
        // Only its letters change.
        s.execute("planview.edit", &json!({ "name": "Beta", "rename": "BETA" })).unwrap();
        let want = ["plan:Other", "sheet:P1", "camera:Street", "plan:BETA"];
        assert_eq!(pins(&s), want);
        assert_eq!(items(&mut s, "")[..4], want);
        // Pins stand in an order of their own.
        order(&mut s, "plan:BETA", Some("sheet:P1"));
        order(&mut s, "plan:Other", None);
        assert_eq!(pins(&s), ["plan:BETA", "sheet:P1", "camera:Street", "plan:Other"]);
        s.execute("undo", &json!({})).unwrap();
        s.execute("undo", &json!({})).unwrap();
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(pins(&s), ["plan:Other", "sheet:P1", "camera:Street", "plan:Beta"], "the rename and its pin are one step");
    }

    #[test]
    fn a_deleted_item_loses_its_pin_and_undo_brings_both_back() {
        let mut s = house();
        s.execute(PIN, &json!({ "item": "plan:Alpha" })).unwrap();
        s.execute("planview.delete", &json!({ "name": "Alpha" })).unwrap();
        assert!(pins(&s).is_empty());
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(pins(&s), ["plan:Alpha"]);
        assert!(s.doc().unwrap().arch.plan_view("Alpha").is_some());
        // Deleted and another one made in one command: that is no rename.
        let old = s.doc().unwrap().clone();
        let mut now = old.clone();
        now.arch.plan_views.retain(|v| v.name != "Alpha");
        let made = now.arch.plan_views[0].clone();
        now.arch.plan_views.push(cadcraft_doc::arch::PlanView { name: "New".into(), ..made });
        assert_eq!(follows(&ProjectRef { kind: ProjectKind::Plan, key: "Alpha".into() }, Some(&old), &now), None);
    }

    #[test]
    fn the_order_of_the_plan_views_is_saved() {
        let mut s = Session::new();
        let names = |a: &ArchModel| a.plan_views.iter().map(|v| v.name.clone()).collect::<Vec<_>>();
        let first = names(&s.doc().unwrap().arch);
        // Those a new drawing has, in another order.
        order(&mut s, &format!("plan:{}", first[1]), Some(&format!("plan:{}", first[0])));
        let arch = s.doc().unwrap().arch.clone();
        let back: ArchModel = serde_json::from_value(serde_json::to_value(&arch).unwrap()).unwrap();
        assert_eq!((&names(&back)[0], &names(&back)[1]), (&first[1], &first[0]));
        assert_eq!(names(&back), names(&arch));
    }

    #[test]
    fn layouts_keep_their_place_behind_the_sheets() {
        let mut s = house();
        for name in ["One", "Two", "Three"] {
            s.execute("layout.new", &json!({ "name": name })).unwrap();
        }
        let tab = |s: &Session, name: &str| s.doc().unwrap().layouts.iter().find(|l| l.name == name).unwrap().tab_order;
        let sheets = [tab(&s, "A1"), tab(&s, "A2")];
        let was = items(&mut s, "layout:");
        order(&mut s, "layout:Three", Some("layout:One"));
        let now = items(&mut s, "layout:");
        let want: Vec<String> = was.iter().filter(|i| !["layout:One", "layout:Two", "layout:Three"].contains(&i.as_str())).cloned().collect();
        assert_eq!(now[..want.len()], want);
        assert_eq!(now[want.len()..], ["layout:Three", "layout:One", "layout:Two"]);
        assert_eq!([tab(&s, "A1"), tab(&s, "A2")], sheets, "the sheets keep their tabs");
        order(&mut s, "layout:Three", None);
        assert_eq!(items(&mut s, "layout:"), was);
        // Two with the same tab.
        s.doc_mut().unwrap().layouts.iter_mut().filter(|l| ["One", "Two"].contains(&l.name.as_str())).for_each(|l| l.tab_order = 7);
        order(&mut s, "layout:Two", Some("layout:One"));
        let now = items(&mut s, "layout:");
        let at = |of: &str| now.iter().position(|i| i == of).unwrap();
        assert_eq!(at("layout:Two") + 1, at("layout:One"), "{now:?}");
    }
}
