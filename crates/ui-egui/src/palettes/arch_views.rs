//! Properties-palette rows for architectural views: schedule grouping and plan-view labels.
//!
//! The guide and scripts address these rows by visible label. They stay in one module because the
//! same labels must not collide with any other Properties row while they are shown.

use cadcraft_engine::doc::Handle;
use serde_json::{Value, json};

use crate::CadApp;

/// Labels the plan view can turn on for generated plan annotation. The JSON key is the flag that
/// `planview.edit` takes; the label is the accessible and visible text the interface shows.
const PLAN_LABELS: [(&str, &str); 6] = [
    ("Room Names", "name"),
    ("Area", "area"),
    ("Dimensions", "dimensions"),
    ("Ceiling Heights", "ceiling"),
    ("Numbers", "numbers"),
    ("Marks", "marks"),
];

/// The schedule grouping values the Properties palette offers, as (label, command value).
const SCHEDULE_GROUPS: [(&str, &str); 2] = [("None", "none"), ("Type", "type")];

/// Shows the Schedule grouping row when the selection holds a schedule table.
///
/// The schedule is resolved from the selection by handle, so a schedule picked in the plan shows the
/// row like one picked from the table list. Returns `true` when the group was drawn, so callers can
/// keep the schedule's labels unique.
pub(crate) fn schedule_section(app: &mut CadApp, ui: &mut egui::Ui, selection: &[Handle]) -> bool {
    let Some(id) = selected_schedule_id(app, selection) else {
        return false;
    };
    let t = crate::theme::Tokens::get();
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
        group_header(ui, "Schedule");
        row(ui, "Grouping", |ui| {
            ui.horizontal(|ui| {
                for (label, group) in SCHEDULE_GROUPS {
                    if selectable(ui, label) {
                        edit_schedule_group(app, &id, group);
                    }
                }
            });
        });
        subject_row(app, ui, &id);
        ui.add_space(2.0);
        ui.painter().hline(ui.max_rect().x_range().shrink(6.0), ui.cursor().min.y, egui::Stroke::new(1.0, t.border));
    });
    true
}

/// What a schedule with pictures is about: the plan view whose symbols a legend shows, or the room whose materials are
/// listed. Nothing for another kind of schedule.
fn subject_row(app: &mut CadApp, ui: &mut egui::Ui, id: &str) {
    use cadcraft_doc::arch::{ScheduleKind, parse_schedule_label, room_label};
    let Ok(d) = app.session.doc() else { return };
    let Some(s) = parse_schedule_label(id).and_then(|id| d.arch.schedule(id)) else { return };
    // Each choice as (what the command takes, what the list shows).
    let (label, whole, key, now, choices): (_, _, _, Option<String>, Vec<(String, String)>) = match s.kind {
        ScheduleKind::Legend => {
            let views = d.arch.plan_views.iter().map(|v| (v.name.clone(), v.name.clone())).collect();
            ("Symbols of", "Whole plan", "view", s.view.clone(), views)
        }
        ScheduleKind::Material => {
            let shown = |r: &cadcraft_doc::arch::Room| {
                let id = room_label(r.id);
                if r.name.trim().is_empty() { id } else { format!("{} ({id})", r.name.trim()) }
            };
            let rooms = d.arch.rooms.iter().map(|r| (room_label(r.id), shown(r))).collect();
            ("Materials of", "Whole house", "room", s.room.map(room_label), rooms)
        }
        _ => return,
    };
    let mut picked = None;
    row(ui, label, |ui| {
        let whole = crate::i18n::t(whole);
        let shown = match &now {
            Some(now) => choices.iter().find(|(id, _)| id == now).map_or_else(|| now.clone(), |(_, name)| name.clone()),
            None => whole.to_string(),
        };
        let combo = egui::ComboBox::from_id_salt("schedule-subject").selected_text(shown.as_str()).show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), whole).clicked() {
                picked = Some("all".to_string());
            }
            for (id, name) in &choices {
                if ui.selectable_label(now.as_ref() == Some(id), name).clicked() {
                    picked = Some(id.clone());
                }
            }
        });
        let name = crate::i18n::t(label).to_string();
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{name}: {shown}")));
    });
    if let Some(picked) = picked {
        let _ = app.run("schedule.edit", json!({ "id": id, key: picked }));
    }
}

/// Shows the Plan View label checkboxes for the active plan-view tab, if there is one.
pub(crate) fn plan_view_section(app: &mut CadApp, ui: &mut egui::Ui) {
    let Some(name) = active_plan_view_name(app) else {
        return;
    };
    // The plan view's own answer says which labels it draws; `arch.inspect` has no `planLabels` key.
    let labels = app.run("arch.inspect", json!({ "plan": true })).map(|v| plan_label_flags(&v)).unwrap_or_default();
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
        group_header(ui, "Plan View");
        for (label, flag) in PLAN_LABELS {
            let mut on = labels.iter().any(|held| held == flag);
            if ui.checkbox(&mut on, crate::i18n::t(label)).changed() {
                edit_plan_labels(app, &name, flag, on);
            }
        }
    });
}

fn selectable(ui: &mut egui::Ui, label: &str) -> bool {
    let response = ui.selectable_label(false, crate::i18n::t(label));
    response.clicked()
}

fn group_header(ui: &mut egui::Ui, title: &str) {
    let t = crate::theme::Tokens::get();
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    // Painted, so it needs its own accessible name: the guide and scripts address a group by it.
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), crate::i18n::t(title)));
    ui.painter().rect_filled(r.shrink2(egui::vec2(6.0, 1.0)), 2.0, t.chrome_dark);
    ui.painter().text(egui::pos2(r.left() + 12.0, r.center().y), egui::Align2::LEFT_CENTER, crate::i18n::t(title), crate::theme::small(), t.text_dim);
}

fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let t = crate::theme::Tokens::get();
    ui.horizontal(|ui| {
        let mut job = egui::text::LayoutJob::simple(crate::i18n::t(label).to_string(), crate::theme::body(), t.text_dim, 106.0);
        job.halign = egui::Align::RIGHT;
        let galley = ui.painter().layout_job(job);
        let (lr, label_response) = ui.allocate_exact_size(egui::vec2(118.0, galley.size().y.max(22.0)), egui::Sense::hover());
        label_response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), crate::i18n::t(label)));
        ui.painter().galley(egui::pos2(lr.right() - 6.0, lr.center().y - galley.size().y / 2.0), galley, t.text_dim);
        ui.label_inputs_by(label_response.id, add);
    });
}

fn selected_schedule_id(app: &mut CadApp, selection: &[Handle]) -> Option<String> {
    if selection.is_empty() {
        return None;
    }
    let inspected = app.run("arch.inspect", json!({ "schedules": true })).ok()?;
    // A schedule picked in the plan can carry its proxy handle, while a table selected from the
    // drawing has an entity kind. Any selected handle may be the schedule, not only the first one.
    let doc = app.session.doc().ok();
    let mut fallback = None;
    if let Some(d) = doc {
        for handle in selection {
            if fallback.is_none() {
                let kind = d.entity(*handle).map(|e| e.kind.type_name().to_ascii_lowercase());
                if kind.is_some_and(|kind| is_schedule_entity_kind(&kind)) {
                    fallback = first_schedule_id(&inspected);
                }
            }
        }
    }
    let handles: Vec<String> = selection.iter().map(|handle| handle.hex().to_string()).collect();
    schedule_id_for_handles(&inspected, handles.into_iter(), fallback)
}

/// Whether an entity kind name identifies the entity that stores a schedule table.
fn is_schedule_entity_kind(kind: &str) -> bool {
    kind.contains("table") || kind.contains("schedule")
}

/// The first inspected schedule whose row holds one of `handles`, else the entity fallback.
fn schedule_id_for_handles(inspected: &Value, mut handles: impl Iterator<Item = String>, fallback: Option<String>) -> Option<String> {
    handles.find_map(|handle| matching_schedule_id(inspected, &handle)).or(fallback)
}

fn edit_schedule_group(app: &mut CadApp, id: &str, group: &str) {
    let _ = app.run("schedule.edit", json!({ "id": id, "group": group }));
}

fn edit_plan_labels(app: &mut CadApp, name: &str, flag: &str, on: bool) {
    let _ = app.run("planview.edit", json!({ "name": name, "labels": { flag: on } }));
}

fn active_plan_view_name(app: &mut CadApp) -> Option<String> {
    let inspected = app.run("arch.inspect", json!({ "planViews": true })).ok()?;
    active_plan_view_name_from_value(&inspected)
}

fn active_plan_view_name_from_value(v: &Value) -> Option<String> {
    if let Some(name) = v.get("activePlanView").and_then(Value::as_str) {
        return Some(name.to_string());
    }
    if let Some(name) = v.get("active").and_then(Value::as_str) {
        return Some(name.to_string());
    }
    if let Some(views) = v.get("planViews").and_then(Value::as_array).or_else(|| v.get("views").and_then(Value::as_array)) {
        for key in ["active", "open"] {
            let name = views.iter().find_map(|view| {
                (view.get(key).and_then(Value::as_bool) == Some(true)).then_some(view).and_then(|view| view.get("name").and_then(Value::as_str))
            });
            if let Some(name) = name {
                return Some(name.to_string());
            }
        }
        return views.iter().find_map(|view| view.get("name").and_then(Value::as_str)).map(str::to_string);
    }
    find_object_with_active_name(v)
}

fn find_object_with_active_name(v: &Value) -> Option<String> {
    match v {
        Value::Object(map) => {
            if map.get("active").and_then(Value::as_bool) == Some(true)
                && let Some(name) = map.get("name").and_then(Value::as_str)
            {
                return Some(name.to_string());
            }
            map.values().find_map(find_object_with_active_name)
        }
        Value::Array(items) => items.iter().find_map(find_object_with_active_name),
        _ => None,
    }
}

/// The plan view's label flags, from `arch.inspect {plan}`: a flag the annotation set holds as on,
/// or one a generated label of that kind proves is on.
fn plan_label_flags(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_true_flags(v, &mut out);
    for kind in plan_label_kinds(v) {
        if let Some(flag) = label_flag_for_kind(&kind)
            && !out.iter().any(|held| held == flag)
        {
            out.push(flag.to_string());
        }
    }
    out
}

/// The kinds of the plan annotation's labels, wherever the probe nests them.
fn plan_label_kinds(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_label_kinds(v, &mut out);
    out
}

fn collect_label_kinds(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            if let Some(items) = map.get("labels").and_then(Value::as_array) {
                for item in items {
                    if let Some(kind) = item.get("kind").and_then(Value::as_str) {
                        out.push(kind.to_string());
                    }
                    collect_label_kinds(item, out);
                }
            }
            map.values().for_each(|value| collect_label_kinds(value, out));
        }
        Value::Array(items) => items.iter().for_each(|item| collect_label_kinds(item, out)),
        _ => {}
    }
}

/// The `planview.edit` flag a generated plan label kind proves is on.
fn label_flag_for_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "roomName" => Some("name"),
        "roomArea" => Some("area"),
        "roomDimensions" => Some("dimensions"),
        "roomCeiling" => Some("ceiling"),
        "roomNumber" | "scheduleNumber" | "doorTag" | "windowTag" => Some("numbers"),
        "typeMark" => Some("marks"),
        _ => None,
    }
}

fn collect_true_flags(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (key, value) in map {
                if value.as_bool() == Some(true) {
                    out.push(key.clone());
                }
                collect_true_flags(value, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect_true_flags(item, out)),
        _ => {}
    }
}

fn first_schedule_id(v: &Value) -> Option<String> {
    match v {
        Value::Object(map) => {
            if let Some(id) = map.get("id").and_then(Value::as_str).filter(|id| is_schedule_id(id)) {
                return Some(id.to_string());
            }
            map.values().find_map(first_schedule_id)
        }
        Value::Array(items) => items.iter().find_map(first_schedule_id),
        _ => None,
    }
}

fn matching_schedule_id(v: &Value, needle: &str) -> Option<String> {
    match v {
        Value::Object(map) => {
            if map.values().any(|value| value_contains_string(value, needle))
                && let Some(id) = map.get("id").and_then(Value::as_str).filter(|id| is_schedule_id(id))
            {
                return Some(id.to_string());
            }
            map.values().find_map(|value| matching_schedule_id(value, needle))
        }
        Value::Array(items) => items.iter().find_map(|item| matching_schedule_id(item, needle)),
        _ => None,
    }
}

fn is_schedule_id(id: &str) -> bool {
    id.strip_prefix("sc").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn value_contains_string(v: &Value, needle: &str) -> bool {
    match v {
        Value::String(s) => s == needle,
        Value::Array(items) => items.iter().any(|item| value_contains_string(item, needle)),
        Value::Object(map) => map.values().any(|value| value_contains_string(value, needle)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn schedule_grouping_values_are_unique_and_include_type() {
        let labels: Vec<&str> = SCHEDULE_GROUPS.iter().map(|(label, _)| *label).collect();
        let groups: Vec<&str> = SCHEDULE_GROUPS.iter().map(|(_, group)| *group).collect();
        assert_eq!(labels.len(), groups.len());
        assert!(labels.windows(2).all(|pair| pair[0] != pair[1]), "schedule grouping labels are not unique: {labels:?}");
        assert!(groups.windows(2).all(|pair| pair[0] != pair[1]), "schedule grouping values are not unique: {groups:?}");
        assert!(SCHEDULE_GROUPS.contains(&("Type", "type")));
        assert!(SCHEDULE_GROUPS.contains(&("None", "none")));
    }

    #[test]
    fn selected_schedule_resolves_from_any_selected_handle() {
        let inspected = json!({
            "schedules": [
                {"id": "sc0", "handle": "0x0001"},
                {"id": "sc1", "handle": "0x0002"}
            ]
        });
        let handles = vec!["0x0000".to_string(), "0x0002".to_string()];
        assert_eq!(schedule_id_for_handles(&inspected, handles.into_iter(), Some("sc9".to_string())), Some("sc1".to_string()));
        assert_eq!(schedule_id_for_handles(&inspected, Vec::<String>::new().into_iter(), Some("sc9".to_string())), Some("sc9".to_string()));
    }

    #[test]
    fn schedule_entity_kind_matching_accepts_table_and_schedule_only() {
        assert!(is_schedule_entity_kind("table"));
        assert!(is_schedule_entity_kind("archtable"));
        assert!(is_schedule_entity_kind("schedule"));
        assert!(is_schedule_entity_kind("archschedule"));
        assert!(!is_schedule_entity_kind("wall"));
        assert!(!is_schedule_entity_kind("insert"));
        assert!(!is_schedule_entity_kind(""));
    }

    #[test]
    fn malformed_schedule_inspection_never_matches_or_panics() {
        for inspected in [
            json!(null),
            json!(7),
            json!("sc0"),
            json!([]),
            json!({"schedules": [{"id": "scx", "handle": "0x1"}]}),
            json!({"schedules": [{"id": "sc0", "handle": 7}]}),
        ] {
            let handles = vec!["0x1".to_string()];
            assert_eq!(schedule_id_for_handles(&inspected, handles.into_iter(), None), None);
        }
        let inspected = json!({"schedules": [{"id": "sc0", "handle": "0x1"}]});
        let handles = vec!["0x1".to_string()];
        assert_eq!(schedule_id_for_handles(&inspected, handles.into_iter(), None), Some("sc0".to_string()));
    }
}
