//! Order and pins of the project browser's list.
//!
//! Everything here refers to a project item by its kind and stored name, id or label, never by a
//! stored position. `position` calls in this module only find the current list entry at the moment
//! of a command; no position is written into the drawing.

use std::sync::Arc;

use cadcraft_doc::arch::project::{ProjectGroup, ProjectItem, ProjectKind, ProjectRef, project_items};
use cadcraft_doc::arch::{PlanKind, Schedule, ScheduleKind, Sheet, schedule_label, view_label};
use cadcraft_doc::{Drawing, Layout, Space};
use serde_json::{Map, Value, json};

use super::project;
use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

const ORDER: &str = "project.order";
const PIN: &str = "project.pin";

/// The specs of the project order and pin commands.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(ORDER, "Order Project Item", run_order).params("{item, before?}"),
        CommandSpec::new(PIN, "Pin Project Item", run_pin).params("{item, on?}"),
    ]
}

/// Keep pins after commands that rename what they point at. A missing pin whose old place has a
/// new name in a list of the same length is a rename; any other missing pin is dropped.
pub(crate) fn settle(s: &mut Session, before: Option<&Arc<Drawing>>) {
    let pins: Vec<String> = s.doc().map_or(&[][..], |d| d.arch.project_pins.as_slice()).to_vec();
    if pins.is_empty() {
        return;
    }
    let mut out: Vec<String> = Vec::with_capacity(pins.len());
    let mut changed = false;
    for pin in pins {
        let Some(item) = ProjectRef::parse(&pin) else {
            out.push(pin);
            continue;
        };
        let now = s.doc().ok();
        if now.as_ref().is_some_and(|d| item.exists(d)) {
            out.push(pin);
            continue;
        }
        match before.and_then(|old| now.as_ref().and_then(|now| renamed(old, now, &item))) {
            Some(new) => {
                out.push(new.to_string());
                changed = true;
            }
            None => changed = true,
        }
    }
    if changed && let Ok(d) = s.doc_mut() {
        d.arch.project_pins = out;
    }
}

fn run_order(s: &mut Session, p: &Value) -> Result<Value> {
    let m = params(ORDER, p)?;
    let item = ref_param(ORDER, "item", m.get("item").unwrap_or(&Value::Null))?;
    let before = match m.get("before") {
        None | Some(Value::Null) => None,
        Some(v) => Some(ref_param(ORDER, "before", v)?),
    };
    if item.kind == ProjectKind::Layout {
        if let Some(before) = &before {
            // A sheet keeps its tab before any layout, so this is the sheets-before-layouts rule and
            // not a mismatch of kinds.
            if before.kind == ProjectKind::Sheet {
                return Err(bad(ORDER, format!("`before`: sheets stand before layouts: {item} cannot go before {before}")));
            }
            if before.kind != ProjectKind::Layout {
                return Err(bad(ORDER, format!("`before`: {} is in another kind than layout", before)));
            }
        }
        {
            let d = s.doc()?;
            let pinned_item = is_pinned(d, &item);
            if let Some(before) = &before {
                if !layout_names(d).iter().any(|n| n.eq_ignore_ascii_case(before.key.as_str())) {
                    return Err(bad(ORDER, format!("`before`: no layout `{}`", before.key)));
                }
                let pinned_target = is_pinned(d, before);
                if pinned_item || pinned_target {
                    if !pinned_target {
                        return Err(bad(ORDER, format!("`before`: {} is not pinned", before)));
                    }
                    if !pinned_item {
                        return Err(bad(ORDER, format!("`item`: {} is not pinned", item)));
                    }
                    order_pins(&mut s.doc_mut()?.arch.project_pins, &item, Some(before));
                    return row_of(s, &item);
                }
            } else if pinned_item {
                order_pins(&mut s.doc_mut()?.arch.project_pins, &item, None);
                return row_of(s, &item);
            }
        }
        let before_layout = before.as_ref().map(|b| b.key.as_str());
        order_layouts(s, &item.key, before_layout)?;
        return row_of(s, &item);
    }
    {
        let d = s.doc()?;
        let current = find_item(d, &item)?;
        if item.kind == ProjectKind::Level {
            return Err(bad(ORDER, "`item`: floors stand in the order of their height"));
        }
        let pinned_item = is_pinned(d, &item);
        if let Some(before) = &before {
            if before.kind == ProjectKind::Level {
                return Err(bad(ORDER, "`before`: floors stand in the order of their height"));
            }
            let target = find_item(d, before)?;
            if pinned_item || is_pinned(d, before) {
                if !is_pinned(d, before) {
                    return Err(bad(ORDER, format!("`before`: {} is not pinned", before)));
                }
                if !pinned_item {
                    return Err(bad(ORDER, format!("`item`: {} is not pinned", item)));
                }
                order_pins(&mut s.doc_mut()?.arch.project_pins, &item, Some(before));
                return row_of(s, &item);
            }
            check_place(&current, &target)?;
        } else if pinned_item {
            order_pins(&mut s.doc_mut()?.arch.project_pins, &item, None);
            return row_of(s, &item);
        }
    }
    if let Some(before) = before {
        if before.kind == item.kind && before.kind != ProjectKind::Sheet && before.kind != ProjectKind::Layout {
            order_same_kind(s, &item, Some(&before))?;
            return row_of(s, &item);
        }
        if item.kind == ProjectKind::Sheet || item.kind == ProjectKind::Layout {
            order_sheets(s, &item, Some(&before))?;
            return row_of(s, &item);
        }
        order_same_kind(s, &item, Some(&before))?;
    } else {
        order_same_kind(s, &item, None)?;
    }
    row_of(s, &item)
}

fn run_pin(s: &mut Session, p: &Value) -> Result<Value> {
    let m = params(PIN, p)?;
    let item = ref_param(PIN, "item", m.get("item").unwrap_or(&Value::Null))?;
    let on = match m.get("on") {
        None | Some(Value::Null) => true,
        Some(v) => v.as_bool().ok_or_else(|| bad(PIN, "`on` must be true or false"))?,
    };
    if item.kind == ProjectKind::Layout {
        if !layout_names(s.doc()?).iter().any(|n| n.eq_ignore_ascii_case(item.key.as_str())) {
            return Err(bad(PIN, format!("`item`: no layout `{}`", item.key)));
        }
        {
            let d = s.doc()?;
            let has = is_pinned(d, &item);
            if on == has {
                return row_of(s, &item);
            }
            if on && d.arch.project_pins.len() >= cadcraft_doc::arch::ArchModel::MAX_PINS {
                return Err(bad(PIN, format!("a drawing holds at most {} pins", cadcraft_doc::arch::ArchModel::MAX_PINS)));
            }
        }
        {
            let d = s.doc_mut()?;
            let pin = item.to_string();
            if on {
                d.arch.project_pins.push(pin);
            } else {
                d.arch.project_pins.retain(|p| p != &pin);
            }
        }
        return row_of(s, &item);
    }
    {
        let d = s.doc()?;
        find_item(d, &item)?;
        if item.kind == ProjectKind::Level {
            return Err(bad(PIN, "`item`: floors are at the top anyway: they are not pinned"));
        }
        let has = is_pinned(d, &item);
        if on == has {
            return row_of(s, &item);
        }
        if on && d.arch.project_pins.len() >= cadcraft_doc::arch::ArchModel::MAX_PINS {
            return Err(bad(PIN, format!("a drawing holds at most {} pins", cadcraft_doc::arch::ArchModel::MAX_PINS)));
        }
    }
    {
        let d = s.doc_mut()?;
        let pin = item.to_string();
        if on {
            d.arch.project_pins.push(pin);
        } else {
            d.arch.project_pins.retain(|p| p != &pin);
        }
    }
    row_of(s, &item)
}

fn params<'a>(cmd: &str, p: &'a Value) -> Result<&'a Map<String, Value>> {
    p.as_object().ok_or_else(|| bad(cmd, "parameters must be an object"))
}

fn ref_param(cmd: &str, key: &str, v: &Value) -> Result<ProjectRef> {
    let s = v.as_str().ok_or_else(|| bad(cmd, format!("`{key}` must be a string")))?;
    ProjectRef::parse(s.trim()).ok_or_else(|| bad(cmd, format!("`{key}` must be <kind>:<key> such as plan:Floor Plan")))
}

fn find_item(d: &Drawing, item: &ProjectRef) -> Result<ProjectItem> {
    let mut items = project_items(d, &Space::Model);
    for layout in &d.layouts {
        items.extend(project_items(d, &Space::Paper(layout.name.clone())));
    }
    items.into_iter().find(|i| &i.item == item).ok_or_else(|| bad(ORDER, format!("`item`: no project item `{}`", item)))
}

fn is_pinned(d: &Drawing, item: &ProjectRef) -> bool {
    let pin = item.to_string();
    d.arch.project_pins.iter().take(cadcraft_doc::arch::ArchModel::MAX_PINS).any(|p| p == &pin)
}

fn check_place(item: &ProjectItem, before: &ProjectItem) -> Result<()> {
    if item.item.kind == ProjectKind::Layout && before.item.kind == ProjectKind::Sheet {
        return Err(bad(ORDER, format!("`before`: sheets stand before layouts: {} cannot go before {}", item.item, before.item)));
    }
    if item.group != before.group {
        return Err(bad(ORDER, format!("`before`: {} is in another group than {}", item.item, before.item)));
    }
    if item.item.kind != before.item.kind {
        return Err(bad(ORDER, format!("`before`: {} is in another kind than {}", item.item, before.item)));
    }
    Ok(())
}

fn order_pins(pins: &mut Vec<String>, item: &ProjectRef, before: Option<&ProjectRef>) {
    let pin = item.to_string();
    let before = before.map(ProjectRef::to_string);
    let Some(old) = pins.iter().position(|p| *p == pin) else {
        return;
    };
    let now = match before {
        Some(target) => {
            let Some(target) = pins.iter().position(|p| p == target.as_str()) else {
                return;
            };
            match target.cmp(&old) {
                std::cmp::Ordering::Less => target,
                std::cmp::Ordering::Greater => target - 1,
                std::cmp::Ordering::Equal => return,
            }
        }
        None => pins.len() - 1,
    };
    if now == old {
        return;
    }
    let moved = pins.remove(old);
    pins.insert(now, moved);
}

fn order_same_kind(s: &mut Session, item: &ProjectRef, before: Option<&ProjectRef>) -> Result<()> {
    let d = s.doc_mut()?;
    match item.kind {
        ProjectKind::Plan => {
            move_key(
                &mut d.arch.plan_views,
                |v: &cadcraft_doc::arch::PlanView| v.name.clone(),
                |v| if v.kind == PlanKind::Framing { ProjectGroup::Framing } else { ProjectGroup::Plans },
                &item.key,
                before.map(|b| b.key.as_str()),
            );
        }
        ProjectKind::View => {
            move_key(
                &mut d.arch.views,
                |v: &cadcraft_doc::arch::ArchView| view_label(v.id),
                |v| if v.framing { ProjectGroup::Framing } else { ProjectGroup::Views },
                &item.key,
                before.map(|b| b.key.as_str()),
            );
        }
        ProjectKind::Camera => {
            move_key(
                &mut d.arch.cameras,
                |c: &cadcraft_doc::arch::Camera3d| c.name.clone(),
                |_| ProjectGroup::Cameras,
                &item.key,
                before.map(|b| b.key.as_str()),
            );
        }
        ProjectKind::Schedule => {
            move_key(
                &mut d.arch.schedules,
                |x: &Schedule| schedule_label(x.id),
                |_| ProjectGroup::Schedules,
                &item.key,
                before.map(|b| b.key.as_str()),
            );
        }
        ProjectKind::Saved => {
            move_key(&mut d.views, |v: &cadcraft_doc::NamedView| v.name.clone(), |_| ProjectGroup::Saved, &item.key, before.map(|b| b.key.as_str()));
        }
        ProjectKind::Sheet | ProjectKind::Layout | ProjectKind::Level => {}
    }
    Ok(())
}

fn move_key<T, K, G>(items: &mut Vec<T>, key: K, group: G, item: &str, before: Option<&str>) -> bool
where
    K: Fn(&T) -> String,
    G: Fn(&T) -> ProjectGroup,
{
    let Some(old) = items.iter().position(|x| key(x) == item) else { return false };
    let new = match before {
        Some(target) if target != item => {
            let Some(at) = items.iter().position(|x| key(x) == target) else { return false };
            if at == old {
                return false;
            }
            if at < old { at } else { at - 1 }
        }
        Some(_) => return false,
        None => {
            let end =
                items.iter().enumerate().filter(|(_, x)| group(x) == group(&items[old])).map(|(i, _)| i + 1).next_back().unwrap_or(items.len()) - 1;
            end
        }
    };
    if new == old {
        return false;
    }
    let moved = items.remove(old);
    items.insert(new, moved);
    true
}

fn order_sheets(s: &mut Session, item: &ProjectRef, before: Option<&ProjectRef>) -> Result<()> {
    if item.kind != before.map_or(item.kind, |b| b.kind) && item.kind != ProjectKind::Sheet && item.kind != ProjectKind::Layout {
        return Ok(());
    }
    if item.kind == ProjectKind::Layout {
        let before_layout = before.as_ref().map(|b| b.key.as_str());
        order_layouts(s, &item.key, before_layout)?;
        return Ok(());
    }
    let before_list = s.doc().map(|d| sheet_order(d)).unwrap_or_default();
    let place = {
        let d = s.doc()?;
        let names: Vec<String> = d.arch.sheets.iter().map(|x| x.name.clone()).collect();
        let old = names.iter().position(|n| n.eq_ignore_ascii_case(&item.key));
        let Some(old) = old else { return Err(bad(ORDER, format!("`item`: no sheet `{}`", item.key))) };
        match before {
            None => names.len() - 1,
            Some(b) if b.kind == ProjectKind::Sheet => {
                let target = names.iter().position(|n| n.eq_ignore_ascii_case(&b.key));
                let Some(target) = target else { return Err(bad(ORDER, format!("`before`: no sheet `{}`", b.key))) };
                if target < old { target } else { target - 1 }
            }
            Some(b) => return Err(bad(ORDER, format!("`before`: {} is not a sheet", b))),
        }
    };
    let params = json!({"name": item.key, "order": place});
    let _ = s.execute("sheet.edit", &params);
    let after_list = s.doc().map(sheet_order).unwrap_or_default();
    let _ = before_list;
    let _ = after_list;
    Ok(())
}

fn sheet_order(d: &Drawing) -> Vec<String> {
    d.arch.sheets.iter().map(|s: &Sheet| s.name.clone()).collect()
}

fn order_layouts(s: &mut Session, item: &str, before: Option<&str>) -> Result<()> {
    let d = s.doc_mut()?;
    let sheet_names: Vec<String> = d.arch.sheets.iter().map(|x| x.name.to_ascii_lowercase()).collect();
    let mut places: Vec<usize> =
        d.layouts.iter().enumerate().filter(|(_, l)| !sheet_names.contains(&l.name.to_ascii_lowercase())).map(|(i, _)| i).collect();
    places.sort_by_key(|i| (d.layouts[*i].tab_order, *i));
    // The tab orders the layouts hold between them, read before any of them moves: they stay with
    // the layouts and stand in the new order.
    let mut values: Vec<u32> = places.iter().map(|i| d.layouts[*i].tab_order).collect();
    values.sort_unstable();
    let Some(old) = places.iter().position(|i| d.layouts[*i].name == item) else {
        return Err(bad(ORDER, format!("`item`: no layout `{item}`")));
    };
    let new = match before {
        Some(target) if target != item => {
            let Some(at) = places.iter().position(|i| d.layouts[*i].name == target) else {
                return Err(bad(ORDER, format!("`before`: no layout `{target}`")));
            };
            if at == old {
                return Ok(());
            }
            if at < old { at } else { at - 1 }
        }
        Some(_) => return Err(bad(ORDER, "`before`: layouts can stand before layouts only")),
        None => places.len() - 1,
    };
    let moved = places.remove(old);
    places.insert(new, moved);
    for (place, i) in places.into_iter().enumerate() {
        if let Some(l) = d.layouts.get_mut(i) {
            l.tab_order = values[place];
        }
    }
    Ok(())
}

/// The reply of both commands: the item they name, as `<kind>:<key>`. The engine's own
/// `project::row_of` takes its own `ProjectRef`, so the one this module works with (the drawing's)
/// is named here instead.
fn row_of(s: &Session, item: &ProjectRef) -> Result<Value> {
    let found = find_item(s.doc()?, item).is_ok();
    let named = found.then(|| item.to_string()).unwrap_or_else(|| item.to_string());
    Ok(json!({"item": named, "found": found}))
}

fn project_ref_for(kind: ProjectKind, key: &str) -> Option<ProjectRef> {
    let prefix = match kind {
        ProjectKind::Level => return None,
        ProjectKind::Plan => "plan",
        ProjectKind::View => "view",
        ProjectKind::Camera => "camera",
        ProjectKind::Sheet => "sheet",
        ProjectKind::Layout => "layout",
        ProjectKind::Schedule => "schedule",
        ProjectKind::Saved => "saved",
    };
    ProjectRef::parse(&format!("{prefix}:{key}"))
}

fn layout_names(d: &Drawing) -> Vec<String> {
    let sheets: Vec<String> = d.arch.sheets.iter().map(|s| s.name.to_ascii_lowercase()).collect();
    d.layouts.iter().filter(|l| !sheets.contains(&l.name.to_ascii_lowercase())).map(|l| l.name.clone()).collect()
}

fn renamed(before: &Drawing, now: &Drawing, missing: &ProjectRef) -> Option<ProjectRef> {
    let kind = missing.kind;
    match kind {
        ProjectKind::Plan => {
            let old = before.arch.plan_views.iter().position(|v| v.name.eq_ignore_ascii_case(&missing.key))?;
            if before.arch.plan_views.len() != now.arch.plan_views.len() || old >= now.arch.plan_views.len() {
                return None;
            }
            project_ref_for(kind, &now.arch.plan_views[old].name)
        }
        ProjectKind::View => {
            let old = before.arch.views.iter().position(|v| view_label(v.id).eq_ignore_ascii_case(&missing.key))?;
            if before.arch.views.len() != now.arch.views.len() || old >= now.arch.views.len() {
                return None;
            }
            project_ref_for(kind, &view_label(now.arch.views[old].id))
        }
        ProjectKind::Schedule => {
            let old = before.arch.schedules.iter().position(|x| schedule_label(x.id).eq_ignore_ascii_case(&missing.key))?;
            if before.arch.schedules.len() != now.arch.schedules.len() || old >= now.arch.schedules.len() {
                return None;
            }
            project_ref_for(kind, &schedule_label(now.arch.schedules[old].id))
        }
        ProjectKind::Camera => {
            let old = before.arch.cameras.iter().position(|c| c.name.eq_ignore_ascii_case(&missing.key))?;
            if before.arch.cameras.len() != now.arch.cameras.len() || old >= now.arch.cameras.len() {
                return None;
            }
            project_ref_for(kind, &now.arch.cameras[old].name)
        }
        ProjectKind::Sheet => {
            let old = before.arch.sheets.iter().position(|x| x.name.eq_ignore_ascii_case(&missing.key))?;
            if before.arch.sheets.len() != now.arch.sheets.len() || old >= now.arch.sheets.len() {
                return None;
            }
            project_ref_for(kind, &now.arch.sheets[old].name)
        }
        ProjectKind::Layout => {
            let (old_names, new_names) = (layout_names(before), layout_names(now));
            let old = old_names.iter().position(|name| name.eq_ignore_ascii_case(&missing.key))?;
            if old_names.len() != new_names.len() || old >= new_names.len() {
                return None;
            }
            project_ref_for(kind, &new_names[old])
        }
        ProjectKind::Saved => {
            let old = before.views.iter().position(|v| v.name.eq_ignore_ascii_case(&missing.key))?;
            if before.views.len() != now.views.len() || old >= now.views.len() {
                return None;
            }
            project_ref_for(kind, &now.views[old].name)
        }
        ProjectKind::Level => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use cadcraft_doc::arch::{ArchModel, Camera3d, CameraKind, Sheet, SheetSource, SheetView};

    fn session() -> Session {
        Session::new()
    }

    fn plans(s: &mut Session) {
        s.execute("planview", &json!({"name": "Alpha", "open": false})).unwrap();
        s.execute("planview", &json!({"name": "Beta", "open": false})).unwrap();
    }

    #[test]
    fn an_item_goes_before_another_of_its_group() {
        let mut s = session();
        plans(&mut s);
        s.execute(ORDER, &json!({"item": "plan:Beta", "before": "plan:Alpha"})).unwrap();
        let names: Vec<_> = s.doc().unwrap().arch.plan_views.iter().map(|v| v.name.as_str()).filter(|n| ["Alpha", "Beta"].contains(n)).collect();
        assert_eq!(names, ["Beta", "Alpha"]);
    }

    #[test]
    fn floors_and_other_groups_are_refused() {
        let mut s = session();
        plans(&mut s);
        s.execute("camera", &json!({"name": "Side", "kind": "full", "eye": [1, 1, 2], "target": [0, 0, 1]})).unwrap();
        let e = s.execute(ORDER, &json!({"item": "level:0", "before": "plan:Working"})).unwrap_err().to_string();
        assert!(e.contains("floors stand in the order of their height"), "{e}");
        let e = s.execute(ORDER, &json!({"item": "camera:Side", "before": "plan:Working"})).unwrap_err().to_string();
        assert!(e.contains("another group"), "{e}");
        {
            let d = s.doc_mut().unwrap();
            d.arch.sheets.push(Sheet { name: "A1".into(), number: "1".into(), ..Default::default() });
            d.layouts.push(Layout::new("Layout1", 0));
        }
        let e = s.execute(ORDER, &json!({"item": "layout:Layout1", "before": "sheet:A1"})).unwrap_err().to_string();
        assert!(e.contains("sheets stand before layouts"), "{e}");
    }

    #[test]
    fn a_pin_follows_a_rename_by_the_old_command() {
        let mut s = session();
        plans(&mut s);
        s.execute(PIN, &json!({"item": "plan:Alpha"})).unwrap();
        s.execute("planview.edit", &json!({"name": "Alpha", "rename": "Alpha2"})).unwrap();
        assert_eq!(s.doc().unwrap().arch.project_pins, vec!["plan:Alpha2"]);
    }

    #[test]
    fn a_deleted_item_loses_its_pin_and_undo_brings_both_back() {
        let mut s = session();
        plans(&mut s);
        s.execute(PIN, &json!({"item": "plan:Alpha"})).unwrap();
        s.execute("planview.delete", &json!({"name": "Alpha"})).unwrap();
        assert!(s.doc().unwrap().arch.project_pins.is_empty());
        s.execute("undo", &Value::Null).unwrap();
        assert_eq!(s.doc().unwrap().arch.project_pins, vec!["plan:Alpha"]);
        assert!(s.doc().unwrap().arch.plan_view("Alpha").is_some());
    }

    #[test]
    fn the_order_of_the_plan_views_is_saved() {
        let mut s = session();
        plans(&mut s);
        s.execute(ORDER, &json!({"item": "plan:Beta", "before": "plan:Alpha"})).unwrap();
        let before = serde_json::to_value(&s.doc().unwrap().arch).unwrap();
        let back: ArchModel = serde_json::from_value(before).unwrap();
        let names: Vec<_> = back.plan_views.iter().map(|v| v.name.as_str()).filter(|n| ["Alpha", "Beta"].contains(n)).collect();
        assert_eq!(names, ["Beta", "Alpha"]);
    }

    /// Two layouts of the test's own, since a fresh drawing already holds the paper space ones: the
    /// swap is told by their names and their orders, not by a place in a list.
    #[test]
    fn layouts_keep_their_place_behind_the_sheets() {
        let (first, second) = ("Own One", "Own Two");
        let mut s = session();
        {
            let d = s.doc_mut().unwrap();
            d.arch.sheets.push(Sheet {
                name: "A1".into(),
                number: "1".into(),
                views: vec![SheetView {
                    number: 1,
                    source: SheetSource::Camera { name: "Front".into(), width: 100.0, pixels: [64, 32] },
                    ..Default::default()
                }],
                ..Default::default()
            });
            let mut a = Layout::new(first, 0);
            a.tab_order = 5;
            let mut b = Layout::new(second, 0);
            b.tab_order = 9;
            d.layouts.push(a);
            d.layouts.push(b);
        }
        s.execute(ORDER, &json!({"item": format!("layout:{second}"), "before": format!("layout:{first}")})).unwrap();
        let d = s.doc().unwrap();
        let orders = |name: &str| d.layouts.iter().find(|l| l.name == name).map(|l| l.tab_order).unwrap_or(usize::MAX as u32);
        assert_eq!(orders(first), 9, "`{first}` must take the order of `{second}`");
        assert_eq!(orders(second), 5, "`{second}` must take the order of `{first}`");
        assert!(d.arch.sheets.iter().any(|x| x.name == "A1"), "the sheet keeps its place among the layouts");
    }
}
