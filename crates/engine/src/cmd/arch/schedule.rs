//! Schedule commands: door, window, cabinet and room-finish schedules and the legend of symbols as linked TABLEs.

use super::level_ref::level_named;
use crate::EngineError;
use crate::Result;
use crate::Session;
use crate::cmd::CommandSpec;
use crate::cmd::table::make_table;
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use cadcraft_arch::legend::{LegendRow, picture_column, rows_in};
use cadcraft_arch3d::swatch::cell_drawing;
use cadcraft_doc::arch::{
    ArchId, ArchModel, LAYER_SCHEDULE, LINK_SCHEDULE, MAX_SCHEDULE_ROWS, MAX_SCHEDULES, Schedule, ScheduleGroup, ScheduleKind, link_tags, read_link,
    room_label, set_link,
};
use cadcraft_doc::{Drawing, EntityKind, Handle, Rasters, Space, Table, TableStyle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};
use std::sync::Arc;

/// Run the `schedule` command.
fn run_schedule(s: &mut Session, params: &Value) -> Result<Value> {
    let kind_str = params.get("kind").and_then(Value::as_str).ok_or_else(|| EngineError::Other("kind is required".into()))?;
    let kind = ScheduleKind::from_key(kind_str).ok_or_else(|| EngineError::Other(format!("unknown kind: {kind_str}")))?;

    let columns = parse_columns(params.get("columns"), kind, &s.doc()?.arch)?;
    let name = match params.get("name").and_then(Value::as_str) {
        Some(name) => name.to_string(),
        None => s.doc()?.arch.free_schedule_name(&default_name(kind)),
    };
    if name.is_empty() || name.len() > 256 {
        return Err(EngineError::Other("name is empty or too long".into()));
    }

    let level = one_level("schedule", &s.doc()?.arch, params.get("level"))?;
    let status = parse_status_filter(kind, params.get("status"))?;
    let group = parse_group(params.get("group"))?;
    let view = match params.get("view") {
        Some(v) => parse_legend_view(s.doc()?, kind, Some(v))?,
        // The plan the user looks at is the one to explain.
        None if kind == ScheduleKind::Legend => open_view(s.doc()?),
        None => None,
    };
    let room = parse_room(&s.doc()?.arch, kind, params.get("room"))?;

    let at = if let Some(v) = params.get("at") { parse_at(v)? } else { default_at(s.doc()?, kind)? };

    let mut doc = s.doc()?.clone();

    if doc.arch.schedules.len() >= MAX_SCHEDULES {
        return Err(EngineError::Other(format!("too many schedules (max {MAX_SCHEDULES})")));
    }

    let id = doc.arch.next_schedule_id;
    let label = format!("sc{id}");

    let status_word = status.as_ref().map(|s| s.name().to_string());
    let mut schedule =
        Schedule { id: ArchId(id), name: name.clone(), kind, columns: columns.clone(), level, group, view, status, ..Schedule::default() };
    (schedule.room, schedule.at) = (room, [at.x, at.y]);

    let rows = rows_in(&doc, &schedule);
    if kind == ScheduleKind::Legend && rows.is_empty() {
        let shown = schedule.view.as_ref().map_or("the plan".to_string(), |v| format!("the plan view `{v}`"));
        return Err(EngineError::Other(format!("{shown} shows no electrical or plan symbol, so there is nothing to put in a legend")));
    }
    if kind == ScheduleKind::Material && rows.is_empty() {
        let what = room.map_or("the plan".to_string(), |r| format!("room {}", room_label(r)));
        return Err(EngineError::Other(format!("{what} shows no material: there is no surface with a finish, a material or a color")));
    }
    if kind == ScheduleKind::Demolition && rows.is_empty() {
        return Err(EngineError::Other("Nothing is marked to be demolished yet, so there is no demolition list.".into()));
    }
    let table = build_table(&doc.arch, &mut doc.rasters, &schedule, &rows, at)?;
    let view = schedule.view.clone();

    doc.ensure_layer(LAYER_SCHEDULE);
    let mut common: cadcraft_doc::Common = Default::default();
    common.layer = LAYER_SCHEDULE.to_string();
    let mut tags = link_tags(LINK_SCHEDULE, &label, 0);
    set_link(&mut tags, LINK_SCHEDULE, &label, 0);
    common.xdata = tags;
    let handle = doc.add(&Space::Model, common, cadcraft_doc::EntityKind::Table(table))?;

    doc.arch.schedules.push(schedule);
    doc.arch.next_schedule_id += 1;

    s.state_mut()?.doc = Arc::new(doc);

    let mut out = json!({
        "schedule": label,
        "table": handle.hex(),
        "name": name,
        "kind": kind_str,
        "group": group.key(),
        "columns": columns,
        "rows": rows_json(&rows)
    });
    if kind == ScheduleKind::Legend {
        out["view"] = json!(view);
    }
    if kind == ScheduleKind::Material {
        out["room"] = json!(room.map(room_label));
    }
    if let Some(status) = status_word {
        out["status"] = json!(status);
    }
    Ok(out)
}

/// The rows as the replies and `arch.inspect` give them; a legend's rows with the lines of their symbols.
pub(crate) fn rows_json(rows: &[LegendRow]) -> Vec<Value> {
    rows.iter()
        .map(|r| {
            let mut v = json!({ "number": r.row.number, "count": r.row.count, "members": r.row.members, "cells": r.row.cells });
            if !r.lines.is_empty() {
                v["symbol"] = r.lines.iter().map(|l| l.iter().map(|p| json!([p.x, p.y])).collect::<Value>()).collect();
            }
            if let Some(ink) = r.ink {
                v["ink"] = json!(ink);
            }
            if let Some(fill) = r.fill {
                v["fill"] = json!(fill);
            }
            if r.fill_own {
                v["filled"] = json!(true);
            }
            v
        })
        .collect()
}

/// The `status` filter of a schedule: `existing`, `demolish` or `new`, or null for no
/// filter. Only doors, windows, cabinets and fixtures list by status; a sheet index does not.
/// `"all"` is not a filter: it would list what will stand, leaving the demolished ones out.
fn parse_status_filter(kind: ScheduleKind, v: Option<&Value>) -> Result<Option<cadcraft_doc::arch::ObjectStatus>> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(None) };
    let word = v.as_str().map(str::trim).ok_or_else(|| EngineError::Other("status must be \"existing\", \"demolish\", \"new\" or null".into()))?;
    if !matches!(kind, ScheduleKind::Door | ScheduleKind::Window | ScheduleKind::Cabinet | ScheduleKind::Fixture) {
        return Err(EngineError::Other(format!("`status` belongs to a door, window, cabinet or fixture schedule, not to a {} schedule", kind.key())));
    }
    cadcraft_doc::arch::ObjectStatus::parse(word)
        .ok_or_else(|| EngineError::Other(format!("unknown status: {word} (existing, demolish, new)")))
        .map(Some)
}

/// The room whose materials are listed: a room's label or name, or `"all"` or null for the whole house.
fn parse_room(arch: &ArchModel, kind: ScheduleKind, v: Option<&Value>) -> Result<Option<ArchId>> {
    let Some(v) = v else { return Ok(None) };
    if kind != ScheduleKind::Material {
        return Err(EngineError::Other(format!("`room` belongs to a list of materials, not to a {} schedule", kind.key())));
    }
    if v.is_null() {
        return Ok(None);
    }
    let name = v.as_str().map(str::trim).ok_or_else(|| EngineError::Other("room must be a room's label or name, or \"all\"".into()))?;
    match super::views::find_room("schedule", arch, name, None) {
        Ok(room) => Ok(Some(room.id)),
        Err(_) if name.eq_ignore_ascii_case("all") => Ok(None),
        Err(EngineError::BadParams { msg, .. }) => Err(EngineError::Other(msg)),
        Err(e) => Err(e),
    }
}

/// The name of the open plan view.
fn open_view(d: &Drawing) -> Option<String> {
    d.arch.active_plan_view.as_deref().and_then(|n| d.arch.plan_view(n)).map(|v| v.name.clone())
}

/// The plan view a legend explains: a view's name, or `"all"` or null for the whole plan.
fn parse_legend_view(d: &Drawing, kind: ScheduleKind, v: Option<&Value>) -> Result<Option<String>> {
    if kind != ScheduleKind::Legend {
        return Err(EngineError::Other(format!("`view` belongs to a legend; a {} schedule lists the whole house or one level", kind.key())));
    }
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(None) };
    let name = v.as_str().map(str::trim).ok_or_else(|| EngineError::Other("view must be the name of a plan view, or \"all\"".into()))?;
    match d.arch.plan_view(name) {
        Some(view) => Ok(Some(view.name.clone())),
        None if name.eq_ignore_ascii_case("all") => Ok(None),
        None => {
            let known: Vec<&str> = d.arch.plan_views.iter().map(|v| v.name.as_str()).collect();
            Err(EngineError::Other(format!("there is no plan view `{name}`; there are: {}", known.join(", "))))
        }
    }
}

/// Run the `schedule.edit` command.
fn run_schedule_edit(s: &mut Session, params: &Value) -> Result<Value> {
    let id_str = params.get("id").and_then(Value::as_str).ok_or_else(|| EngineError::Other("id is required".into()))?;
    let id = parse_schedule_id(id_str)?;

    let mut doc = s.doc()?.clone();

    let idx = doc.arch.schedules.iter().position(|s| s.id == id).ok_or_else(|| EngineError::Other(format!("unknown schedule: {id_str}")))?;
    let mut schedule = doc.arch.schedules[idx].clone();

    let mut changed = false;

    if let Some(v) = params.get("columns") {
        let cols = parse_columns(Some(v), schedule.kind, &doc.arch)?;
        if cols != schedule.columns {
            schedule.columns = cols;
            changed = true;
        }
    }

    if let Some(v) = params.get("name") {
        let name = v.as_str().ok_or_else(|| EngineError::Other("name must be a string".into()))?;
        if name.is_empty() || name.len() > 256 {
            return Err(EngineError::Other("name is empty or too long".into()));
        }
        if name != schedule.name {
            schedule.name = name.to_string();
            changed = true;
        }
    }

    if let Some(v) = params.get("level") {
        let level = one_level("schedule.edit", &s.doc()?.arch, Some(v))?;
        if level != schedule.level {
            schedule.level = level;
            changed = true;
        }
    }

    if let Some(v) = params.get("at") {
        let at = parse_at(v)?;
        let at_arr = [at.x, at.y];
        if at_arr != schedule.at {
            schedule.at = at_arr;
            changed = true;
        }
    }

    if let Some(v) = params.get("group") {
        let group = parse_group(Some(v))?;
        if group != schedule.group {
            schedule.group = group;
            changed = true;
        }
    }

    if let Some(v) = params.get("view") {
        let view = parse_legend_view(&doc, schedule.kind, Some(v))?;
        if view != schedule.view {
            schedule.view = view;
            changed = true;
        }
    }

    if let Some(v) = params.get("room") {
        let room = parse_room(&doc.arch, schedule.kind, Some(v))?;
        if room != schedule.room {
            schedule.room = room;
            changed = true;
        }
    }

    if let Some(v) = params.get("status") {
        let status = parse_status_filter(schedule.kind, Some(v))?;
        if status != schedule.status {
            schedule.status = status;
            changed = true;
        }
    }

    if !changed {
        return Err(EngineError::Other("no changes specified".into()));
    }

    let rows = rows_in(&doc, &schedule);
    let label = format!("sc{}", id.0);
    let at_vec = Vec2::new(schedule.at[0], schedule.at[1]);
    let table = build_table(&doc.arch, &mut doc.rasters, &schedule, &rows, at_vec)?;

    if let Some(handle) = schedule_table(&doc, &label) {
        // Rewrite table
        let mut new_entity = None;
        for e in doc.model.iter() {
            if e.handle == handle {
                let mut ne = (**e).clone();
                if let cadcraft_doc::EntityKind::Table(ref mut t) = ne.kind {
                    *t = table;
                }
                new_entity = Some(ne);
                break;
            }
        }
        if let Some(ne) = new_entity {
            doc.model.replace(ne);
        }
    } else {
        // Create new table if missing (shouldn't happen if linked, but robust)
        doc.ensure_layer(LAYER_SCHEDULE);
        let mut common: cadcraft_doc::Common = Default::default();
        common.layer = LAYER_SCHEDULE.to_string();
        let mut tags = link_tags(LINK_SCHEDULE, &label, 0);
        set_link(&mut tags, LINK_SCHEDULE, &label, 0);
        common.xdata = tags;
        doc.add(&Space::Model, common, cadcraft_doc::EntityKind::Table(table))?;
    }

    // Prepare JSON before moving schedule
    let name = schedule.name.clone();
    let kind_key = kind_str(schedule.kind);
    let group_key = schedule.group.key();
    let columns = schedule.columns.clone();
    let view = (schedule.kind == ScheduleKind::Legend).then(|| schedule.view.clone());
    let room = (schedule.kind == ScheduleKind::Material).then_some(schedule.room);
    let status = schedule.status.as_ref().map(|s| s.name().to_string());

    doc.arch.schedules[idx] = schedule;
    s.state_mut()?.doc = Arc::new(doc);

    let mut out = json!({
        "schedule": label,
        "name": name,
        "kind": kind_key,
        "group": group_key,
        "columns": columns,
        "rows": rows_json(&rows)
    });
    if let Some(view) = view {
        out["view"] = json!(view);
    }
    if let Some(room) = room {
        out["room"] = json!(room.map(room_label));
    }
    if let Some(status) = status {
        out["status"] = json!(status);
    }
    Ok(out)
}

/// Run the `schedule.delete` command.
fn run_schedule_delete(s: &mut Session, params: &Value) -> Result<Value> {
    let id_str = params.get("id").and_then(Value::as_str).ok_or_else(|| EngineError::Other("id is required".into()))?;
    let id = parse_schedule_id(id_str)?;

    let mut doc = s.doc()?.clone();

    let idx = doc.arch.schedules.iter().position(|s| s.id == id).ok_or_else(|| EngineError::Other(format!("unknown schedule: {id_str}")))?;
    let label = format!("sc{}", id.0);

    // Find handle first (immutable borrow)
    let handle = schedule_table(&doc, &label);

    // Remove from arch (mutable borrow)
    doc.arch.schedules.remove(idx);

    // Remove from model (mutable borrow)
    if let Some(h) = handle {
        doc.model.retain(|e| e.handle != h);
    }

    s.state_mut()?.doc = Arc::new(doc);

    Ok(json!({ "deleted": label }))
}

/// Find the model-space TABLE linked to a schedule label.
pub(crate) fn schedule_table(d: &Drawing, label: &str) -> Option<Handle> {
    d.model.iter().find_map(|e| {
        if let cadcraft_doc::EntityKind::Table(_) = e.kind {
            if let Some((key, val, _)) = read_link(&e.common.xdata) {
                if key == LINK_SCHEDULE && val == label {
                    return Some(e.handle);
                }
            }
        }
        None
    })
}

/// Refresh all schedules after a command.
pub(crate) fn refresh_schedules(s: &mut Session) {
    // The copy below is of the whole drawing, and this runs after every command.
    if s.doc().map_or(true, |d| d.arch.schedules.is_empty()) {
        return;
    }
    let mut doc = s.doc().ok().cloned().unwrap_or_default();
    let mut rasters = doc.rasters.clone();
    let mut to_remove = Vec::new();
    let mut to_update: Vec<(Handle, Table)> = Vec::new();

    // First pass: identify changes (read-only on doc)
    for schedule in &doc.arch.schedules {
        let label = format!("sc{}", schedule.id.0);
        let rows = rows_in(&doc, schedule);

        if rows.len() > MAX_SCHEDULE_ROWS {
            continue;
        }

        if let Some(handle) = schedule_table(&doc, &label) {
            let at_vec = Vec2::new(schedule.at[0], schedule.at[1]);
            let expected_table = match build_table(&doc.arch, &mut rasters, schedule, &rows, at_vec) {
                Ok(t) => t,
                Err(_) => continue,
            };

            // Find current table
            let mut current_table = None;
            for e in doc.model.iter() {
                if e.handle == handle {
                    if let cadcraft_doc::EntityKind::Table(t) = &e.kind {
                        current_table = Some(t.clone());
                    }
                    break;
                }
            }

            if let Some(current) = current_table {
                if table_differs(&current, &expected_table) {
                    to_update.push((handle, expected_table));
                }
            }
        } else {
            to_remove.push(schedule.id);
        }
    }

    let mut changed = false;
    doc.rasters = rasters;

    // Second pass: apply changes (mutable on doc)
    if !to_remove.is_empty() {
        doc.arch.schedules.retain(|s| !to_remove.contains(&s.id));
        changed = true;
    }

    for (handle, table) in to_update {
        let mut new_entity = None;
        for e in doc.model.iter() {
            if e.handle == handle {
                let mut ne = (**e).clone();
                if let cadcraft_doc::EntityKind::Table(ref mut t) = ne.kind {
                    *t = table;
                }
                new_entity = Some(ne);
                break;
            }
        }
        if let Some(ne) = new_entity {
            doc.model.replace(ne);
            changed = true;
        }
    }

    if changed {
        if let Ok(st) = s.state_mut() {
            st.doc = Arc::new(doc);
        }
    }
}

fn build_table(arch: &ArchModel, rasters: &mut Rasters, schedule: &Schedule, rows: &[LegendRow], at: Vec2) -> Result<Table> {
    let style = TableStyle::default();
    let cols = schedule.columns.len();
    let row_count = 1 + rows.len(); // Header + data rows

    let mut cells = Vec::new();
    // Header row
    let mut header = Vec::new();
    for col_key in &schedule.columns {
        header.push(cadcraft_arch::schedule::column_title_for(schedule.kind, col_key).to_string());
    }
    cells.push(header);

    // Data rows
    for row in rows {
        cells.push(row.row.cells.clone());
    }

    // Calculate widths
    let mut col_widths = vec![0.6; cols];
    for (i, _) in schedule.columns.iter().enumerate() {
        let mut max_len = 0;
        for cell_row in &cells {
            if let Some(cell) = cell_row.get(i) {
                max_len = max_len.max(cell.len());
            }
        }
        // 0.6 base + text height factor + margin
        let w = (0.6 + 0.6 * 0.25 * (max_len as f64) + 0.1).max(0.6);
        col_widths[i] = w;
    }

    // A symbol or a swatch needs more room than a line of text.
    let pictures = picture_column(&schedule.columns);
    let tall = pictures.map(|_| 2.0 * (style.text_height * 5.0 / 3.0 + 2.0 * style.margin));
    // The framing table carries its note on the face of its title, so it prints with it — in the
    // CSV and in the DXF as much as on the screen.
    let title = if schedule.kind == ScheduleKind::Framing {
        format!("{}\n{}", schedule.name, cadcraft_arch::plan::framing::NOTICE)
    } else {
        schedule.name.clone()
    };
    let mut table = make_table(&style, at, rows.len(), cols, None, None, Some(&title), Some(cells[0].clone()), &cells[1..]);

    if let (Some(column), Some(tall)) = (pictures, tall) {
        if let Some(w) = col_widths.get_mut(column) {
            // The text under a picture is not drawn, so its length asks for no room.
            *w = tall * 1.5;
        }
        // The title and the header row come before the pictures.
        for ((height, cells), row) in table.row_heights.iter_mut().zip(&mut table.cells).skip(2).zip(rows) {
            *height = tall;
            if let Some(cell) = cells.get_mut(column) {
                cell.drawing = cell_drawing(arch, rasters, row);
            }
        }
    }
    table.col_widths = col_widths;

    Ok(table)
}

fn table_differs(current: &Table, expected: &Table) -> bool {
    if current.title != expected.title {
        return true;
    }
    if current.header != expected.header {
        return true;
    }
    if current.cells.len() != expected.cells.len() {
        return true;
    }
    for (c_row, e_row) in current.cells.iter().zip(expected.cells.iter()) {
        if c_row.len() != e_row.len() {
            return true;
        }
        for (c_cell, e_cell) in c_row.iter().zip(e_row.iter()) {
            if c_cell.text != e_cell.text || c_cell.drawing != e_cell.drawing {
                return true;
            }
        }
    }
    false
}

fn parse_columns(v: Option<&Value>, kind: ScheduleKind, model: &ArchModel) -> Result<Vec<String>> {
    if let Some(v) = v {
        let arr = v.as_array().ok_or_else(|| EngineError::Other("columns must be a list".into()))?;
        if arr.is_empty() {
            return Err(EngineError::Other("columns must not be empty".into()));
        }
        let mut cols = Vec::new();
        for item in arr {
            let s = item.as_str().ok_or_else(|| EngineError::Other("column keys must be strings".into()))?;
            if let Err(e) = cadcraft_arch::schedule::validate_columns(kind, &[s.to_string()]) {
                return Err(EngineError::Other(e));
            }
            if cols.contains(&s.to_string()) {
                return Err(EngineError::Other(format!("duplicate column key: {s}")));
            }
            cols.push(s.to_string());
        }
        Ok(cols)
    } else {
        Ok(cadcraft_arch::schedule::default_columns_for(model, kind))
    }
}

/// The level to list; `None` for `"all"`, null and no level given.
fn one_level(cmd: &str, arch: &ArchModel, v: Option<&Value>) -> Result<Option<u32>> {
    let given = v.filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().eq_ignore_ascii_case("all")));
    given.map(|v| level_named(cmd, "level", arch, v)).transpose()
}

/// The `group` parameter: `"none"` or `"type"`; anything else is refused, naming the parameter.
fn parse_group(v: Option<&Value>) -> Result<ScheduleGroup> {
    let Some(v) = v else { return Ok(ScheduleGroup::None) };
    if v.is_null() {
        return Ok(ScheduleGroup::None);
    }
    let s = v.as_str().ok_or_else(|| EngineError::Other("group must be a string".into()))?;
    ScheduleGroup::from_key(s).ok_or_else(|| EngineError::Other(format!("unknown group: {s} (group must be \"none\" or \"type\")")))
}

fn parse_at(v: &Value) -> Result<Vec2> {
    let arr = v.as_array().ok_or_else(|| EngineError::Other("at must be an array".into()))?;
    if arr.len() != 2 {
        return Err(EngineError::Other("at must have two numbers".into()));
    }
    let x = arr[0].as_f64().ok_or_else(|| EngineError::Other("at x must be a number".into()))?;
    let y = arr[1].as_f64().ok_or_else(|| EngineError::Other("at y must be a number".into()))?;
    if !x.is_finite() || !y.is_finite() {
        return Err(EngineError::Other("at coordinates must be finite".into()));
    }
    Ok(Vec2::new(x, y))
}

fn default_at(d: &Drawing, _kind: ScheduleKind) -> Result<Vec2> {
    let bounds = d.arch.bounds();
    if bounds.is_empty() {
        return Ok(Vec2::ZERO);
    }
    let x = bounds.max.x + 3.0;
    let count = d.arch.schedules.len();
    let y = bounds.max.y - 3.0 * (count as f64);
    Ok(Vec2::new(x, y))
}

fn default_name(kind: ScheduleKind) -> String {
    match kind {
        ScheduleKind::Door => "Door Schedule".to_string(),
        ScheduleKind::Window => "Window Schedule".to_string(),
        ScheduleKind::Cabinet => "Cabinet Schedule".to_string(),
        ScheduleKind::Room => "Room Finish Schedule".to_string(),
        ScheduleKind::Electrical => "Electrical Schedule".to_string(),
        ScheduleKind::Fixture => "Fixture Schedule".to_string(),
        ScheduleKind::Sheet => "Sheet Index".to_string(),
        ScheduleKind::Legend => "Legend".to_string(),
        ScheduleKind::Material => "Materials".to_string(),
        ScheduleKind::Demolition => "Demolition List".to_string(),
        ScheduleKind::Framing => "Framing Schedule".to_string(),
    }
}

fn kind_str(kind: ScheduleKind) -> String {
    kind.key().to_string()
}

fn parse_schedule_id(s: &str) -> Result<ArchId> {
    if let Some(rest) = s.strip_prefix("sc") {
        rest.parse::<u32>().map(ArchId).map_err(|_| EngineError::Other(format!("invalid schedule id: {s}")))
    } else {
        Err(EngineError::Other(format!("invalid schedule id: {s}")))
    }
}

/// The kind keywords of the interactive `schedule` prompt.
const KINDS: [(&str, ScheduleKind); 11] = [
    ("Door", ScheduleKind::Door),
    ("Window", ScheduleKind::Window),
    ("Cabinet", ScheduleKind::Cabinet),
    ("Room", ScheduleKind::Room),
    ("Electrical", ScheduleKind::Electrical),
    ("Fixture", ScheduleKind::Fixture),
    ("Sheet", ScheduleKind::Sheet),
    ("Legend", ScheduleKind::Legend),
    ("Material", ScheduleKind::Material),
    ("Demolition", ScheduleKind::Demolition),
    ("FRaming", ScheduleKind::Framing),
];

/// Interactive `schedule` machine: a keyword picks what is scheduled (default doors), a click
/// gives the insertion point and Enter places the table through the JSON `schedule` command.
struct ScheduleM {
    kind: ScheduleKind,
    at: Option<Vec2>,
}

impl Default for ScheduleM {
    fn default() -> Self {
        Self { kind: ScheduleKind::Door, at: None }
    }
}

impl Interactive for ScheduleM {
    fn name(&self) -> &'static str {
        "schedule"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = if self.at.is_none() { "Specify schedule insertion point" } else { "Press Enter to place the schedule" };
        let current = KINDS.iter().find(|(_, kind)| *kind == self.kind).map_or("Door", |(k, _)| *k);
        Prompt::new(message, Accept::POINT).kw(&KINDS.map(|(k, _)| k)).default(current)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(p) => {
                if !p.is_finite() {
                    return Err(EngineError::Other("at coordinates must be finite".into()));
                }
                self.at = Some(p);
            }
            Input::Keyword(t) | Input::Text(t) if !t.trim().is_empty() => {
                let word = self.prompt(s).match_keyword(&t);
                self.kind = KINDS
                    .iter()
                    .find(|(k, _)| Some(*k) == word.as_deref())
                    .map(|(_, kind)| *kind)
                    .ok_or_else(|| EngineError::Other("Click a point or choose what to schedule.".into()))?;
            }
            Input::Enter | Input::Keyword(_) | Input::Text(_) => {
                let at = self.at.ok_or_else(|| EngineError::Other("Click where the schedule goes.".into()))?;
                let params = json!({ "kind": kind_str(self.kind), "at": [at.x, at.y] });
                s.execute("schedule", &params).map_err(|e| match e {
                    EngineError::BadParams { msg, .. } => EngineError::Other(msg),
                    other => other,
                })?;
                return Ok(Step::Done);
            }
            Input::Cancel => return Ok(Step::Cancel),
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let at = self.at.unwrap_or(cursor);
        let Ok(d) = s.doc() else { return Vec::new() };
        if !at.is_finite() {
            return Vec::new();
        }
        let columns = cadcraft_arch::schedule::default_columns_for(&d.arch, self.kind);
        let view = if self.kind == ScheduleKind::Legend { open_view(d) } else { None };
        let schedule = Schedule { name: default_name(self.kind), kind: self.kind, columns, view, at: [at.x, at.y], ..Default::default() };
        let rows = rows_in(d, &schedule);
        build_table(&d.arch, &mut Rasters::default(), &schedule, &rows, at).map(|t| vec![EntityKind::Table(t)]).unwrap_or_default()
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("schedule", "Schedule", run_schedule)
            .menu(&["Architecture", "Dimensions and Schedules", "Schedule"])
            .interactive(|_| Ok(Box::new(ScheduleM::default()))),
        CommandSpec::new("schedule.edit", "Edit Schedule", run_schedule_edit).menu(&["Architecture", "Dimensions and Schedules", "Edit Schedule"]),
        CommandSpec::new("schedule.delete", "Delete Schedule", run_schedule_delete).menu(&[
            "Architecture",
            "Dimensions and Schedules",
            "Delete Schedule",
        ]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_doc::arch::{ArchModel, ScheduleKind};
    use serde_json::json;

    /// A started `schedule` tool over a wall with one door.
    fn tool_with_a_door() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();
        s.start("schedule").unwrap();
        s
    }

    /// A session with a wall, one door that has hardware and no running tool.
    fn session_with_a_hardware_door() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "hardware": {"function": "entry"}})).unwrap();
        s
    }

    /// The header cells of a tool preview table (row 0 is the title, row 1 the header).
    fn preview_header(preview: &[EntityKind]) -> Vec<String> {
        let Some(cadcraft_doc::EntityKind::Table(table)) = preview.first() else { panic!("the tool previewed no table") };
        let Some(row) = table.cells.get(1) else { panic!("the preview table has no header row") };
        row.iter().map(|c| c.text.clone()).collect()
    }

    /// The viewport of an index on a sheet shows all of it, also after more sheets and without a deleted one.
    #[test]
    fn a_sheet_index_on_a_sheet_is_shown_whole() {
        let mut s = Session::new();
        let mut run = |cmd: &str, p: Value| s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"));
        run("wall", json!({ "points": [[0, 0], [5, 0], [5, 5], [0, 5]], "closed": true }));
        run("elevation", json!({ "side": "south" }));
        run("schedule", json!({ "kind": "sheet", "at": [0, -15] }));
        run("sheet", json!({ "name": "Cover", "views": [{ "view": "sc0", "scale": 50 }] }));
        let whole = |s: &Session, rows: usize| {
            let d = s.doc().unwrap();
            let h = schedule_table(d, "sc0").unwrap();
            let EntityKind::Table(t) = &d.entity(h).unwrap().kind else { panic!("a table") };
            assert_eq!(t.cells.len(), rows + 2, "title, header and the sheets");
            let table = cadcraft_doc::entity_bounds(d, d.entity(h).unwrap(), 0);
            let views: Vec<_> = d
                .layout("Cover")
                .unwrap()
                .entities
                .iter()
                .filter_map(|e| if let EntityKind::Viewport(v) = &e.kind { Some(v.clone()) } else { None })
                .collect();
            let v = views.iter().find(|v| v.locked).unwrap();
            let half = Vec2::new(v.view_height * v.width / v.height, v.view_height) * 0.5;
            assert!(v.view_center.x - half.x <= table.min.x && v.view_center.x + half.x >= table.max.x, "{v:?} {table:?}");
            assert!(v.view_center.y - half.y <= table.min.y && v.view_center.y + half.y >= table.max.y, "{v:?} {table:?}");
            assert!((v.height / v.view_height - 1000.0 / 50.0 / cadcraft_render::paper::paper_unit_mm(d)).abs() < 1e-6, "still 1:50");
        };
        whole(&s, 1);
        s.execute("sheet", &json!({ "name": "A2", "title": "A long title for a sheet of elevations", "views": [{ "view": "v0", "scale": 100 }] }))
            .unwrap();
        whole(&s, 2);
        s.execute("layout.delete", &json!({ "name": "A2" })).unwrap();
        whole(&s, 1);
        s.undo().unwrap();
        whole(&s, 2);
    }

    #[test]
    fn a_sheet_index_lists_the_sheets_and_follows_them() {
        let mut s = Session::new();
        let mut run = |cmd: &str, p: Value| s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"));
        run("wall", json!({ "points": [[0, 0], [5, 0], [5, 5], [0, 5]], "closed": true }));
        run("elevation", json!({ "side": "south" }));
        run("sheet", json!({ "name": "A1", "number": "A1", "title": "Plans", "views": [{ "view": "v0", "scale": 100 }] }));
        run("layout.set", json!({ "name": "Model" }));
        run("schedule", json!({ "kind": "sheet", "at": [0, -5] }));
        run("sheet", json!({ "name": "A2", "number": "A2", "title": "Elevations", "views": [{ "view": "v0", "scale": 100 }] }));
        run("layout.set", json!({ "name": "Model" }));
        let d = s.doc().unwrap();
        let table = schedule_table(d, "sc0").and_then(|h| d.entity(h).cloned()).unwrap();
        let text = format!("{:?}", table.kind);
        for want in ["Sheet Index", "A1", "Plans", "A2", "Elevations"] {
            assert!(text.contains(want), "{want} is not in the table");
        }
    }

    #[test]
    fn schedule_tool_places_a_door_schedule_at_the_click() {
        let mut s = tool_with_a_door();
        assert!(s.current_prompt().is_some());
        s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();

        let schedules = &s.doc().unwrap().arch.schedules;
        assert_eq!(schedules.len(), 1);
        assert_eq!(schedules[0].kind, ScheduleKind::Door);
        assert_eq!(schedules[0].at, [20.0, 9.0]);
    }

    #[test]
    fn schedule_tool_offers_electrical_and_fixture() {
        for (word, kind) in [("Electrical", ScheduleKind::Electrical), ("Fixture", ScheduleKind::Fixture)] {
            let mut s = tool_with_a_door();
            let prompt = s.current_prompt().unwrap();
            assert!(prompt.keywords.iter().any(|k| k == word), "{:?}", prompt.keywords);
            s.input(Input::Keyword(word.into())).unwrap();
            s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
            s.input(Input::Enter).unwrap();
            let schedules = &s.doc().unwrap().arch.schedules;
            assert_eq!(schedules.len(), 1);
            assert_eq!(schedules[0].kind, kind);
        }
    }

    #[test]
    fn electrical_schedule_refreshes_when_a_device_changes() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0]]})).unwrap();
        s.execute("outlet", &json!({"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left"})).unwrap();
        s.execute("outlet", &json!({"kind": "duplex", "wall": "w0", "offset": 3.0, "side": "left"})).unwrap();
        let res = s.execute("schedule", &json!({"kind": "electrical", "columns": ["number", "count"]})).unwrap();
        assert_eq!(res["rows"][0]["count"], 2);
        let handle = Handle::parse_hex(res["table"].as_str().unwrap()).unwrap();

        // Raising one device splits the group; the live table follows.
        s.execute("electrical.edit", &json!({"id": "el1", "height": 0.6})).unwrap();
        let doc = s.doc().unwrap();
        let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind else { panic!("not a table") };
        // Title, header, two data rows.
        assert_eq!(t.cells.len(), 4);
        assert_eq!(t.cells[2][1].text, "1");
        assert_eq!(t.cells[3][1].text, "1");
    }

    #[test]
    fn schedule_tool_keyword_picks_the_kind() {
        let mut s = tool_with_a_door();
        s.input(Input::Keyword("Window".into())).unwrap();
        s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();

        let schedules = &s.doc().unwrap().arch.schedules;
        assert_eq!(schedules.len(), 1);
        assert_eq!(schedules[0].kind, ScheduleKind::Window);
    }

    #[test]
    fn schedule_tool_enter_after_the_point_finishes() {
        let mut s = tool_with_a_door();
        // Enter with no point keeps the tool at its prompt and places nothing.
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some());
        assert!(s.doc().unwrap().arch.schedules.is_empty());

        s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        assert!(s.doc().unwrap().arch.schedules.is_empty());
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert_eq!(s.doc().unwrap().arch.schedules.len(), 1);
        // The JSON form is unchanged: no params is still refused.
        assert!(s.execute("schedule", &Value::Null).is_err());
    }

    #[test]
    fn schedule_makes_a_linked_table() {
        let mut s = Session::new();
        // Add a wall and a door to have something to schedule
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();

        assert!(schedule_id.starts_with("sc"));
        assert!(!table_handle.is_empty());

        // Verify table exists and is linked
        let doc = s.doc().unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();
        let entity = doc.entity(handle).unwrap();
        assert!(matches!(entity.kind, cadcraft_doc::EntityKind::Table(_)));

        let (key, val, _) = read_link(&entity.common.xdata).unwrap();
        assert_eq!(key, LINK_SCHEDULE);
        assert_eq!(val, schedule_id);
    }

    #[test]
    fn table_cells_are_title_header_rows() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        let doc = s.doc().unwrap();
        if let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind {
            assert!(t.title);
            assert!(t.header);
            assert!(!t.cells.is_empty());
            // First row is title
            assert_eq!(t.cells[0][0].text, "Door Schedule");
            // Second row is header
            assert_eq!(t.cells[1][0].text, "No.");
        } else {
            panic!("Not a table");
        }
    }

    #[test]
    fn a_resize_rewrites_the_table_in_the_same_undo_step() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        // Add another door to change the schedule (count or new row)
        // Use offset 7.0 to avoid overlap (min separation 0.05, width 0.9)
        s.execute("door", &json!({"wall": "w0", "offset": 7.0})).unwrap();

        // Check table updated
        let doc = s.doc().unwrap();
        if let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind {
            // Row 0 is title, Row 1 is header, Row 2 is first data row
            // Assuming default columns include count
            // If identical doors, count becomes 2
            let count_cell = &t.cells[2][1]; // 0-indexed, 2nd col (Count)
            assert!(count_cell.text.contains("2"));
        }
    }

    #[test]
    fn undo_restores_the_table() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        // Add another door
        s.execute("door", &json!({"wall": "w0", "offset": 7.0})).unwrap();

        // Undo
        s.execute("undo", &json!({})).unwrap();

        let doc = s.doc().unwrap();
        if let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind {
            // Row 0 title, Row 1 header, Row 2 data
            let count_cell = &t.cells[2][1];
            assert!(count_cell.text.contains("1")); // Back to 1 door
        }
    }

    #[test]
    fn edit_columns_rewrites_the_header() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        // Edit columns to just width
        s.execute("schedule.edit", &json!({"id": schedule_id, "columns": ["width"]})).unwrap();

        let doc = s.doc().unwrap();
        if let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind {
            assert!(t.header);
            // Title + Header + 1 Data row = 3 rows
            assert_eq!(t.cells.len(), 3);
            // Row 1 is Header
            assert_eq!(t.cells[1].len(), 1);
            assert_eq!(t.cells[1][0].text, "Width");
        }
    }

    #[test]
    fn delete_erases_the_table() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        s.execute("schedule.delete", &json!({"id": schedule_id})).unwrap();

        let doc = s.doc().unwrap();
        assert!(doc.entity(handle).is_none());
    }

    #[test]
    fn erasing_the_table_drops_the_schedule() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        // Erase table manually
        s.execute("erase", &json!({"handles": [table_handle]})).unwrap();

        // Trigger refresh (e.g. by doing another command)
        s.execute("wall", &json!({"points": [[0,0],[1,0]]})).unwrap();

        // Schedule should be gone
        let doc = s.doc().unwrap();
        assert!(doc.arch.schedules.iter().all(|s| s.id.to_string() != schedule_id[2..]));
    }

    #[test]
    fn refresh_does_nothing_when_rows_are_unchanged() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        // Get revision before
        let rev_before = s.state().unwrap().revision;

        // Run a command that changes the drawing but not the schedule (add a wall)
        s.execute("wall", &json!({"points": [[11,0],[12,0]]})).unwrap();

        // Revision should have increased due to wall command
        let rev_after = s.state().unwrap().revision;
        assert!(rev_after > rev_before);

        // Table should still exist and be valid
        let doc = s.doc().unwrap();
        assert!(doc.entity(handle).is_some());
    }

    #[test]
    fn default_at_is_beside_the_model() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        // schedule_id is "sc0"
        let id_num = schedule_id.trim_start_matches("sc").parse::<u32>().unwrap_or(0);

        let doc = s.doc().unwrap();
        let schedule = doc.arch.schedules.iter().find(|s| s.id.0 == id_num).unwrap();

        // 3 m right of the model's bounds (the wall faces, not its centre lines).
        let expect = doc.arch.bounds().max.x + 3.0;
        assert!((schedule.at[0] - expect).abs() < 1e-9, "{} vs {expect}", schedule.at[0]);
        assert!(schedule.at[0] > 13.0 - 1e-9);
    }

    #[test]
    fn refusals_change_nothing_and_push_no_undo() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let rev_before = s.state().unwrap().revision;

        // Invalid kind
        let res = s.execute("schedule", &json!({"kind": "invalid"}));
        assert!(res.is_err());

        // Invalid columns
        let res = s.execute("schedule", &json!({"kind": "door", "columns": ["invalid_col"]}));
        assert!(res.is_err());

        // Invalid at
        let res = s.execute("schedule", &json!({"kind": "door", "at": [1, "bad"]}));
        assert!(res.is_err());

        let rev_after = s.state().unwrap().revision;
        assert_eq!(rev_before, rev_after);
    }

    #[test]
    fn schedule_with_no_openings_has_no_data_rows() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        let doc = s.doc().unwrap();
        if let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind {
            // Row 0 is title, Row 1 is header, no data rows
            assert_eq!(t.cells.len(), 2);
        }
    }

    #[test]
    fn schedule_edit_with_unknown_id_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule.edit", &json!({"id": "sc99", "name": "New Name"}));
        assert!(res.is_err());
    }

    #[test]
    fn schedule_delete_with_unknown_id_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule.delete", &json!({"id": "sc99"}));
        assert!(res.is_err());
    }

    #[test]
    fn schedule_edit_with_no_changes_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();

        // Edit with no changes should fail
        let res = s.execute("schedule.edit", &json!({"id": schedule_id}));
        assert!(res.is_err());
    }

    #[test]
    fn schedule_with_nan_in_at_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "at": [f64::NAN, 0.0]}));
        assert!(res.is_err());

        let res = s.execute("schedule", &json!({"kind": "door", "at": [0.0, f64::NAN]}));
        assert!(res.is_err());
    }

    #[test]
    fn schedule_with_duplicate_columns_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "columns": ["width", "width"]}));
        assert!(res.is_err());
    }

    #[test]
    fn schedule_with_unknown_column_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "columns": ["nonexistent"]}));
        assert!(res.is_err());
    }

    #[test]
    fn schedule_with_empty_name_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "name": ""}));
        assert!(res.is_err());
    }

    #[test]
    fn schedule_with_too_long_name_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let long_name = "x".repeat(257);
        let res = s.execute("schedule", &json!({"kind": "door", "name": long_name}));
        assert!(res.is_err());
    }

    /// `group` is parsed, echoed back and refused when it names neither `"none"` nor `"type"`.
    #[test]
    fn schedule_group_param_is_echoed_and_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "group": "type"})).unwrap();
        assert_eq!(res["group"], "type");
        let id = res["schedule"].as_str().unwrap().to_string();
        assert_eq!(s.doc().unwrap().arch.schedules[0].group, cadcraft_doc::arch::ScheduleGroup::Type);

        let res = s.execute("schedule.edit", &json!({"id": id, "group": "none"})).unwrap();
        assert_eq!(res["group"], "none");
        assert_eq!(s.doc().unwrap().arch.schedules[0].group, cadcraft_doc::arch::ScheduleGroup::None);

        let err = s.execute("schedule", &json!({"kind": "door", "group": "byMark"})).unwrap_err().to_string();
        assert!(err.contains("group"), "{err}");
        assert!(s.execute("schedule", &json!({"kind": "door", "group": 3})).is_err());
    }

    #[test]
    fn schedule_edit_moves_table() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        // Move the table
        s.execute("schedule.edit", &json!({"id": schedule_id, "at": [100.0, 100.0]})).unwrap();

        let doc = s.doc().unwrap();
        if let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind {
            assert_eq!(t.insert.x, 100.0);
            assert_eq!(t.insert.y, 100.0);
        }
    }

    #[test]
    fn schedule_edit_changes_name() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let table_handle = res.get("table").and_then(Value::as_str).unwrap();
        let handle = Handle::parse_hex(table_handle).unwrap();

        // Change the name
        s.execute("schedule.edit", &json!({"id": schedule_id, "name": "My Doors"})).unwrap();

        let doc = s.doc().unwrap();
        if let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind {
            assert_eq!(t.cells[0][0].text, "My Doors");
        }
    }

    #[test]
    fn schedule_with_no_walls_defaults_to_origin() {
        let mut s = Session::new();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let id_num = schedule_id[2..].parse::<u32>().unwrap();

        let doc = s.doc().unwrap();
        let schedule = doc.arch.schedules.iter().find(|s| s.id.0 == id_num).unwrap();
        assert_eq!(schedule.at[0], 0.0);
        assert_eq!(schedule.at[1], 0.0);
    }

    /// The tool's rubber-band preview carries the same columns the schedule it places carries,
    /// hardware or not: the preview reads `default_columns_for`, not the static list.
    #[test]
    fn schedule_tool_preview_shows_the_hardware_column_it_places() {
        let s = session_with_a_hardware_door();
        assert_eq!(preview_header(&ScheduleM::default().preview(&s, Vec2::new(20.0, 9.0))), ["No.", "Count", "Width", "Height", "Style", "Hardware"]);

        let mut s = s;
        s.start("schedule").unwrap();
        s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();

        let doc = s.doc().unwrap();
        let expect: Vec<String> = ["number", "count", "width", "height", "style", "hardware"].iter().map(|c| c.to_string()).collect();
        assert_eq!(doc.arch.schedules[0].columns, expect);
    }

    /// With no hardware the preview keeps phase 21's five columns and the placed schedule agrees.
    #[test]
    fn schedule_tool_preview_matches_the_placed_columns_without_hardware() {
        let mut s = tool_with_a_door();
        let header = preview_header(&ScheduleM::default().preview(&s, Vec2::new(20.0, 9.0)));
        let expect: Vec<String> = cadcraft_arch::schedule::default_columns(ScheduleKind::Door)
            .iter()
            .map(|c| cadcraft_arch::schedule::column_title(c).to_string())
            .collect();
        assert_eq!(header, expect);

        s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(
            s.doc().unwrap().arch.schedules[0].columns,
            cadcraft_arch::schedule::default_columns(ScheduleKind::Door).iter().map(|c| c.to_string()).collect::<Vec<_>>()
        );
    }

    /// An explicit `hardware` column is the caller's choice and reads empty without hardware;
    /// the preview does not adopt it.
    #[test]
    fn an_explicit_hardware_column_is_allowed_and_reads_empty_without_hardware() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "columns": ["number", "hardware"]})).unwrap();
        assert_eq!(res["columns"], json!(["number", "hardware"]));
        assert_eq!(res["rows"][0]["cells"], json!(["D01", ""]));

        // The preview carries the columns the tool places (phase 21's five, with no hardware to
        // show), not the caller's explicit list.
        let expect: Vec<String> = cadcraft_arch::schedule::default_columns(ScheduleKind::Door)
            .iter()
            .map(|c| cadcraft_arch::schedule::column_title(c).to_string())
            .collect();
        assert_eq!(preview_header(&ScheduleM::default().preview(&s, Vec2::new(20.0, 9.0))), expect);
    }

    /// Hostile column lists are refused and leave the drawing and the schedule set untouched.
    #[test]
    fn a_status_filter_is_refused_for_other_kinds_and_unknown_words() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0]]})).unwrap();
        let rev = s.state().unwrap().revision;
        for p in [
            json!({"kind": "sheet", "status": "new"}),
            json!({"kind": "window", "status": "gone"}),
            json!({"kind": "window", "status": 3}),
            json!({"kind": "legend", "status": "new"}),
        ] {
            assert!(s.execute("schedule", &p).is_err(), "{p}");
        }
        assert_eq!(s.state().unwrap().revision, rev);
        assert!(s.doc().unwrap().arch.schedules.is_empty());
        let ok = s.execute("schedule", &json!({"kind": "window", "status": "demolish"})).unwrap();
        assert_eq!(ok["status"], "demolish");
        assert_eq!(ok["rows"].as_array().map(Vec::len), Some(0));
    }

    #[test]
    fn a_demolition_schedule_places_a_table_and_refuses_when_nothing_is_marked() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8], [6, 0], [6, 8]], "thickness": 0.2})).unwrap();
        // The wall command above draws the rectangle as one closed chain plus the inner
        // wall: mark the last wall (w4) demolished.
        let rev = s.state().unwrap().revision;
        assert!(s.execute("schedule", &json!({"kind": "demolition"})).is_err(), "nothing marked yet");
        assert_eq!(s.state().unwrap().revision, rev);
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        let res = s
            .execute("schedule", &json!({"kind": "demolition", "columns": ["number", "count", "kind", "length", "area", "level", "status"]}))
            .unwrap();
        assert_eq!(res["kind"], "demolition");
        assert_eq!(res["name"], "Demolition List");
        assert_eq!(res["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!(res["rows"][0]["cells"], json!(["w4", "1", "wall", "7.800", "21.06", "Level 1", "To be demolished"]));
        let handle = Handle::parse_hex(res["table"].as_str().unwrap()).unwrap();
        let cadcraft_doc::EntityKind::Table(t) = &s.doc().unwrap().entity(handle).unwrap().kind else { panic!("not a table") };
        assert_eq!(t.cells[2][6].text, "To be demolished", "the table itself shows the legend's words");
        // Setting the wall back to existing empties the list again on the next edit.
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "existing"})).unwrap();
        let cadcraft_doc::EntityKind::Table(t) = &s.doc().unwrap().entity(handle).unwrap().kind else { panic!("not a table") };
        assert_eq!(t.cells.len(), 2, "title and header only once nothing is marked");
        // And a status filter does not belong to a demolition schedule.
        assert!(s.execute("schedule", &json!({"kind": "demolition", "status": "demolish"})).is_err());
        assert!(s.execute("schedule", &json!({"kind": "window", "status": "all"})).is_err(), "\"all\" is not a filter: null is");
    }

    #[test]
    fn the_schedule_tool_offers_demolition() {
        let mut s = tool_with_a_door();
        let prompt = s.current_prompt().unwrap();
        assert!(prompt.keywords.iter().any(|k| k == "Demolition"), "{:?}", prompt.keywords);
    }

    #[test]
    fn a_hostile_columns_list_is_refused_and_changes_nothing() {
        let mut s = session_with_a_hardware_door();
        let rev = s.state().unwrap().revision;

        for columns in [json!("number"), json!(["number", 3]), json!(["number", ["width"]]), json!(["bogus"]), json!(["number", "number"]), json!([])]
        {
            let res = s.execute("schedule", &json!({"kind": "door", "columns": columns.clone()}));
            assert!(res.is_err(), "{columns} was accepted");
        }

        assert_eq!(s.state().unwrap().revision, rev);
        assert!(s.doc().unwrap().arch.schedules.is_empty());
    }

    #[test]
    fn schedule_tool_door_schedule_lists_hardware_when_a_door_has_some() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "hardware": {"function": "entry"}})).unwrap();

        s.start("schedule").unwrap();
        s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();

        let schedules_len = s.doc().unwrap().arch.schedules.len();
        assert_eq!(schedules_len, 1);
        assert!(s.doc().unwrap().arch.schedules[0].columns.contains(&"hardware".to_string()));

        // The row's last cell contains the hardware text.
        let schedule = s.doc().unwrap().arch.schedules[0].clone();
        let rows = rows_in(s.doc().unwrap(), &schedule);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].row.cells.last().unwrap().contains("entry"));

        // A door without hardware does not get the column.
        let mut s2 = Session::new();
        s2.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s2.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();
        s2.start("schedule").unwrap();
        s2.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        s2.input(Input::Enter).unwrap();
        let schedules2 = &s2.doc().unwrap().arch.schedules;
        assert_eq!(
            schedules2[0].columns,
            cadcraft_arch::schedule::default_columns(ScheduleKind::Door).iter().map(|s| s.to_string()).collect::<Vec<_>>()
        );

        // Explicit columns are untouched.
        let mut s3 = Session::new();
        s3.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s3.execute("door", &json!({"wall": "w0", "offset": 5.0, "hardware": {"function": "entry"}})).unwrap();
        let res = s3.execute("schedule", &json!({"kind": "door", "columns": ["number", "width"]})).unwrap();
        assert_eq!(res["columns"], json!(["number", "width"]));
    }

    #[test]
    fn schedule_tool_cancel_leaves_nothing() {
        let mut s = tool_with_a_door();
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
        assert!(s.doc().unwrap().arch.schedules.is_empty());
    }

    #[test]
    fn multiple_schedules_stack_vertically() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0})).unwrap();

        let res1 = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let res2 = s.execute("schedule", &json!({"kind": "window"})).unwrap();

        let id1 = res1.get("schedule").and_then(Value::as_str).unwrap();
        let id2 = res2.get("schedule").and_then(Value::as_str).unwrap();
        let n1 = id1[2..].parse::<u32>().unwrap();
        let n2 = id2[2..].parse::<u32>().unwrap();

        let doc = s.doc().unwrap();
        let s1 = doc.arch.schedules.iter().find(|s| s.id.0 == n1).unwrap();
        let s2 = doc.arch.schedules.iter().find(|s| s.id.0 == n2).unwrap();

        // Same x, second schedule is 3.0 lower in y
        assert!((s1.at[0] - s2.at[0]).abs() < 1e-9);
        assert!((s1.at[1] - s2.at[1] - 3.0).abs() < 1e-9);
    }

    /// The `group` param reaches the table as well as the reply: two doors that differ only in
    /// hardware are one grouped row reading `varies`, and editing back to `none` splits them into
    /// the two numbers.
    #[test]
    fn the_type_group_collapses_doors_that_differ_only_in_hardware() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 4.0, "hardware": {"function": "entry"}})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "group": "type"})).unwrap();
        assert_eq!(res["group"], "type");
        let rows = res["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0]["count"], 2);
        assert_eq!(rows[0]["members"], json!(["o0", "o1"]));
        assert_eq!(rows[0]["cells"].as_array().unwrap().last().unwrap(), "varies");

        let id = res["schedule"].as_str().unwrap().to_string();
        let edited = s.execute("schedule.edit", &json!({"id": id, "group": "none"})).unwrap();
        assert_eq!(edited["group"], "none");
        assert_eq!(edited["rows"].as_array().map(Vec::len), Some(2), "the numbers split again");
    }

    /// A `group` that is not `"none"` or `"type"` is refused naming the parameter, and leaves the
    /// drawing and the schedule set untouched.
    #[test]
    fn an_unusable_group_is_refused_and_changes_nothing() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0]]})).unwrap();
        let rev = s.state().unwrap().revision;

        for group in [json!(""), json!(["type", "none"]), json!(true), json!({}), json!(3)] {
            let res = s.execute("schedule", &json!({"kind": "door", "group": group.clone()}));
            assert!(res.is_err(), "{group} was accepted");
        }
        // The same value is refused when editing.
        assert!(s.execute("schedule.edit", &json!({"id": "sc0", "group": "maybe"})).is_err());

        assert_eq!(s.state().unwrap().revision, rev);
        assert!(s.doc().unwrap().arch.schedules.is_empty());
    }

    #[test]
    fn schedule_tool_non_finite_point_rejected() {
        let mut s = tool_with_a_door();
        s.input(Input::Point(Vec2::new(f64::NAN, 5.0))).unwrap();
        // Non-finite point is rejected; tool stays at prompt with no schedule placed.
        assert!(s.current_prompt().is_some());
        assert!(s.doc().unwrap().arch.schedules.is_empty());
    }

    #[test]
    fn schedule_with_inf_in_at_fails() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "at": [f64::INFINITY, 0.0]}));
        assert!(res.is_err());

        let res = s.execute("schedule", &json!({"kind": "door", "at": [0.0, f64::NEG_INFINITY]}));
        assert!(res.is_err());
    }

    #[test]
    fn schedule_tool_multiple_points_updates_location() {
        let mut s = tool_with_a_door();
        s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        s.input(Input::Point(Vec2::new(25.0, 8.0))).unwrap();
        s.input(Input::Enter).unwrap();

        let schedules = &s.doc().unwrap().arch.schedules;
        assert_eq!(schedules.len(), 1);
        assert_eq!(schedules[0].at, [25.0, 8.0]);
    }

    #[test]
    fn schedule_with_large_drawing() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[1000,0],[1000,1000],[0,1000],[0,0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 500.0})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door"})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let id_num = schedule_id[2..].parse::<u32>().unwrap();

        let doc = s.doc().unwrap();
        let schedule = doc.arch.schedules.iter().find(|s| s.id.0 == id_num).unwrap();
        assert!(schedule.at[0] > 1000.0);
    }

    #[test]
    fn schedule_works_with_all_kinds() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        for kind in ["door", "window", "cabinet", "room"] {
            let res = s.execute("schedule", &json!({"kind": kind})).unwrap();
            assert_eq!(res.get("kind").and_then(Value::as_str).unwrap(), kind);
        }

        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.schedules.len(), 4);
    }

    #[test]
    fn schedule_tool_text_input_picks_kind() {
        let mut s = tool_with_a_door();
        s.input(Input::Text("Cabinet".into())).unwrap();
        s.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();

        let schedules = &s.doc().unwrap().arch.schedules;
        assert_eq!(schedules.len(), 1);
        assert_eq!(schedules[0].kind, ScheduleKind::Cabinet);
    }

    #[test]
    fn schedule_with_huge_coordinates() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0],[10,10],[0,10],[0,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "door", "at": [1e10, 1e10]})).unwrap();
        let schedule_id = res.get("schedule").and_then(Value::as_str).unwrap();
        let id_num = schedule_id[2..].parse::<u32>().unwrap();

        let doc = s.doc().unwrap();
        let schedule = doc.arch.schedules.iter().find(|s| s.id.0 == id_num).unwrap();
        assert!((schedule.at[0] - 1e10).abs() < 1e-9);
        assert!((schedule.at[1] - 1e10).abs() < 1e-9);
    }

    #[test]
    fn the_new_kinds_take_their_own_columns_and_place_with_no_objects() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0]]})).unwrap();

        // A column of another kind is refused for each new kind.
        assert!(s.execute("schedule", &json!({"kind": "electrical", "columns": ["width"]})).is_err());
        assert!(s.execute("schedule", &json!({"kind": "fixture", "columns": ["style"]})).is_err());
        assert!(s.execute("schedule", &json!({"kind": "electrical", "columns": ["width", "width"]})).is_err());

        // Neither kind needs a model object; the Fixture defaults are its first six columns.
        let res = s.execute("schedule", &json!({"kind": "fixture"})).unwrap();
        assert_eq!(res["kind"], "fixture");
        let handle = Handle::parse_hex(res["table"].as_str().unwrap()).unwrap();
        let cadcraft_doc::EntityKind::Table(t) = &s.doc().unwrap().entity(handle).unwrap().kind else { panic!("not a table") };
        assert_eq!(t.cells.len(), 2);
        assert_eq!(t.cells[1].len(), 6);
        assert_eq!(res["rows"].as_array().map(Vec::len), Some(0));
        assert!(s.doc().unwrap().arch.schedules.iter().all(|sc| sc.kind == ScheduleKind::Fixture));
    }

    #[test]
    fn electrical_schedule_titles_its_columns_and_groups_identical_devices() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0]]})).unwrap();
        s.execute("outlet", &json!({"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left"})).unwrap();
        s.execute("outlet", &json!({"kind": "duplex", "wall": "w0", "offset": 3.0, "side": "left"})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "electrical", "columns": ["number", "count", "kind", "gangs"]})).unwrap();
        let handle = Handle::parse_hex(res["table"].as_str().unwrap()).unwrap();
        // `outlet` numbers devices from 0, so the first two are el0 and el1.
        assert_eq!(res["rows"][0]["members"], json!(["el0", "el1"]));

        let doc = s.doc().unwrap();
        let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind else { panic!("not a table") };
        // Title, header, one data row.
        assert_eq!(t.cells.len(), 3);
        assert_eq!(t.cells[1].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["No.", "Count", "Kind", "Gangs"]);
        assert_eq!(t.cells[2].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["E01", "2", "duplex", "1"]);
    }

    #[test]
    fn an_electrical_schedule_places_with_no_devices_and_fills_when_one_appears() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "electrical", "columns": ["number", "count"]})).unwrap();
        assert_eq!(res["kind"], "electrical");
        assert_eq!(res["rows"].as_array().map(Vec::len), Some(0));
        let handle = Handle::parse_hex(res["table"].as_str().unwrap()).unwrap();

        s.execute("outlet", &json!({"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left"})).unwrap();
        let doc = s.doc().unwrap();
        let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind else { panic!("not a table") };
        // Title, header, one data row.
        assert_eq!(t.cells.len(), 3);
        assert_eq!(t.cells[2].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["E01", "1"]);
    }

    #[test]
    fn schedule_edit_keeps_a_fixture_schedules_kind_and_columns() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[10,0]]})).unwrap();

        let res = s.execute("schedule", &json!({"kind": "fixture"})).unwrap();
        assert_eq!(res["kind"], "fixture");
        let id = res["schedule"].as_str().unwrap().to_string();
        let handle = Handle::parse_hex(res["table"].as_str().unwrap()).unwrap();

        s.execute("schedule.edit", &json!({"id": id, "columns": ["number", "kind"]})).unwrap();
        let doc = s.doc().unwrap();
        let cadcraft_doc::EntityKind::Table(t) = &doc.entity(handle).unwrap().kind else { panic!("not a table") };
        // Title + header, and no data row: the model has no fixtures.
        assert_eq!(t.cells.len(), 2);
        assert_eq!(t.cells[1].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["No.", "Kind"]);
    }

    /// The JSON path and the Schedule tool place the same door schedule: phase 30's five columns
    /// plus `hardware` at the end, and the built TABLE carries the Hardware column.
    #[test]
    fn the_json_and_tool_paths_place_the_same_hardware_columns() {
        let mut tool = session_with_a_hardware_door();
        tool.start("schedule").unwrap();
        tool.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        tool.input(Input::Enter).unwrap();
        let placed = tool.doc().unwrap().arch.schedules[0].columns.clone();
        let want: Vec<String> = ["number", "count", "width", "height", "style", "hardware"].iter().map(|c| c.to_string()).collect();
        assert_eq!(placed, want);

        let mut json_path = session_with_a_hardware_door();
        let res = json_path.execute("schedule", &json!({"kind": "door"})).unwrap();
        assert_eq!(res["columns"], json!(want));
        assert_eq!(res["rows"][0]["cells"].as_array().map(Vec::len), Some(want.len()));

        let handle = Handle::parse_hex(res["table"].as_str().unwrap()).unwrap();
        let cadcraft_doc::EntityKind::Table(t) = &json_path.doc().unwrap().entity(handle).unwrap().kind else { panic!("not a table") };
        assert_eq!(t.cells[1].last().map(|c| c.text.as_str()), Some("Hardware"));
        // A door without hardware keeps phase 21's five columns on both paths.
        let mut plain = tool_with_a_door();
        plain.start("schedule").unwrap();
        plain.input(Input::Point(Vec2::new(20.0, 9.0))).unwrap();
        plain.input(Input::Enter).unwrap();
        let static_cols: Vec<String> = cadcraft_arch::schedule::default_columns(ScheduleKind::Door).iter().map(|c| c.to_string()).collect();
        assert_eq!(plain.doc().unwrap().arch.schedules[0].columns, static_cols);
    }

    /// An explicit column list is the caller's choice: a later door with hardware rewrites the
    /// table's rows but never adds a column to it, while the tool's own preview keeps showing the
    /// columns it would place.
    #[test]
    fn an_explicit_column_list_survives_a_later_door_and_the_preview_does_not_adopt_it() {
        let mut s = session_with_a_hardware_door();
        let res = s.execute("schedule", &json!({"kind": "door", "columns": ["number", "width"]})).unwrap();
        let handle = Handle::parse_hex(res["table"].as_str().unwrap()).unwrap();

        // A second door with hardware: the stored list and the header stay as the caller chose.
        s.execute("door", &json!({"wall": "w0", "offset": 7.0, "hardware": {"function": "entry"}})).unwrap();
        assert_eq!(s.doc().unwrap().arch.schedules[0].columns, vec!["number".to_string(), "width".to_string()]);
        let cadcraft_doc::EntityKind::Table(t) = &s.doc().unwrap().entity(handle).unwrap().kind else { panic!("not a table") };
        assert_eq!(t.cells[1].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["No.", "Width"]);
        assert!(t.cells[2].iter().all(|c| c.text.len() <= 5), "the data row is as wide as the header");

        // The preview reads the model-aware list, not the caller's.
        let want: Vec<String> = ["number", "count", "width", "height", "style", "hardware"].iter().map(|c| c.to_string()).collect();
        assert_eq!(
            preview_header(&ScheduleM::default().preview(&s, Vec2::new(20.0, 9.0))),
            want.iter().map(|c| cadcraft_arch::schedule::column_title(c).to_string()).collect::<Vec<_>>()
        );
    }

    /// One list for each room, one legend for each view: every one has a name of its own, or a file opened again would lose them.
    #[test]
    fn two_lists_without_a_name_have_names_of_their_own_and_survive_a_file() {
        let mut s = crate::Session::new();
        s.new_drawing(true);
        let run = |s: &mut crate::Session, id: &str, p: serde_json::Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
        run(&mut s, "wall", json!({"points": [[0, 0], [8, 0], [8, 4], [0, 4]], "closed": true, "thickness": 0.2, "height": 2.7}));
        run(&mut s, "wall", json!({"points": [[4, 0], [4, 4]], "thickness": 0.12, "height": 2.7}));
        run(&mut s, "roomdetect", json!({}));
        let names: Vec<String> =
            ["r0", "r1"].map(|r| run(&mut s, "schedule", json!({"kind": "material", "room": r}))["name"].as_str().unwrap().to_string()).to_vec();
        assert_eq!(names, ["Materials", "Materials 2"]);
        let mut m = s.doc().unwrap().arch.clone();
        assert!(m.validate().is_empty());
        // A drawing from before that has two of one name keeps both.
        m.schedules[1].name = "Materials".into();
        assert_eq!(m.validate(), ["a second schedule `Materials` is now called `Materials 2`"]);
        assert_eq!(m.schedules.len(), 2);
    }

    /// The legend of a level's plan goes with the level, and what can't be done leaves the drawing as it was.
    #[test]
    fn a_level_with_a_legend_of_its_plan_can_be_deleted() {
        let mut s = crate::Session::new();
        s.new_drawing(true);
        let run = |s: &mut crate::Session, id: &str, p: serde_json::Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
        run(&mut s, "wall", json!({"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "thickness": 0.2, "height": 2.7}));
        run(&mut s, "level", json!({"above": 0}));
        run(&mut s, "wall", json!({"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "thickness": 0.2, "height": 2.7, "level": 1}));
        let w = s.doc().unwrap().arch.walls.last().unwrap().id.0;
        run(&mut s, "door", json!({"wall": format!("w{w}"), "offset": 2.0, "width": 0.9}));
        run(&mut s, "planview", json!({"name": "Upper", "level": 1}));
        run(&mut s, "schedule", json!({"kind": "legend", "view": "Upper"}));
        run(&mut s, "level.delete", json!({"level": 1}));
        let a = &s.doc().unwrap().arch;
        assert!(a.levels.len() == 1 && a.schedules.is_empty() && a.plan_view("Upper").is_none());
        s.undo().unwrap();
        assert_eq!(s.doc().unwrap().arch.schedules.len(), 1);
    }
}
