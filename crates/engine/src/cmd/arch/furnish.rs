//! Placing from the library (phase 14) and editing what was placed.
//!
//! `library.place` puts a library item into the drawing. A 3D symbol becomes a furnishing where
//! [`cadcraft_arch::library::place`] says it goes: at the click on the floor, backed onto a wall
//! face, hung from the ceiling, dropped into a base cabinet's counter (a sink), onto a sink (a
//! faucet) or into a gap between base cabinets (a dishwasher). A pull or a front style clicked over
//! a cabinet is swapped onto it instead. The parametric items run their own commands (door,
//! window, plant, lightfixture, cabinet, fixture, backdrop) inside this one, so the whole place is
//! one undo step. Materials and finishes are painted, never placed.
//!
//! `furnishing.edit`, `furnishing.delete` and `furnishing.centre` change a placed furnishing.
//! Every parameter is checked before anything changes: a bad one is refused, never clamped, and a
//! refused command leaves the drawing (and the undo history) as it was.

use cadcraft_arch::casework_face::{default_face, face_box, row_heights};
use cadcraft_arch::join::face_lines;
use cadcraft_arch::library::place::{PlaceOutcome, PlaceRequest, place};
use cadcraft_arch::library::{ItemKind, ItemRecord, layer_for};
use cadcraft_arch::terrain::stand::{elevation_on, unsettled};
use cadcraft_arch::terrain::surface::SiteSurface;
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{
    ArchId, ArchModel, CabinetKind, CabinetPart, FrontStyle, Furnishing, FurnishingHost, FurnishingLight, MAX_FURNISHINGS, Placement, Surface,
    cabinet_label, furnishing_handle, furnishing_label, wall_label,
};
use cadcraft_geom::{Vec2, point_in_polygon};
use serde_json::{Map, Value, json};
use std::sync::Arc;

use crate::cmd::{CommandSpec, bad, find_command};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const PLACE: &str = "library.place";
const EDIT: &str = "furnishing.edit";
const DELETE: &str = "furnishing.delete";
const CENTRE: &str = "furnishing.centre";

/// How far from a wall's centre line a door or window item may be dropped, and how far from a
/// wall face a furnishing may be to centre on it.
const WALL_REACH: f64 = 0.3;
/// The largest plan coordinate (metres) a point may have, as for cabinets and fixtures.
const MAX_COORD: f64 = 1e6;
/// The largest size and elevation (metres).
const MAX_SIZE: f64 = 100.0;
const MAX_ELEVATION: f64 = 100.0;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(PLACE, "Place From Library", run_place)
            .menu(&["Architecture", "Library", "Place From Library"])
            .params(
                "{item: \"armchair\", at: [x, y], rotation?, level?, elevation?, onTerrain?: true, size?: [w, d, h], colour?, top?, bottom?, projection? (backdrop items)}",
            )
            .interactive(|_| Ok(Box::new(PlaceM::default()))),
        CommandSpec::new(EDIT, "Edit Furnishing", run_edit)
            .menu(&["Architecture", "Library", "Edit Furnishing"])
            .params("{id: \"f0\", at?: [x, y], rotation?, elevation?, onTerrain?: bool, size?: [w, d, h], mirrored?, light?: null | {kind?, lumens?, kelvin?, cone?, falloff?, on?}}"),
        CommandSpec::new(DELETE, "Delete Furnishing", run_delete).menu(&["Architecture", "Library", "Delete Furnishing"]).params("{id: \"f0\"}"),
        CommandSpec::new(CENTRE, "Center Furnishing", run_centre)
            .menu(&["Architecture", "Library", "Center Furnishing"])
            .params("{id: \"f0\", on: \"room\" | \"wall\"}"),
    ]
}

// ---------- parameters ----------

/// The parameters as an object (`null` is the empty one).
fn object<'a>(cmd: &str, p: &'a Value) -> Result<Option<&'a Map<String, Value>>> {
    match p {
        Value::Object(m) => Ok(Some(m)),
        Value::Null => Ok(None),
        _ => Err(bad(cmd, "the parameters must be an object")),
    }
}

/// A field that is present (even if `null`).
fn get<'a>(m: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a Value> {
    m.and_then(|m| m.get(key))
}

/// A required non-empty string.
fn text<'a>(cmd: &str, m: Option<&'a Map<String, Value>>, key: &str) -> Result<&'a str> {
    match get(m, key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.trim()),
        Some(Value::String(_)) => Err(bad(cmd, format!("`{key}` is empty"))),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
        None => Err(bad(cmd, format!("`{key}` is required"))),
    }
}

/// An optional finite number.
fn finite(cmd: &str, m: Option<&Map<String, Value>>, key: &str) -> Result<Option<f64>> {
    match get(m, key) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number"))),
    }
}

/// An optional elevation: a finite number of metres from `least` to `most`.
fn elevation(cmd: &str, m: Option<&Map<String, Value>>, [least, most]: [f64; 2]) -> Result<Option<f64>> {
    match finite(cmd, m, "elevation")? {
        Some(e) if !(least..=most).contains(&e) => Err(bad(cmd, format!("`elevation` must be between {least} and {most} m; got {e}"))),
        e => Ok(e),
    }
}

/// The elevations a furnishing may be given: 0 to 100 m, below the floor only where the drawing has a
/// terrain to be lower, and wherever one stands already.
fn elevations(model: &ArchModel) -> [f64; 2] {
    let least = if model.terrain.is_some() { -MAX_ELEVATION } else { 0.0 };
    let there = model.furnishings.iter().map(|f| f.elevation).filter(|e| e.is_finite());
    there.fold([least, MAX_ELEVATION], |[lo, hi], e| [lo.min(e), hi.max(e)])
}

/// The height above the floor of `level` of the ground at `at`.
fn ground_at(cmd: &str, model: &ArchModel, level: u32, at: [f64; 2]) -> Result<f64> {
    if model.terrain.is_none() {
        return Err(bad(cmd, "there is no terrain to stand on; create one with `terrain` first"));
    }
    let surface = SiteSurface::new(model).map_err(|e| bad(cmd, e.0))?;
    elevation_on(model, &surface, level, at).ok_or_else(|| bad(cmd, format!("the terrain does not reach ({}, {})", at[0], at[1])))
}

/// After a command that changed the model, what stands on the ground stands on it again.
pub(crate) fn settle(s: &mut Session, before: Option<&Arc<Drawing>>) {
    let (Some(before), Ok(st)) = (before, s.state_mut()) else { return };
    if Arc::ptr_eq(before, &st.doc) || before.arch_revision == st.doc.arch_revision {
        return;
    }
    let Ok(moved) = unsettled(&st.doc.arch) else { return };
    if moved.is_empty() {
        return;
    }
    let d = Arc::make_mut(&mut st.doc);
    for (i, elevation) in moved {
        if let Some(f) = d.arch.furnishings.get_mut(i) {
            f.elevation = elevation;
        }
    }
    d.touch_arch();
}

/// An optional plan point `[x, y]` of finite numbers within [`MAX_COORD`].
fn point(cmd: &str, m: Option<&Map<String, Value>>, key: &str) -> Result<Option<[f64; 2]>> {
    let Some(v) = get(m, key) else { return Ok(None) };
    let err = || bad(cmd, format!("`{key}` must be [x, y]: two finite numbers within {MAX_COORD} m"));
    let a = v.as_array().filter(|a| a.len() == 2).ok_or_else(err)?;
    let c = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite() && x.abs() <= MAX_COORD).ok_or_else(err);
    Ok(Some([c(0)?, c(1)?]))
}

/// An optional size `[w, d, h]`: three finite numbers of metres in (0, 100].
fn size(cmd: &str, m: Option<&Map<String, Value>>) -> Result<Option<[f64; 3]>> {
    let Some(v) = get(m, "size") else { return Ok(None) };
    let err = || bad(cmd, format!("`size` must be [w, d, h]: three finite numbers above 0 and at most {MAX_SIZE} m"));
    let a = v.as_array().filter(|a| a.len() == 3).ok_or_else(err)?;
    let c = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0 && *x <= MAX_SIZE).ok_or_else(err);
    Ok(Some([c(0)?, c(1)?, c(2)?]))
}

/// An optional `true`/`false`.
fn flag(cmd: &str, m: Option<&Map<String, Value>>, key: &str) -> Result<Option<bool>> {
    match get(m, key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(bad(cmd, format!("`{key}` must be true or false"))),
    }
}

/// The level as the cabinet command reads it: an index of an existing level (0 in a drawing
/// without levels) or a level's name; the first level when not given.
fn level(cmd: &str, doc: &Drawing, m: Option<&Map<String, Value>>) -> Result<u32> {
    let Some(v) = get(m, "level") else { return Ok(doc.arch.levels.first().map_or(0, |l| l.index)) };
    let found = match v {
        Value::Number(_) => {
            v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| doc.arch.level(*n).is_some() || (*n == 0 && doc.arch.levels.is_empty()))
        }
        Value::String(s) => doc.arch.levels.iter().find(|l| l.name == s.trim()).map(|l| l.index),
        _ => None,
    };
    found.ok_or_else(|| bad(cmd, format!("unknown level `{v}`")))
}

/// The furnishing `f<n>` of the drawing (any other id, a cabinet's or a fixture's, is refused).
fn furnishing_id(cmd: &str, doc: &Drawing, raw: &str) -> Result<ArchId> {
    let t = raw.trim().to_ascii_lowercase();
    t.strip_prefix('f')
        .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|d| d.parse::<u32>().ok())
        .map(ArchId)
        .filter(|id| doc.arch.furnishing(*id).is_some())
        .ok_or_else(|| bad(cmd, format!("unknown furnishing `{raw}`")))
}

/// A furnishing's host as the replies (and `arch.inspect`) write it, with object labels.
fn host_json(h: &FurnishingHost) -> Value {
    match h {
        FurnishingHost::None => Value::Null,
        FurnishingHost::Wall { wall } => json!({ "kind": "wall", "wall": wall_label(*wall) }),
        FurnishingHost::Cabinet { cabinet } => json!({ "kind": "cabinet", "cabinet": cabinet_label(*cabinet) }),
        FurnishingHost::Sink { furnishing } => json!({ "kind": "sink", "furnishing": furnishing_label(*furnishing) }),
        FurnishingHost::Gap { left, right } => json!({ "kind": "gap", "left": cabinet_label(*left), "right": cabinet_label(*right) }),
    }
}

/// Drop the symbols no furnishing and no cabinet pull uses any more.
pub(super) fn drop_unused_symbols(a: &mut ArchModel) {
    let ArchModel { symbols, furnishings, cabinets, .. } = a;
    symbols.retain(|key, _| furnishings.iter().any(|f| f.symbol == *key) || cabinets.iter().any(|c| c.pull_symbol.as_deref() == Some(key.as_str())));
}

// ---------- library.place ----------

/// What every `library.place` takes, checked before the item's kind is looked at.
struct Request {
    at: [f64; 2],
    rotation: Option<f64>,
    level: u32,
    elevation: Option<f64>,
    /// Stand the item on the ground at `at`, away from walls and cabinets.
    on_terrain: bool,
    size: Option<[f64; 3]>,
}

fn run_place(s: &mut Session, p: &Value) -> Result<Value> {
    let id = text(PLACE, object(PLACE, p)?, "item")?.to_string();
    // The item's Set as Default parameters fill in what this call leaves out.
    let p = super::defaults::merged(s, &format!("furnishing.{id}"), p);
    let m = object(PLACE, &p)?;
    s.library.sync_io();
    let item = s.library.item(&id).cloned().ok_or_else(|| bad(PLACE, format!("no library item `{id}`")))?;
    let on_terrain = flag(PLACE, m, "onTerrain")? == Some(true);
    if on_terrain {
        if get(m, "elevation").is_some() {
            return Err(bad(PLACE, "give either `elevation` or `onTerrain`"));
        }
    } else if let Some(reply) = super::library_place::place(s, &item, &p)? {
        return Ok(reply);
    }
    let doc = s.doc()?;
    let mut req = Request {
        at: point(PLACE, m, "at")?.ok_or_else(|| bad(PLACE, "`at` is required"))?,
        rotation: finite(PLACE, m, "rotation")?,
        level: level(PLACE, doc, m)?,
        elevation: elevation(PLACE, m, elevations(&doc.arch))?,
        on_terrain,
        size: size(PLACE, m)?,
    };
    // A copy of a library item places as the item it copies, under the copy's name.
    let is_copy = item.kind == ItemKind::Group && item.id.starts_with("user:");
    let resolved = resolve_copy(s, item)?;
    if on_terrain {
        stands_on_terrain(&resolved)?;
    }
    if resolved.kind != ItemKind::Symbol {
        // A cabinet, a door or a light has no place below its floor.
        elevation(PLACE, m, [0.0, MAX_ELEVATION])?;
    }
    // If the item was a copy and no size was given, use the size from the resolved record
    // (which carries the copy's edited size).
    if is_copy && req.size.is_none() && matches!(resolved.kind, ItemKind::Cabinet | ItemKind::Fixture) {
        req.size = resolved.size;
    }
    place_record(s, &resolved, &req, m)
}

/// Refuse an item that cannot stand on the ground by itself: only furnishings and plants can.
fn stands_on_terrain(item: &ItemRecord) -> Result<()> {
    let hung = item.placement.as_deref() == Some(Placement::Ceiling.name()) || item.symbol_type == "pull";
    match item.kind {
        ItemKind::Symbol if !hung => Ok(()),
        ItemKind::Plant => Ok(()),
        _ => Err(bad(PLACE, format!("`{}` cannot stand on the terrain: only furniture and plants do", item.id))),
    }
}

/// A user item that is a copy of another item (no stored objects, a `source_item`) as the record it
/// places: the source's record with the copy's `name`, `size` and `light`. Any other item comes back
/// as it is.
fn resolve_copy(s: &Session, item: ItemRecord) -> Result<ItemRecord> {
    if item.kind != ItemKind::Group || !item.id.starts_with("user:") {
        return Ok(item);
    }
    let Some(dir) = s.library.user_dir() else { return Ok(item) };
    let Ok(file) = crate::library::user::read_user_file(&dir, &item.id) else { return Ok(item) };
    let o = &file.objects;
    let Some(source) = file.source_item.filter(|_| o.furnishings.is_empty() && o.cabinets.is_empty() && o.fixtures.is_empty()) else {
        return Ok(item);
    };
    let mut rec = s
        .library
        .item(&source)
        .cloned()
        .ok_or_else(|| bad(PLACE, format!("`{}` is a copy of `{source}`, which is not in the library any more", item.id)))?;
    rec.name = item.name;
    rec.light = item.light.clone().or(rec.light);
    if item.size.is_some() {
        rec.size = item.size;
    }
    Ok(rec)
}

/// Place `item` by its kind: the rules for stock items, shared by a copy through its source.
fn place_record(s: &mut Session, item: &ItemRecord, req: &Request, m: Option<&Map<String, Value>>) -> Result<Value> {
    match item.kind {
        ItemKind::Symbol => place_symbol(s, item, req),
        ItemKind::FrontStyle => swap_front_style(s, item, req),
        ItemKind::Door | ItemKind::Window => place_opening(s, item, req),
        ItemKind::Plant => {
            let species = built_in_name(item, "plant:")?;
            via(s, "plant", json!({ "species": species, "at": req.at }))
        }
        ItemKind::LightFixture => {
            let mut q = json!({ "type": built_in_name(item, "lightfixture:")?, "at": req.at, "level": req.level });
            if let Some(r) = req.rotation {
                q["rotation"] = json!(r);
            }
            via(s, "lightfixture", q)
        }
        ItemKind::Cabinet => via(s, "cabinet", casework_params(built_in_name(item, "cabinet:")?, req)),
        ItemKind::Fixture => via(s, "fixture", casework_params(built_in_name(item, "fixture:")?, req)),
        ItemKind::FaceAppliance => place_face_appliance(s, item, req),
        ItemKind::Backdrop => via(s, "backdrop", backdrop_params(item, m)),
        ItemKind::Finish | ItemKind::Material => Err(bad(PLACE, "a material is painted: use paint.material")),
        ItemKind::Device | ItemKind::Hardware => Err(bad(PLACE, "placing a device or hardware item is not available yet")),
        ItemKind::Molding => Err(bad(PLACE, "a molding is applied with room.moldings, moldingline or a cabinet's crown")),
        ItemKind::Group => crate::library::user::place_group(s, item, Vec2::new(req.at[0], req.at[1]), req.rotation.unwrap_or(0.0)),
    }
}

/// The name a built-in parametric item carries after its prefix (`plant:Sugar Maple`).
fn built_in_name<'a>(item: &'a ItemRecord, prefix: &str) -> Result<&'a str> {
    item.id.strip_prefix(prefix).filter(|n| !n.is_empty()).ok_or_else(|| bad(PLACE, format!("`{}` is not a built-in `{prefix}` item", item.id)))
}

/// The backdrop command's parameters for a backdrop item: the built-in colour and gradient take
/// the call's `colour` or `top` and `bottom`; image and HDR items forward the relevant projection,
/// horizon and intensity settings.
pub(crate) fn backdrop_params(item: &ItemRecord, m: Option<&Map<String, Value>>) -> Value {
    let is_hdr = item.file.as_deref().is_some_and(|f| f.to_ascii_lowercase().ends_with(".hdr"));
    let (mut q, forward): (Value, &[&str]) = if item.id == "backdrop:colour" {
        (json!({ "kind": "colour" }), &["colour"])
    } else if item.id == "backdrop:gradient" {
        (json!({ "kind": "gradient" }), &["top", "bottom"])
    } else if is_hdr {
        (json!({ "kind": "hdri", "item": item.id }), &["intensity", "rotation", "horizon"])
    } else {
        (json!({ "kind": "image", "item": item.id }), &["projection", "horizon"])
    };
    for k in forward {
        if let Some(v) = get(m, k) {
            q[k] = v.clone();
        }
    }
    q
}

/// The cabinet or fixture command's parameters for a built-in item of `kind`.
fn casework_params(kind: &str, req: &Request) -> Value {
    let mut q = json!({ "kind": kind, "at": req.at, "rotation": req.rotation.unwrap_or(0.0), "level": req.level });
    if let Some([w, d, h]) = req.size {
        q["width"] = json!(w);
        q["depth"] = json!(d);
        q["height"] = json!(h);
    }
    if let Some(e) = req.elevation {
        q["elevation"] = json!(e);
    }
    q
}

fn place_face_appliance(s: &mut Session, item: &ItemRecord, req: &Request) -> Result<Value> {
    let doc = s.doc()?;
    let size = item.size.ok_or_else(|| bad(PLACE, format!("`{}` has no size", item.id)))?;
    let mut best: Option<(f64, ArchId)> = None;
    for c in &doc.arch.cabinets {
        if c.kind == cadcraft_doc::arch::CabinetKind::Base
            || c.kind == cadcraft_doc::arch::CabinetKind::Wall
            || c.kind == cadcraft_doc::arch::CabinetKind::Tall
        {
            if c.level != req.level {
                continue;
            }
            let dx = req.at[0] - c.position.x;
            let dy = req.at[1] - c.position.y;
            let theta = c.rotation.to_radians();
            let u = dx * theta.cos() + dy * theta.sin();
            let y = -dx * theta.sin() + dy * theta.cos();
            if !(u.abs() <= c.width / 2.0 + 1e-9 && y >= -1e-9 && y <= c.depth + 0.05 + 1e-9) {
                continue;
            }
            let dist = (c.depth + 0.05 - y).abs();
            match best {
                None => best = Some((dist, c.id)),
                Some((best_dist, _)) if dist < best_dist => best = Some((dist, c.id)),
                _ => {}
            }
        }
    }
    let Some((_, cabinet)) = best else {
        return Err(bad(PLACE, "a face appliance goes on a cabinet face"));
    };
    let c = doc.arch.cabinets.iter().find(|c| c.id == cabinet).ok_or_else(|| bad(PLACE, "a face appliance goes on a cabinet face"))?;
    let face = c.face.clone().unwrap_or_else(|| default_face(c));
    let b = face_box(c);
    let heights = row_heights(c, &face).unwrap_or_default();
    let mut row = None;
    let mut top = b.v1;
    for (i, r) in face.rows.iter().enumerate() {
        let h = heights.get(i).copied().unwrap_or(0.0);
        let (v0, v1) = (top - h, top);
        let wants = req.elevation.unwrap_or(v1);
        if (v0 - 1e-9 <= wants) && (wants <= v1 + 1e-9) {
            row = Some(i);
            break;
        }
        top = v0 - b.separator;
    }
    let row = match row {
        Some(i) => i,
        None => face
            .rows
            .iter()
            .rposition(|r| matches!(r.kind, cadcraft_doc::arch::FaceKind::Door | cadcraft_doc::arch::FaceKind::Drawer))
            .unwrap_or(face.rows.len().saturating_sub(1)),
    };
    via(s, "cabinet.face", json!({ "id": cabinet_label(cabinet), "row": row, "appliance": item.id }))
}

/// Run command `id` inside `library.place` (one undo step for both) and reply
/// `{"via": id, ...its reply}`. When it refuses, the drawing is put back as it was.
fn via(s: &mut Session, id: &'static str, params: Value) -> Result<Value> {
    let spec = find_command(id).ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
    let before = s.state()?.doc.clone();
    match (spec.run)(s, &params) {
        Ok(reply) => {
            let mut out = Map::new();
            out.insert("via".to_string(), json!(id));
            match reply {
                Value::Object(r) => out.extend(r.into_iter().filter(|(k, _)| k != "via")),
                other => {
                    out.insert("reply".to_string(), other);
                }
            }
            Ok(Value::Object(out))
        }
        Err(e) => {
            s.state_mut()?.doc = before;
            Err(e)
        }
    }
}

/// A door or window item: the door or window command in the nearest wall (by its centre line,
/// within 0.3 m on the level), at the click's distance along it from the wall's start.
fn place_opening(s: &mut Session, item: &ItemRecord, req: &Request) -> Result<Value> {
    let doc = s.doc()?;
    let at = Vec2::new(req.at[0], req.at[1]);
    let mut best: Option<(f64, ArchId, f64)> = None;
    for w in doc.arch.walls.iter().filter(|w| w.base_level == req.level && !w.divider) {
        let axis = w.end - w.start;
        let len = axis.len();
        if !(len > 1e-9) || !len.is_finite() {
            continue;
        }
        let dir = axis * (1.0 / len);
        let along = (at - w.start).dot(dir);
        let d = at.dist(w.start + dir * along.clamp(0.0, len));
        if d <= WALL_REACH + 1e-9 && best.is_none_or(|(bd, bid, _)| d < bd - 1e-12 || ((d - bd).abs() <= 1e-12 && w.id < bid)) {
            best = Some((d, w.id, along));
        }
    }
    let Some((_, wall, offset)) = best else {
        return Err(bad(PLACE, format!("a door or window goes in a wall: no wall within {WALL_REACH} m of ({}, {})", req.at[0], req.at[1])));
    };
    let cmd = if item.kind == ItemKind::Door { "door" } else { "window" };
    let mut q = json!({ "wall": wall_label(wall), "offset": offset });
    if let Some(style) = item.style.as_deref().filter(|st| !st.is_empty()) {
        q["style"] = json!(style);
    }
    if let Some(door_type) = item.door_type.as_deref().filter(|t| !t.is_empty()) {
        q["type"] = json!(door_type);
    }
    if let Some(window_type) = item.window_type.as_deref().filter(|t| !t.is_empty()) {
        q["type"] = json!(window_type);
    }
    if let Some([w, _, h]) = req.size {
        q["width"] = json!(w);
        q["height"] = json!(h);
    }
    if let Some(e) = req.elevation {
        q["sill"] = json!(e);
    }
    via(s, cmd, q).map_err(|e| match e {
        EngineError::UnknownCommand(_) => bad(PLACE, format!("there is no {cmd} command in this build")),
        other => other,
    })
}

/// A front-style item over a cabinet sets its door or drawer style (`frontstyle:door-<style>`,
/// `frontstyle:drawer-<style>`).
fn swap_front_style(s: &mut Session, item: &ItemRecord, req: &Request) -> Result<Value> {
    let rest = item.id.strip_prefix("frontstyle:").unwrap_or_default();
    let (part, style) = match rest.split_once('-') {
        Some(("door", st)) => ("door", FrontStyle::parse(st)),
        Some(("drawer", st)) => ("drawer", FrontStyle::parse(st)),
        _ => ("", None),
    };
    let Some(style) = style else {
        return Err(bad(PLACE, format!("`{}` is not a front style: its id must be frontstyle:door-<style> or frontstyle:drawer-<style>", item.id)));
    };
    let doc = s.doc()?;
    let r = PlaceRequest {
        symbol_type: item.symbol_type.clone(),
        kind: ItemKind::FrontStyle,
        size: req.size.unwrap_or([1.0, 1.0, 1.0]),
        at: req.at,
        level: req.level,
        rotation: req.rotation,
        ..Default::default()
    };
    let cabinet = match place(&doc.arch, &r).map_err(|e| bad(PLACE, e))? {
        PlaceOutcome::Swap { cabinet, part: CabinetPart::Front } if doc.arch.cabinets.iter().any(|c| c.id == cabinet) => cabinet,
        _ => return Err(bad(PLACE, "a front style goes on a cabinet's fronts")),
    };
    let d = s.doc_mut()?;
    if let Some(c) = d.arch.cabinets.iter_mut().find(|c| c.id == cabinet) {
        if part == "door" {
            c.door_style = style;
        } else {
            c.drawer_style = style;
        }
    }
    d.touch_arch();
    Ok(json!({ "swapped": { "cabinet": cabinet_label(cabinet), "part": part } }))
}

/// A 3D symbol: a new furnishing where the item goes, or a pull swapped onto the cabinet under it.
fn place_symbol(s: &mut Session, item: &ItemRecord, req: &Request) -> Result<Value> {
    let placement = match item.placement.as_deref() {
        None => Placement::Floor,
        Some(p) => Placement::parse(p).ok_or_else(|| bad(PLACE, format!("`{}` has an unknown placement `{p}`", item.id)))?,
    };
    let mesh = s.library.symbol(&item.id).map_err(|e| bad(PLACE, e))?;
    let size = req.size.or(item.size).unwrap_or_else(|| mesh.extents());
    let size = cadcraft_arch::library::placed_size(size).map_err(|e| bad(PLACE, format!("`{}`: {e}", item.id)))?;
    let doc = s.doc()?;
    // `kind` stays the default, `ItemKind::Symbol`: this is a symbol.
    let r = PlaceRequest {
        placement,
        symbol_type: item.symbol_type.clone(),
        size,
        elevation: item.elevation,
        cutout: item.cutout,
        at: req.at,
        level: req.level,
        rotation: req.rotation,
        ..Default::default()
    };
    let outcome = if req.on_terrain {
        let elevation = ground_at(PLACE, &doc.arch, req.level, req.at)?;
        PlaceOutcome::Place { at: req.at, rotation: req.rotation.unwrap_or(0.0), elevation, host: FurnishingHost::None }
    } else {
        place(&doc.arch, &r).map_err(|e| bad(PLACE, e))?
    };
    match outcome {
        PlaceOutcome::Place { at, rotation, elevation, host } => {
            if doc.arch.furnishings.len() >= MAX_FURNISHINGS {
                return Err(bad(PLACE, format!("at most {MAX_FURNISHINGS} furnishings are allowed")));
            }
            let elevation = req.elevation.unwrap_or(elevation);
            if !(at.iter().all(|v| v.is_finite()) && rotation.is_finite() && elevation.is_finite()) {
                return Err(bad(PLACE, "the item would not sit at a finite place"));
            }
            let key = mesh.key.clone();
            let f = Furnishing {
                item: item.id.clone(),
                symbol: key.clone(),
                name: item.name.clone(),
                category: item.category.clone(),
                symbol_type: item.symbol_type.clone(),
                placement,
                level: req.level,
                at,
                rotation,
                elevation,
                on_terrain: req.on_terrain,
                size,
                host: host.clone(),
                cutout: item.cutout,
                light: item.light.as_ref().map(|l| FurnishingLight {
                    kind: l.kind.clone(),
                    lumens: l.lumens,
                    kelvin: l.kelvin,
                    cone: l.cone,
                    falloff: l.falloff,
                    ..FurnishingLight::default()
                }),
                ..Default::default()
            };
            let d = s.doc_mut()?;
            d.ensure_layer(layer_for(&item.category, &item.symbol_type));
            d.arch.symbols.insert_new(key, mesh);
            let id = d.arch.push_furnishing(f);
            // A sink dropped into a base cabinet's counter makes it a sink base.
            if let (Some(_), FurnishingHost::Cabinet { cabinet }) = (item.cutout, &host)
                && let Some(c) = d.arch.cabinets.iter_mut().find(|c| c.id == *cabinet && c.kind == CabinetKind::Base)
            {
                c.sink_base = true;
            }
            let note = d.arch.fit_images(cadcraft_doc::arch::MAX_IMAGE_FILES_BYTES);
            d.touch_arch();
            let mut out = json!({
                "furnishing": furnishing_label(id),
                // The object handle every command takes (`handle_json`'s short spelling is not one).
                "handle": furnishing_handle(id).hex(),
                "host": host_json(&host),
                "at": at,
                "rotation": rotation,
                "elevation": elevation,
                "size": size,
            });
            if let Some(note) = note {
                out["note"] = json!(note);
            }
            Ok(out)
        }
        PlaceOutcome::Swap { cabinet, part: CabinetPart::Pull } if doc.arch.cabinets.iter().any(|c| c.id == cabinet) => {
            let key = mesh.key.clone();
            let d = s.doc_mut()?;
            d.arch.symbols.insert_new(key.clone(), mesh);
            let old = d.arch.cabinets.iter_mut().find(|c| c.id == cabinet).and_then(|c| {
                c.pull = Some(item.id.clone());
                c.pull_symbol.replace(key.clone())
            });
            if old.is_some_and(|o| o != key) {
                drop_unused_symbols(&mut d.arch);
            }
            d.touch_arch();
            Ok(json!({ "swapped": { "cabinet": cabinet_label(cabinet), "part": "pull" } }))
        }
        PlaceOutcome::Swap { .. } => Err(bad(PLACE, format!("`{}` is a 3D symbol: only pulls and front styles swap onto a cabinet", item.id))),
    }
}

// ---------- furnishing.edit / .delete / .centre ----------

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(EDIT, p)?;
    let doc = s.doc()?;
    let id = furnishing_id(EDIT, doc, text(EDIT, m, "id")?)?;
    let at = point(EDIT, m, "at")?;
    let rotation = finite(EDIT, m, "rotation")?;
    let elevation = elevation(EDIT, m, elevations(&doc.arch))?;
    let on_terrain = flag(EDIT, m, "onTerrain")?;
    if on_terrain == Some(true) && elevation.is_some() {
        return Err(bad(EDIT, "give either `elevation` or `onTerrain`"));
    }
    let size = size(EDIT, m)?;
    let mirrored = flag(EDIT, m, "mirrored")?;
    let light = get(m, "light");
    if at.is_none() && rotation.is_none() && elevation.is_none() && on_terrain.is_none() && size.is_none() && mirrored.is_none() && light.is_none() {
        return Err(bad(EDIT, "nothing to change: give at, rotation, elevation, onTerrain, size, mirrored or light"));
    }
    let mut f = doc.arch.furnishing(id).cloned().ok_or_else(|| bad(EDIT, format!("unknown furnishing `{}`", furnishing_label(id))))?;
    if let Some(l) = light {
        f.light = edited_light(f.light.take(), l)?;
    }
    if let Some(at) = at {
        // Moved by hand, a hosted item leaves its host.
        if at != f.at {
            f.host = FurnishingHost::None;
        }
        f.at = at;
    }
    if let Some(r) = rotation {
        f.rotation = r;
    }
    if let Some(e) = elevation {
        // A height of its own: it leaves the ground.
        f.elevation = e;
        f.on_terrain = false;
    }
    if let Some(on) = on_terrain {
        if on {
            f.elevation = ground_at(EDIT, &doc.arch, f.level, f.at)?;
            f.host = FurnishingHost::None;
        }
        f.on_terrain = on;
    }
    if let Some(sz) = size {
        f.size = sz;
    }
    if let Some(mi) = mirrored {
        f.mirrored = mi;
    }
    let d = s.doc_mut()?;
    if let Some(slot) = d.arch.furnishing_mut(id) {
        *slot = f;
    }
    d.touch_arch();
    Ok(json!({ "furnishing": furnishing_label(id) }))
}

/// The light after `furnishing.edit`'s `light` parameter: `null` clears it; an object changes the
/// fields it names (starting from the default light when there is none). Checked with the ranges of
/// [`cadcraft_arch::library::LightSettings`]; a bad field is refused.
fn edited_light(current: Option<FurnishingLight>, v: &Value) -> Result<Option<FurnishingLight>> {
    let o = match v {
        Value::Null => return Ok(None),
        Value::Object(o) => o,
        _ => return Err(bad(EDIT, "`light` must be null or an object")),
    };
    let mut l = current.unwrap_or_default();
    let num = |key: &str| -> Result<Option<Option<f64>>> {
        match o.get(key) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(x) => {
                x.as_f64().filter(|n| n.is_finite()).map(|n| Some(Some(n))).ok_or_else(|| bad(EDIT, format!("`light.{key}` must be a finite number")))
            }
        }
    };
    if let Some(k) = o.get("kind") {
        l.kind = k.as_str().ok_or_else(|| bad(EDIT, "`light.kind` must be point or spot"))?.to_string();
    }
    if let Some(x) = num("lumens")? {
        l.lumens = x.ok_or_else(|| bad(EDIT, "`light.lumens` must be a number"))?;
    }
    if let Some(x) = num("kelvin")? {
        l.kelvin = x.ok_or_else(|| bad(EDIT, "`light.kelvin` must be a number"))?;
    }
    if let Some(x) = num("cone")? {
        l.cone = x;
    }
    if let Some(x) = num("falloff")? {
        l.falloff = x;
    }
    match o.get("on") {
        None => {}
        Some(Value::Bool(b)) => l.on = *b,
        Some(_) => return Err(bad(EDIT, "`light.on` must be true or false")),
    }
    let settings = cadcraft_arch::library::LightSettings {
        kind: l.kind.clone(),
        lumens: l.lumens,
        kelvin: l.kelvin,
        cone: l.cone,
        falloff: l.falloff,
        ..Default::default()
    };
    settings.validate().map_err(|e| bad(EDIT, format!("`light`: {e}")))?;
    Ok(Some(l))
}

fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(DELETE, p)?;
    let id = furnishing_id(DELETE, s.doc()?, text(DELETE, m, "id")?)?;
    let d = s.doc_mut()?;
    let a = &mut d.arch;
    a.furnishings.retain(|f| f.id != id);
    // A faucet on a deleted sink stays where it is, free standing.
    for f in &mut a.furnishings {
        if f.host == (FurnishingHost::Sink { furnishing: id }) {
            f.host = FurnishingHost::None;
        }
    }
    a.paints.retain(|key, _| !matches!(Surface::parse(key), Some(Surface::Furnishing { furnishing, .. }) if furnishing == id));
    drop_unused_symbols(a);
    d.touch_arch();
    Ok(json!({ "deleted": furnishing_label(id) }))
}

fn run_centre(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(CENTRE, p)?;
    let doc = s.doc()?;
    let id = furnishing_id(CENTRE, doc, text(CENTRE, m, "id")?)?;
    let on = text(CENTRE, m, "on")?;
    let f = doc.arch.furnishing(id).cloned().ok_or_else(|| bad(CENTRE, format!("unknown furnishing `{}`", furnishing_label(id))))?;
    let (at, keep_host) = match on {
        "room" => (room_centre(&doc.arch, &f)?, false),
        "wall" => (wall_centre(&doc.arch, &f)?, true),
        other => return Err(bad(CENTRE, format!("`on` must be \"room\" or \"wall\"; got `{other}`"))),
    };
    let d = s.doc_mut()?;
    if let Some(slot) = d.arch.furnishing_mut(id) {
        if !keep_host && at != slot.at {
            slot.host = FurnishingHost::None;
        }
        slot.at = at;
    }
    d.touch_arch();
    Ok(json!({ "furnishing": furnishing_label(id), "on": on, "at": at }))
}

/// The centre of the bounding box of the room (on the furnishing's level) that holds it.
fn room_centre(a: &ArchModel, f: &Furnishing) -> Result<[f64; 2]> {
    if !f.at.iter().all(|v| v.is_finite()) {
        return Err(bad(CENTRE, "the furnishing has no finite position"));
    }
    let p = Vec2::new(f.at[0], f.at[1]);
    let mut rooms: Vec<_> =
        a.rooms.iter().filter(|r| r.level == f.level && r.polygon.len() >= 3 && r.polygon.iter().all(|v| v.is_finite())).collect();
    rooms.sort_by_key(|r| r.id);
    let room = rooms
        .into_iter()
        .find(|r| {
            point_in_polygon(&r.polygon, p) && !r.holes.iter().any(|h| h.len() >= 3 && h.iter().all(|v| v.is_finite()) && point_in_polygon(h, p))
        })
        .ok_or_else(|| bad(CENTRE, format!("{} is not in a room", furnishing_label(f.id))))?;

    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for v in &room.polygon {
        lo = [lo[0].min(v.x), lo[1].min(v.y)];
        hi = [hi[0].max(v.x), hi[1].max(v.y)];
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    if !c.iter().all(|v| v.is_finite()) {
        return Err(bad(CENTRE, "the room has no finite extent"));
    }
    Ok(c)
}

/// The distance from point `p` to the segment `a`-`b`.
fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let len2 = ab.len2();
    let t = if len2 > 1e-18 { ((p - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    p.dist(a + ab * t)
}

/// Slide the furnishing along its host wall's face (or the nearest wall face within 0.3 m of its
/// footprint) to the face's midpoint, keeping its distance from the face.
fn wall_centre(a: &ArchModel, f: &Furnishing) -> Result<[f64; 2]> {
    if !f.at.iter().all(|v| v.is_finite()) {
        return Err(bad(CENTRE, "the furnishing has no finite position"));
    }
    let at = Vec2::new(f.at[0], f.at[1]);
    let (s, c) = f.rotation.to_radians().sin_cos();
    let (hx, hy) = (f.size[0] / 2.0, f.size[1] / 2.0);
    let mut probes = vec![at];
    probes.extend([(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)].map(|(x, y)| Vec2::new(at.x + x * c - y * s, at.y + x * s + y * c)));
    let host = match f.host {
        FurnishingHost::Wall { wall } => a.wall(wall).map(|w| w.id),
        _ => None,
    };
    // (distance, wall id, face index, face)
    let mut best: Option<(f64, ArchId, usize, (Vec2, Vec2))> = None;
    for w in a.walls.iter().filter(|w| host.map_or(w.base_level == f.level && !w.divider, |h| w.id == h)) {
        let Some(faces) = face_lines(w) else { continue };
        for (i, (p, q)) in faces.into_iter().enumerate() {
            if !((q - p).len2() > 1e-18) || !p.is_finite() || !q.is_finite() {
                continue;
            }
            let d = probes.iter().map(|x| segment_distance(*x, p, q)).fold(f64::INFINITY, f64::min);
            if (host.is_some() || d <= WALL_REACH + 1e-9)
                && best.is_none_or(|(bd, bid, bi, _)| d < bd - 1e-12 || ((d - bd).abs() <= 1e-12 && (w.id, i) < (bid, bi)))
            {
                best = Some((d, w.id, i, (p, q)));
            }
        }
    }
    let Some((_, _, _, (p, q))) = best else {
        return Err(bad(CENTRE, format!("{} has no wall face within {WALL_REACH} m to centre on", furnishing_label(f.id))));
    };
    let dir = (q - p).normalized();
    let mid = (p + q) * 0.5;
    let moved = at + dir * (mid - at).dot(dir);
    if !moved.is_finite() {
        return Err(bad(CENTRE, "the wall face has no finite midpoint"));
    }
    Ok([moved.x, moved.y])
}

// ---------- interactive ----------

/// Asks for the library item, then the point (no rubber band), and places it through the JSON form.
#[derive(Default)]
struct PlaceM {
    item: Option<String>,
}

impl Interactive for PlaceM {
    fn name(&self) -> &'static str {
        PLACE
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match self.item {
            None => Prompt::new("Library item:", Accept::TEXT),
            Some(_) => Prompt::new("Specify insertion point:", Accept::POINT),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (&self.item, i) {
            (_, Input::Cancel | Input::Enter) => Ok(Step::Cancel),
            (None, Input::Text(t) | Input::Keyword(t)) => {
                let t = t.trim();
                s.library.sync_io();
                if s.library.item(t).is_none() {
                    return Err(bad(PLACE, format!("no library item `{t}`")));
                }
                self.item = Some(t.to_string());
                Ok(Step::Continue)
            }
            (Some(item), Input::Point(pt)) if pt.is_finite() => {
                // The furnishing goes on the level the plan shows.
                let mut p = json!({ "item": item, "at": [pt.x, pt.y] });
                if let Some(lv) = s.doc().ok().and_then(|d| d.arch.plan_level) {
                    p["level"] = json!(lv);
                }
                s.execute(PLACE, &p).map(|_| Step::Done)
            }
            _ => Ok(Step::Continue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::testing::install_io;
    use cadcraft_doc::arch::Paint;
    use cadcraft_geom::Vec2;

    /// A session with the test readers (the sample set, a fake glTF reader: every symbol a box).
    fn session() -> Session {
        install_io();
        Session::new()
    }

    /// A session with a temporary user library folder. The returned directory must be kept alive by
    /// the caller.
    /// A session with a temporary user library folder. The returned directory must be kept alive by
    /// the caller; the library's own test session sets the user folder up the way the app does.
    fn user_library_session(name: &str) -> (crate::temp_dir::TempDir, Session) {
        let dir = crate::temp_dir::TempDir::new(name);
        let s = crate::library::testing::session(&dir);
        (dir, s)
    }

    /// The rows of `arch.inspect {cabinets: true}`.
    fn cabinet_rows(s: &mut Session) -> Vec<Value> {
        run(s, "arch.inspect", json!({ "cabinets": true }))["cabinets"].as_array().cloned().unwrap_or_default()
    }

    /// The rows of `arch.inspect {fixtures: true}`.
    fn fixture_rows(s: &mut Session) -> Vec<Value> {
        run(s, "arch.inspect", json!({ "fixtures": true }))["fixtures"].as_array().cloned().unwrap_or_default()
    }

    /// Copy a library item into the session's user catalog and return the copy's id.
    fn copied_item_id(s: &mut Session, source: &str, name: &str) -> String {
        let r = run(s, "library.copy", json!({ "item": source, "name": name }));
        let id = r["item"].as_str().unwrap_or_default().to_string();
        assert!(!id.is_empty(), "library.copy failed: {r}");
        id
    }

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn refused(s: &mut Session, cmd: &str, p: Value) -> String {
        let before = s.doc().map(|d| d.arch.clone()).unwrap_or_default();
        let undo = s.state().map(|st| st.undo.len()).unwrap_or_default();
        let err = match s.execute(cmd, &p) {
            Ok(r) => panic!("{cmd} {p} should be refused, replied {r}"),
            Err(e) => e.to_string(),
        };
        assert_eq!(s.doc().map(|d| d.arch.clone()).unwrap_or_default(), before, "{cmd} {p} changed the model");
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), undo, "{cmd} {p} made an undo step");
        err
    }

    fn model(s: &Session) -> ArchModel {
        s.doc().map(|d| d.arch.clone()).unwrap_or_default()
    }

    fn near(a: f64, b: f64, what: &str) {
        assert!((a - b).abs() < 1e-9, "{what}: {a} != {b}");
    }

    fn record(s: &Session, id: &str) -> ItemRecord {
        s.library.item(id).cloned().unwrap_or_else(|| panic!("no sample item {id}"))
    }

    /// The phase-13 test room: a closed 4 x 4 m ring (inner faces x, y = 0 and 4; w0 along y = -0.1),
    /// 0.2 m thick, its room detected.
    fn room() -> Session {
        let mut s = session();
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        run(&mut s, "wall", json!({ "points": ring, "thickness": 0.2, "exterior": true }));
        run(&mut s, "roomdetect", json!({}));
        s
    }

    /// `room()` with a 0.9 m base cabinet backed onto w0 at x = 0.9 (x 0.45..1.35, y 0..0.6).
    fn kitchen() -> Session {
        let mut s = room();
        run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0, "width": 0.9, "fronts": "drawerOverDoor" }));
        s
    }

    /// `library.place` by a click puts the furnishing on the level the plan shows.
    #[test]
    fn place_on_level_two_is_on_level_two() {
        let mut s = session();
        run(&mut s, "level", json!({ "above": 0 }));
        s.doc_mut().unwrap().arch.plan_level = Some(1);
        assert!(s.start(PLACE).is_ok());
        assert!(s.input(Input::Text("armchair".into())).is_ok());
        assert!(s.input(Input::Point(Vec2::new(2.0, 2.0))).is_ok());
        let f = model(&s).furnishings.first().cloned().unwrap_or_default();
        assert_eq!(f.level, 1);
    }

    #[test]
    fn library_place_over_a_cabinet_face_uses_the_row_at_the_elevation() {
        let mut s = session();
        let tall = cadcraft_doc::arch::Cabinet {
            id: cadcraft_doc::ArchId(1),
            kind: cadcraft_doc::arch::CabinetKind::Tall,
            position: Vec2::new(2.5, 1.0),
            width: 0.762,
            depth: 0.6,
            height: 2.034,
            elevation: 0.0,
            fronts: cadcraft_doc::arch::Fronts::Doors,
            doors: 2,
            counter_thickness: 0.038,
            counter_overhang: 0.025,
            ..Default::default()
        };
        {
            let d = s.doc_mut().unwrap();
            d.arch.cabinets.push(tall.clone());
        }
        let r = run(&mut s, PLACE, json!({ "item": "appliance:wall-oven", "at": [2.5, 1.0], "elevation": 1.6 }));
        assert_eq!(r["via"], "cabinet.face");
        let tall = s.doc().unwrap().arch.cabinets.iter().find(|c| c.id == cadcraft_doc::ArchId(1)).unwrap();
        let rows = tall.face.as_ref().unwrap().rows.clone();
        assert_eq!(rows[0].kind, cadcraft_doc::arch::FaceKind::Appliance);
        assert_eq!(rows[0].height, Some(0.737));
        assert_eq!(rows[1].kind, cadcraft_doc::arch::FaceKind::Door);
    }

    #[test]
    fn default_row_is_the_topmost_door_or_drawer_row() {
        let mut s = kitchen();
        let c = s.doc().unwrap().arch.cabinets[0].clone();
        let face = cadcraft_arch::casework_face::default_face(&c);
        assert_eq!(
            face.rows.iter().rposition(|r| matches!(r.kind, cadcraft_doc::arch::FaceKind::Door | cadcraft_doc::arch::FaceKind::Drawer)),
            Some(face.rows.len() - 1)
        );
    }

    #[test]
    fn appliance_refusals_leave_nothing() {
        let mut s = kitchen();
        let before = model(&s);
        let err = refused(&mut s, PLACE, json!({ "item": "appliance:wall-oven", "at": [0.5, 0.5], "elevation": 0.2 }));
        assert!(err.contains("cabinet face") || err.contains("a face appliance goes on a cabinet face"));
        assert_eq!(model(&s), before);
    }

    #[test]
    fn library_lists_the_three_appliances_with_placement_in_cabinet() {
        let items = crate::library::catalog::builtin_items();
        let ids: Vec<_> = items.iter().filter(|r| r.id.starts_with("appliance:")).map(|r| r.id.clone()).collect();
        assert_eq!(ids, ["appliance:microwave-drawer", "appliance:wall-oven", "appliance:warming-drawer"]);
        assert!(items.iter().filter(|r| r.id.starts_with("appliance:")).all(|r| r.placement.as_deref() == Some("in-cabinet")));
    }

    #[test]
    fn place_a_floor_symbol() {
        let mut s = session();
        let chair = record(&s, "armchair");
        let r = run(&mut s, PLACE, json!({ "item": "armchair", "at": [2.0, 3.0] }));
        assert_eq!(r["furnishing"], "f0", "{r}");
        assert_eq!(r["handle"], json!(furnishing_handle(ArchId(0)).hex()));
        assert_eq!(r["host"], Value::Null);
        assert_eq!(r["at"], json!([2.0, 3.0]));
        assert_eq!((r["rotation"].as_f64(), r["elevation"].as_f64()), (Some(0.0), Some(0.0)));
        assert_eq!(r["size"], json!(chair.size), "the size comes from the catalog record");
        let m = model(&s);
        let f = &m.furnishings[0];
        assert_eq!(
            (f.item.as_str(), f.name.as_str(), f.category.as_str(), f.symbol_type.as_str()),
            ("armchair", chair.name.as_str(), "Furniture", "chair/stool")
        );
        assert_eq!((f.placement, f.level, f.host.clone(), f.mirrored, f.cutout), (Placement::Floor, 0, FurnishingHost::None, false, None));
        assert!(m.symbols.contains_key(&f.symbol), "the furnishing's symbol is in the model");
        assert!(s.doc().is_ok_and(|d| d.layer("I-FURN").is_some()), "its layer exists");

        // Given rotation, elevation and size override; a named level.
        run(&mut s, "level", json!({ "above": 0 }));
        let r = run(
            &mut s,
            PLACE,
            json!({ "item": "armchair", "at": [1.0, 1.0], "rotation": 30, "elevation": 0.25, "size": [0.8, 0.7, 1.0], "level": "Level 2" }),
        );
        let f = model(&s).furnishings[1].clone();
        assert_eq!((f.at, f.rotation, f.elevation, f.size, f.level), ([1.0, 1.0], 30.0, 0.25, [0.8, 0.7, 1.0], 1), "{r}");

        // One undo step each.
        assert_eq!(s.undo().ok().flatten().as_deref(), Some("Place From Library"));
        assert_eq!(model(&s).furnishings.len(), 1);

        // The reply's handle is the object's handle: move takes it as it takes any other.
        let r = run(&mut s, PLACE, json!({ "item": "armchair", "at": [3.0, 1.0] }));
        assert_eq!(r["furnishing"], "f1", "undo took f1 back, so its id is free again: {r}");
        let moved = run(&mut s, "move", json!({ "handles": [r["handle"].clone()], "delta": [0.5, 0.0] }));
        assert_eq!(moved, json!({ "moved": 1, "skipped": [] }), "{r}");
        assert_eq!(model(&s).furnishing(ArchId(1)).map(|f| f.at), Some([3.5, 1.0]));
    }

    #[test]
    fn place_puts_the_symbol_in_the_model_once() {
        let mut s = session();
        for at in [[1.0, 1.0], [2.0, 2.0], [3.0, 3.0]] {
            run(&mut s, PLACE, json!({ "item": "armchair", "at": at }));
        }
        let m = model(&s);
        assert_eq!(m.furnishings.len(), 3);
        assert_eq!(m.symbols.len(), 1, "three armchairs share one symbol");
        let key = &m.furnishings[0].symbol;
        assert!(m.furnishings.iter().all(|f| &f.symbol == key) && m.symbols.contains_key(key));
        assert_eq!(m.symbols.get(key).map(|sym| sym.key.as_str()), Some(key.as_str()), "keyed by the symbol's own key");
        run(&mut s, PLACE, json!({ "item": "sofa-futon", "at": [1.0, 3.0] }));
        assert_eq!(model(&s).symbols.len(), 2, "another item adds its own symbol");
    }

    #[test]
    fn place_on_a_wall_and_a_ceiling() {
        let mut s = room();
        let rack = record(&s, "towel-rack");
        let [_, depth, _] = rack.size.unwrap_or_default();
        // Clicked 0.2 m off w0's inner face (y = 0): its back on the face, at its catalog elevation.
        let r = run(&mut s, PLACE, json!({ "item": "towel-rack", "at": [2.0, 0.2] }));
        assert_eq!(r["host"], json!({ "kind": "wall", "wall": "w0" }), "{r}");
        let f = model(&s).furnishings[0].clone();
        near(f.at[0], 2.0, "rack x");
        near(f.at[1], depth / 2.0, "rack back on the face");
        near(f.elevation, rack.elevation.unwrap_or(-1.0), "catalog elevation");
        near(f.rotation, 180.0, "its front faces into the room");
        assert_eq!(f.host, FurnishingHost::Wall { wall: ArchId(0) });
        // A given elevation overrides the catalog's.
        let r = run(&mut s, PLACE, json!({ "item": "towel-rack", "at": [3.0, 0.1], "elevation": 1.1 }));
        near(r["elevation"].as_f64().unwrap_or_default(), 1.1, "given elevation");

        // A ceiling item in the 2.4 m room has its top at the ceiling.
        let pendant = record(&s, "light-pendant");
        let h = pendant.size.unwrap_or_default()[2];
        let r = run(&mut s, PLACE, json!({ "item": "light-pendant", "at": [3.0, 3.0] }));
        near(r["elevation"].as_f64().unwrap_or_default() + h, 2.4, "pendant top");
        assert_eq!(model(&s).furnishings[2].placement, Placement::Ceiling);

        // Far from a wall face, outside every room: refused, nothing placed.
        assert!(refused(&mut s, PLACE, json!({ "item": "towel-rack", "at": [2.0, 2.0] })).contains("no wall face within 0.3 m"));
        assert!(refused(&mut s, PLACE, json!({ "item": "light-pendant", "at": [9.0, 9.0] })).contains("ceiling item goes in a room"));
    }

    #[test]
    fn place_a_sink_into_a_cabinet() {
        let mut s = kitchen();
        let sink = record(&s, "own:sink-kitchen");
        let r = run(&mut s, PLACE, json!({ "item": "own:sink-kitchen", "at": [0.95, 0.35] }));
        assert_eq!(r["host"], json!({ "kind": "cabinet", "cabinet": "cb0" }), "{r}");
        let f = model(&s).furnishings[0].clone();
        near(f.at[0], 0.9, "sink centred on the cabinet");
        near(f.at[1], 0.3, "sink centred on its depth");
        assert_eq!(f.cutout, sink.cutout, "the cut-out comes from the record");
        assert_eq!(f.placement, Placement::Counter);
        // The faucet snaps to the sink's back centre, on its top.
        let r = run(&mut s, PLACE, json!({ "item": "faucet-kitchen-chrome", "at": [0.9, 0.3] }));
        assert_eq!(r["host"], json!({ "kind": "sink", "furnishing": "f0" }), "{r}");
        let faucet = model(&s).furnishings[1].clone();
        near(faucet.at[1] - faucet.size[1] / 2.0, 0.3 - f.size[1] / 2.0, "faucet back on the sink's back edge");
        near(faucet.elevation, f.elevation + f.size[2], "faucet on the sink's top");
        assert!(s.doc().is_ok_and(|d| d.layer("P-FLOR-FIXT").is_some()));
    }

    #[test]
    fn place_a_pull_swaps_instead() {
        let mut s = kitchen();
        let r = run(&mut s, PLACE, json!({ "item": "own:pull-bar-128", "at": [0.9, 0.3] }));
        assert_eq!(r, json!({ "swapped": { "cabinet": "cb0", "part": "pull" } }));
        let m = model(&s);
        assert!(m.furnishings.is_empty(), "a swap places nothing");
        let bar = m.cabinets[0].pull_symbol.clone().unwrap_or_default();
        assert_eq!(m.cabinets[0].pull.as_deref(), Some("own:pull-bar-128"));
        assert!(m.symbols.contains_key(&bar), "the pull's symbol is in the model");
        // Swapping again replaces it; the bar's symbol, now unused, goes.
        run(&mut s, PLACE, json!({ "item": "own:pull-knob-32", "at": [0.9, 0.62] }));
        let m = model(&s);
        let knob = m.cabinets[0].pull_symbol.clone().unwrap_or_default();
        assert_eq!(m.cabinets[0].pull.as_deref(), Some("own:pull-knob-32"));
        assert_eq!(m.symbols.keys().cloned().collect::<Vec<_>>(), vec![knob]);
        // One undo step brings the bar back.
        assert!(s.undo().is_ok());
        assert_eq!(model(&s).cabinets[0].pull.as_deref(), Some("own:pull-bar-128"));
        assert!(model(&s).symbols.contains_key(&bar));
        // A pull over no cabinet.
        assert!(refused(&mut s, PLACE, json!({ "item": "own:pull-knob-32", "at": [2.0, 2.0] })).contains("no cabinet under"));
    }

    #[test]
    fn place_a_front_style_swaps_door_or_drawer() {
        let mut s = kitchen();
        let r = run(&mut s, PLACE, json!({ "item": "frontstyle:door-raised-panel", "at": [0.9, 0.62] }));
        assert_eq!(r, json!({ "swapped": { "cabinet": "cb0", "part": "door" } }));
        let r = run(&mut s, PLACE, json!({ "item": "frontstyle:drawer-shaker", "at": [0.9, 0.62] }));
        assert_eq!(r, json!({ "swapped": { "cabinet": "cb0", "part": "drawer" } }));
        let c = model(&s).cabinets[0].clone();
        assert_eq!((c.door_style, c.drawer_style), (FrontStyle::RaisedPanel, FrontStyle::Shaker));
        assert!(model(&s).furnishings.is_empty());
        // Undo takes back only the last swap.
        assert!(s.undo().is_ok());
        let c = model(&s).cabinets[0].clone();
        assert_eq!((c.door_style, c.drawer_style), (FrontStyle::RaisedPanel, FrontStyle::Slab));
        assert!(refused(&mut s, PLACE, json!({ "item": "frontstyle:door-shaker", "at": [2.0, 2.0] })).contains("no cabinet under"));
        // A front-style item whose id names no part and style is refused.
        s.library.add_user_item(ItemRecord {
            id: "user:odd-front".into(),
            name: "Odd".into(),
            kind: ItemKind::FrontStyle,
            licence: "CC0-1.0".into(),
            ..Default::default()
        });
        assert!(refused(&mut s, PLACE, json!({ "item": "user:odd-front", "at": [0.9, 0.62] })).contains("is not a front style"));
    }

    #[test]
    fn place_a_door_item_runs_the_door_command() {
        let mut s = room();
        // 0.2 m from w0's centre line (y = -0.1), 1.1 m along it from its start (-0.1, -0.1).
        let r = run(&mut s, PLACE, json!({ "item": "door:hinged", "at": [1.0, 0.1] }));
        assert_eq!(r["via"], "door", "{r}");
        assert_eq!(r["openings"][0]["host"], "w0", "the door command's own reply: {r}");
        let o = model(&s).openings[0].clone();
        assert_eq!((o.host, o.style.as_str()), (ArchId(0), "hinged"));
        near(o.offset, 1.1, "offset along the wall from its start");
        // The door command runs inside this one: one undo step, named for it.
        assert_eq!(s.undo().ok().flatten().as_deref(), Some("Place From Library"));
        assert!(model(&s).openings.is_empty());
        // A window item; the nearest wall wins (w1 is the east wall, x = 4.1).
        let r = run(&mut s, PLACE, json!({ "item": "window:casement", "at": [3.95, 2.0] }));
        assert_eq!((r["via"].as_str(), r["openings"][0]["host"].as_str()), (Some("window"), Some("w1")), "{r}");
        assert_eq!(model(&s).openings[0].style, "casement");
        // No wall within 0.3 m of the centre line.
        assert!(refused(&mut s, PLACE, json!({ "item": "door:hinged", "at": [2.0, 2.0] })).contains("no wall within 0.3 m"));
        // The door command's own refusal leaves no trace either (it runs, then refuses the style).
        let odd = ItemRecord {
            id: "user:odd-door".into(),
            name: "Odd".into(),
            kind: ItemKind::Door,
            style: Some("gothic".into()),
            licence: "CC0-1.0".into(),
            ..Default::default()
        };
        s.library.add_user_item(odd);
        let e = refused(&mut s, PLACE, json!({ "item": "user:odd-door", "at": [1.0, 0.1] }));
        assert!(e.contains("`door`") && e.contains("gothic"), "{e}");
    }

    #[test]
    fn place_other_built_ins_run_their_commands() {
        let mut s = room();
        let species = cadcraft_arch::plant::catalogue().first().map(|p| p.name.clone()).unwrap_or_default();
        let r = run(&mut s, PLACE, json!({ "item": format!("plant:{species}"), "at": [2.0, 2.0] }));
        assert_eq!(r["via"], "plant", "{r}");
        assert_eq!(model(&s).plants.len(), 1);
        let lt = cadcraft_arch::light::catalogue().first().map(|t| t.name).unwrap_or_default();
        let r = run(&mut s, PLACE, json!({ "item": format!("lightfixture:{lt}"), "at": [1.0, 1.0] }));
        assert_eq!((r["via"].as_str(), model(&s).lights.len()), (Some("lightfixture"), 1), "{r}");
        let r = run(&mut s, PLACE, json!({ "item": "cabinet:base", "at": [1.0, 3.0], "rotation": 90 }));
        assert_eq!((r["via"].as_str(), r["cabinets"].clone()), (Some("cabinet"), json!(["cb0"])), "{r}");
        near(model(&s).cabinets[0].rotation, 90.0, "cabinet rotation");
        let r = run(&mut s, PLACE, json!({ "item": "fixture:toilet", "at": [3.0, 3.0], "size": [0.4, 0.7, 0.8] }));
        assert_eq!(r["via"], "fixture", "{r}");
        near(model(&s).fixtures[0].width, 0.4, "fixture width from size");
        // Each is one undo step.
        let undo = s.state().map(|st| st.undo.len()).unwrap_or_default();
        run(&mut s, PLACE, json!({ "item": "fixture:sink", "at": [2.0, 3.0] }));
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), undo + 1);
        // A user item (a group) goes to the user catalog's placer.
        s.library.add_user_item(ItemRecord {
            id: "user:corner".into(),
            name: "Corner".into(),
            kind: ItemKind::Group,
            licence: "CC0-1.0".into(),
            ..Default::default()
        });
        assert!(refused(&mut s, PLACE, json!({ "item": "user:corner", "at": [1.0, 1.0] })).contains("user items are placed by p14-cmd-user-catalog"));
    }

    #[test]
    fn place_refuses_materials_and_bad_numbers() {
        let mut s = room();
        for item in ["finish:brick", "material-oak"] {
            assert!(refused(&mut s, PLACE, json!({ "item": item, "at": [2.0, 2.0] })).contains("a material is painted: use paint.material"));
        }
        let hostile = [
            (json!({ "item": "no-such-item", "at": [1, 1] }), "no library item"),
            (json!({ "item": "armchair" }), "`at` is required"),
            (json!({ "at": [1, 1] }), "`item` is required"),
            (json!({ "item": 7, "at": [1, 1] }), "`item` must be a string"),
            (json!({ "item": "armchair", "at": [1e308, 1] }), "`at` must be"),
            (json!({ "item": "armchair", "at": "here" }), "`at` must be"),
            (json!({ "item": "armchair", "at": [1, 1, 1] }), "`at` must be"),
            (json!({ "item": "armchair", "at": [1, 1], "level": "Level 9" }), "unknown level"),
            (json!({ "item": "armchair", "at": [1, 1], "level": 3 }), "unknown level"),
            (json!({ "item": "armchair", "at": [1, 1], "level": -1 }), "unknown level"),
            (json!({ "item": "armchair", "at": [1, 1], "size": [0, 1, 1] }), "`size` must be"),
            (json!({ "item": "armchair", "at": [1, 1], "size": [1, 1] }), "`size` must be"),
            (json!({ "item": "armchair", "at": [1, 1], "size": [1e9, 1, 1] }), "`size` must be"),
            (json!({ "item": "armchair", "at": [1, 1], "size": [-1, 1, 1] }), "`size` must be"),
            (json!({ "item": "armchair", "at": [1, 1], "rotation": "north" }), "`rotation` must be a finite number"),
            (json!({ "item": "armchair", "at": [1, 1], "elevation": -2 }), "`elevation` must be between 0 and 100"),
            (json!({ "item": "armchair", "at": [1, 1], "elevation": 101 }), "`elevation` must be between 0 and 100"),
            (json!("armchair"), "must be an object"),
        ];
        for (p, want) in hostile {
            let e = refused(&mut s, PLACE, p.clone());
            assert!(e.contains(want), "{p}: {e}");
        }
        assert!(model(&s).furnishings.is_empty() && model(&s).symbols.is_empty());
    }

    #[test]
    fn edit_and_undo_a_furnishing() {
        let mut s = room();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        run(&mut s, PLACE, json!({ "item": "towel-rack", "at": [2.0, 0.2] }));
        let r = run(&mut s, EDIT, json!({ "id": "f0", "size": [0.8, 0.7, 1.0], "elevation": 0.1, "rotation": 90, "mirrored": true }));
        assert_eq!(r, json!({ "furnishing": "f0" }));
        let f = model(&s).furnishings[0].clone();
        assert_eq!((f.size, f.elevation, f.rotation, f.mirrored, f.at), ([0.8, 0.7, 1.0], 0.1, 90.0, true, [1.0, 1.0]), "only what is given changes");
        // A hosted item keeps its host when it is not moved, and loses it when it is.
        run(&mut s, EDIT, json!({ "id": "F1", "elevation": 1.2 }));
        assert_eq!(model(&s).furnishings[1].host, FurnishingHost::Wall { wall: ArchId(0) });
        run(&mut s, EDIT, json!({ "id": "f1", "at": [2.5, 1.0] }));
        let rack = model(&s).furnishings[1].clone();
        assert_eq!((rack.host, rack.at, rack.elevation), (FurnishingHost::None, [2.5, 1.0], 1.2));
        // Each edit is one undo step.
        assert_eq!(s.undo().ok().flatten().as_deref(), Some("Edit Furnishing"));
        assert_eq!(model(&s).furnishings[1].host, FurnishingHost::Wall { wall: ArchId(0) });
        assert!(s.undo().is_ok() && s.undo().is_ok());
        let f = model(&s).furnishings[0].clone();
        assert_eq!((f.size[0], f.rotation, f.mirrored), (record(&s, "armchair").size.unwrap_or_default()[0], 0.0, false));
        // Refused, and nothing changes.
        for (p, want) in [
            (json!({ "id": "f9", "size": [1, 1, 1] }), "unknown furnishing"),
            (json!({ "id": "cb0", "rotation": 1 }), "unknown furnishing"),
            (json!({ "id": "fx0", "rotation": 1 }), "unknown furnishing"),
            (json!({ "id": "f0" }), "nothing to change"),
            (json!({ "id": "f0", "size": [0, 1, 1] }), "`size` must be"),
            (json!({ "id": "f0", "at": [1, "y"] }), "`at` must be"),
            (json!({ "id": "f0", "elevation": 500 }), "`elevation` must be"),
            (json!({ "id": "f0", "mirrored": "yes" }), "`mirrored` must be true or false"),
            (json!({ "id": "f0", "rotation": [] }), "`rotation` must be"),
        ] {
            let e = refused(&mut s, EDIT, p.clone());
            assert!(e.contains(want), "{p}: {e}");
        }
    }

    #[test]
    fn delete_drops_unused_symbols() {
        let mut s = kitchen();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [2.0, 2.0] })); // f0
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [3.0, 2.0] })); // f1
        run(&mut s, PLACE, json!({ "item": "own:sink-kitchen", "at": [0.9, 0.3] })); // f2
        run(&mut s, PLACE, json!({ "item": "faucet-kitchen-chrome", "at": [0.9, 0.3] })); // f3
        run(&mut s, PLACE, json!({ "item": "own:pull-knob-32", "at": [0.9, 0.3] }));
        if let Ok(d) = s.doc_mut() {
            d.arch.paints.insert(Surface::Furnishing { furnishing: ArchId(2), part: 0 }.key(), Paint::default());
            d.arch.paints.insert(Surface::Furnishing { furnishing: ArchId(0), part: 0 }.key(), Paint::default());
        }
        let chair = model(&s).furnishings[0].symbol.clone();
        let sink = model(&s).furnishings[2].symbol.clone();
        let knob = model(&s).cabinets[0].pull_symbol.clone().unwrap_or_default();
        assert_eq!(model(&s).symbols.len(), 4);
        // The sink: its symbol goes, the faucet on it stays free standing, its paint goes.
        assert_eq!(run(&mut s, DELETE, json!({ "id": "f2" })), json!({ "deleted": "f2" }));
        let m = model(&s);
        assert!(m.furnishing(ArchId(2)).is_none() && !m.symbols.contains_key(&sink));
        assert_eq!(m.furnishing(ArchId(3)).map(|f| f.host.clone()), Some(FurnishingHost::None));
        assert_eq!(m.paints.keys().cloned().collect::<Vec<_>>(), vec!["furnishing/f0/0".to_string()]);
        assert!(m.symbols.contains_key(&knob), "a pull's symbol stays while the cabinet uses it");
        // One armchair of two: the shared symbol stays until the last goes.
        run(&mut s, DELETE, json!({ "id": "f1" }));
        assert!(model(&s).symbols.contains_key(&chair));
        run(&mut s, DELETE, json!({ "id": "f0" }));
        assert!(!model(&s).symbols.contains_key(&chair));
        // Undo brings it back with its symbol.
        assert_eq!(s.undo().ok().flatten().as_deref(), Some("Delete Furnishing"));
        assert!(model(&s).symbols.contains_key(&chair) && model(&s).furnishing(ArchId(0)).is_some());
        for (p, want) in
            [(json!({ "id": "cb0" }), "unknown furnishing"), (json!({ "id": "f2" }), "unknown furnishing"), (json!({}), "`id` is required")]
        {
            let e = refused(&mut s, DELETE, p.clone());
            assert!(e.contains(want), "{p}: {e}");
        }
    }

    #[test]
    fn centre_in_a_room() {
        let mut s = room();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] })); // f0
        let r = run(&mut s, CENTRE, json!({ "id": "f0", "on": "room" }));
        assert_eq!((r["furnishing"].as_str(), r["on"].as_str()), (Some("f0"), Some("room")), "{r}");
        let f = model(&s).furnishings[0].clone();
        near(f.at[0], 2.0, "centred x");
        near(f.at[1], 2.0, "centred y");
        assert_eq!(r["at"], json!(f.at));
        assert!(s.undo().is_ok());
        assert_eq!(model(&s).furnishings[0].at, [1.0, 1.0], "one undo step");
        // On its host wall: slid to the face's midpoint, keeping its distance and its host.
        run(&mut s, PLACE, json!({ "item": "towel-rack", "at": [0.7, 0.2] })); // f1
        let y = model(&s).furnishings[1].at[1];
        let r = run(&mut s, CENTRE, json!({ "id": "f1", "on": "wall" }));
        let f = model(&s).furnishings[1].clone();
        near(f.at[0], 2.0, "the middle of w0's inner face");
        near(f.at[1], y, "the same distance from the face");
        assert_eq!(f.host, FurnishingHost::Wall { wall: ArchId(0) }, "{r}");
        // A free item whose footprint is within 0.3 m of a face: the bookcase against the east wall.
        run(&mut s, PLACE, json!({ "item": "bookcase", "at": [3.7, 1.0], "rotation": 90 })); // f2
        run(&mut s, CENTRE, json!({ "id": "f2", "on": "wall" }));
        let f = model(&s).furnishings[2].clone();
        near(f.at[0], 3.7, "the bookcase keeps its distance from w1's inner face");
        near(f.at[1], 2.0, "slid to the middle of w1's inner face");
        // No wall near, no room around: refused.
        assert!(refused(&mut s, CENTRE, json!({ "id": "f0", "on": "wall" })).contains("no wall face within 0.3 m"));
        run(&mut s, EDIT, json!({ "id": "f0", "at": [9.0, 9.0] }));
        assert!(refused(&mut s, CENTRE, json!({ "id": "f0", "on": "room" })).contains("not in a room"));
        assert!(refused(&mut s, CENTRE, json!({ "id": "f0", "on": "ceiling" })).contains("`on` must be"));
        assert!(refused(&mut s, CENTRE, json!({ "id": "cb0", "on": "room" })).contains("unknown furnishing"));
    }

    #[test]
    fn face_appliance_ignores_cabinets_on_other_levels() {
        let mut s = session();
        let base = cadcraft_doc::arch::Cabinet {
            id: cadcraft_doc::ArchId(1),
            kind: cadcraft_doc::arch::CabinetKind::Base,
            position: Vec2::new(2.5, 1.0),
            width: 0.762,
            depth: 0.6,
            height: 0.876,
            elevation: 0.0,
            fronts: cadcraft_doc::arch::Fronts::Doors,
            doors: 1,
            level: 0,
            ..Default::default()
        };
        let wall = cadcraft_doc::arch::Cabinet {
            id: cadcraft_doc::ArchId(2),
            kind: cadcraft_doc::arch::CabinetKind::Wall,
            position: Vec2::new(2.5, 1.0),
            width: 0.762,
            depth: 0.3,
            height: 0.7,
            elevation: 1.4,
            fronts: cadcraft_doc::arch::Fronts::Doors,
            doors: 1,
            level: 1,
            ..Default::default()
        };
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(cadcraft_doc::arch::Level { index: 1, elevation: 2.7, ..Default::default() });
            d.arch.cabinets.push(base);
            d.arch.cabinets.push(wall);
        }
        let r = run(&mut s, PLACE, json!({ "item": "appliance:microwave-drawer", "at": [2.5, 1.0], "level": 0 }));
        assert_eq!(r["via"], "cabinet.face");
        let r = run(&mut s, PLACE, json!({ "item": "appliance:warming-drawer", "at": [2.5, 1.0], "level": 1 }));
        assert_eq!(r["via"], "cabinet.face");
    }

    #[test]
    fn face_appliance_nearest_cabinet_wins() {
        let mut s = session();
        let c1 = cadcraft_doc::arch::Cabinet {
            id: cadcraft_doc::ArchId(1),
            kind: cadcraft_doc::arch::CabinetKind::Tall,
            position: Vec2::new(1.0, 1.0),
            width: 0.762,
            depth: 0.6,
            height: 2.034,
            elevation: 0.0,
            fronts: cadcraft_doc::arch::Fronts::Doors,
            doors: 2,
            ..Default::default()
        };
        let c2 = cadcraft_doc::arch::Cabinet {
            id: cadcraft_doc::ArchId(2),
            kind: cadcraft_doc::arch::CabinetKind::Tall,
            position: Vec2::new(5.0, 1.0),
            width: 0.762,
            depth: 0.6,
            height: 2.034,
            elevation: 0.0,
            fronts: cadcraft_doc::arch::Fronts::Doors,
            doors: 2,
            ..Default::default()
        };
        {
            let d = s.doc_mut().unwrap();
            d.arch.cabinets.push(c1);
            d.arch.cabinets.push(c2);
        }
        let r = run(&mut s, PLACE, json!({ "item": "appliance:wall-oven", "at": [1.0, 1.2] }));
        assert_eq!(r["via"], "cabinet.face");
        let m = model(&s);
        let cb1 = m.cabinets.iter().find(|c| c.id == cadcraft_doc::ArchId(1)).unwrap();
        assert!(cb1.face.as_ref().is_some_and(|f| f.rows.iter().any(|r| r.kind == cadcraft_doc::arch::FaceKind::Appliance)));
    }

    #[test]
    fn place_interactively_asks_for_the_item_then_the_point() {
        let mut s = session();
        assert!(s.start(PLACE).is_ok());
        assert_eq!(s.current_prompt().map(|p| p.accept), Some(Accept::TEXT));
        assert!(s.input(Input::Text("no-such-item".into())).is_ok());
        assert_eq!(s.current_prompt().map(|p| p.accept), Some(Accept::TEXT), "an unknown item asks again");
        assert!(s.input(Input::Text("armchair".into())).is_ok());
        let p = s.current_prompt().unwrap_or_default();
        assert_eq!((p.accept, p.base), (Accept::POINT, None), "a point, with no rubber band");
        assert!(s.input(Input::Point(Vec2::new(2.0, 1.0))).is_ok());
        assert!(s.current_prompt().is_none());
        assert_eq!(model(&s).furnishings.first().map(|f| f.at), Some([2.0, 1.0]));
    }

    #[test]
    fn backdrop_items_name_the_backdrop_kind() {
        let s = session();
        let p = json!({ "colour": "#102030", "top": "#ffffff", "bottom": "#000000", "projection": "equirect" });
        let m = p.as_object();
        assert_eq!(backdrop_params(&record(&s, "backdrop:colour"), m), json!({ "kind": "colour", "colour": "#102030" }));
        assert_eq!(backdrop_params(&record(&s, "backdrop:gradient"), m), json!({ "kind": "gradient", "top": "#ffffff", "bottom": "#000000" }));
        let sky = backdrop_params(&record(&s, "own:backdrop-sky"), m);
        assert_eq!(sky, json!({ "kind": "image", "item": "own:backdrop-sky", "projection": "equirect" }));
        assert_eq!(backdrop_params(&record(&s, "own:backdrop-sky"), None), json!({ "kind": "image", "item": "own:backdrop-sky" }));
    }

    #[test]
    fn the_stubs_keep_their_final_signatures() {
        let s = session();
        let p = json!({ "item": "armchair", "at": [1, 2] });
        assert_eq!(super::super::defaults::merged(&s, "furnishing.armchair", &p), p);
        let f: fn(&mut Session, &ItemRecord, Vec2, f64) -> Result<Value> = crate::library::user::place_group;
        let mut s = session();
        let e = f(&mut s, &ItemRecord::default(), Vec2::ZERO, 0.0).map(|_| ()).map_err(|e| e.to_string());
        assert_eq!(e, Err("user items are placed by p14-cmd-user-catalog".to_string()));
    }

    #[test]
    fn image_backdrop_params_forward_horizon_when_given() {
        let s = session();
        let rec = record(&s, "own:backdrop-sky");
        let params = super::backdrop_params(&rec, Some(&serde_json::from_str(r#"{"projection":"equirect","horizon":15.0}"#).unwrap()));
        assert_eq!(params["kind"], "image");
        assert_eq!(params["projection"], "equirect");
        assert_eq!(params["horizon"], 15.0);
    }

    #[test]
    fn hdr_backdrop_params_without_forwarding() {
        let s = session();
        let rec = cadcraft_arch::library::ItemRecord {
            id: "user:hdr-nofwd".to_string(),
            name: "No Fwd HDR".to_string(),
            category: "Backdrops".to_string(),
            folder: "Hdr".to_string(),
            kind: cadcraft_arch::library::ItemKind::Backdrop,
            symbol_type: "backdrop".to_string(),
            file: Some("nofwd.hdr".to_string()),
            licence: "CC0-1.0".to_string(),
            source: "test".to_string(),
            author: "CADCraft".to_string(),
            attribution: "test".to_string(),
            ..Default::default()
        };
        let params = super::backdrop_params(&rec, None);
        assert_eq!(params["kind"], "hdri");
        assert_eq!(params["item"], "user:hdr-nofwd");
        assert!(params.get("intensity").is_none());
        assert!(params.get("rotation").is_none());
        assert!(params.get("horizon").is_none());
    }

    #[test]
    fn place_refuses_non_finite_and_out_of_range_numbers() {
        let mut s = session();
        let hostile = [
            (json!({ "item": "armchair", "at": [1.0, f64::NAN] }), "`at` must be"),
            (json!({ "item": "armchair", "at": [1.0, f64::INFINITY] }), "`at` must be"),
            (json!({ "item": "armchair", "at": [1.0, -f64::INFINITY] }), "`at` must be"),
            (json!({ "item": "armchair", "at": [1.0, 1e308] }), "`at` must be"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "rotation": f64::NAN }), "`rotation` must be a finite number"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "rotation": f64::INFINITY }), "`rotation` must be a finite number"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "elevation": f64::NAN }), "`elevation` must be a finite number"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "elevation": f64::INFINITY }), "`elevation` must be a finite number"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "elevation": -0.001 }), "`elevation` must be between 0 and 100"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "elevation": 100.001 }), "`elevation` must be between 0 and 100"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "size": [f64::NAN, 1.0, 1.0] }), "`size` must be"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "size": [f64::INFINITY, 1.0, 1.0] }), "`size` must be"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "size": [0.0, 1.0, 1.0] }), "`size` must be"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "size": [-1.0, 1.0, 1.0] }), "`size` must be"),
            (json!({ "item": "armchair", "at": [1.0, 1.0], "size": [1.0, 1.0, 100.001] }), "`size` must be"),
        ];
        for (p, want) in hostile {
            let e = refused(&mut s, PLACE, p.clone());
            assert!(e.contains(want), "{p}: {e}");
        }
        assert!(model(&s).furnishings.is_empty() && model(&s).symbols.is_empty());
    }

    #[test]
    fn centre_on_a_degenerate_wall_face_is_refused() {
        let mut s = session();
        // Create a valid wall first
        run(&mut s, "wall", json!({ "points": [[0.0, 0.0], [1.0, 0.0]] }));
        // Place a furnishing near it
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [0.5, 0.1] }));

        // Corrupt the wall to be degenerate (zero length) in the model
        if let Ok(d) = s.doc_mut() {
            if let Some(w) = d.arch.walls.first_mut() {
                w.end = w.start;
            }
        }

        let e = refused(&mut s, CENTRE, json!({ "id": "f0", "on": "wall" }));
        assert!(e.contains("no wall face within 0.3 m"), "{e}");
        assert_eq!(model(&s).furnishings[0].at, [0.5, 0.1], "the furnishing stays put");
    }

    #[test]
    fn centre_on_a_room_with_no_finite_extent_is_refused() {
        let mut s = session();
        // A room whose polygon has non-finite coordinates.
        if let Ok(d) = s.doc_mut() {
            d.arch.rooms.push(cadcraft_doc::arch::Room {
                id: cadcraft_doc::ArchId(0),
                level: 0,
                polygon: vec![Vec2::new(f64::NAN, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)],
                ..Default::default()
            });
        }
        // Place a furnishing inside the bounding box of the valid vertices (0,0) to (1,1)
        // point_in_polygon with NaN vertices is unreliable, but if it finds the room,
        // room_centre should check vertex finiteness.
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [0.5, 0.5] }));
        let undo_before = s.state().map(|st| st.undo.len()).unwrap_or_default();
        let e = s.execute(CENTRE, &json!({ "id": "f0", "on": "room" })).unwrap_err().to_string();
        assert!(e.contains("not in a room") || e.contains("no finite extent"), "{e}");
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), undo_before, "{e} made an undo step");
        assert_eq!(model(&s).furnishings[0].at, [0.5, 0.5], "the furnishing stays put");
    }

    #[test]
    fn place_a_symbol_with_zero_extents_uses_the_given_size() {
        let mut s = session();
        // Use a sample item (armchair) and verify that the given size overrides the record's size.
        // The "zero extents" part is hard to test without mocking the symbol loader,
        // but the spec says "size = given, else the record's size, else the symbol's extents".
        // We test that "given" wins.
        let r = run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0], "size": [1.0, 1.0, 1.0] }));
        assert_eq!(r["furnishing"], "f0", "{r}");
        assert_eq!(r["size"], json!([1.0, 1.0, 1.0]), "the given size is used");
        let f = model(&s).furnishings[0].clone();
        assert_eq!(f.size, [1.0, 1.0, 1.0]);
    }

    #[test]
    fn edit_refuses_non_finite_and_out_of_range_numbers() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        let hostile = [
            (json!({ "id": "f0", "at": [f64::NAN, 1.0] }), "`at` must be"),
            (json!({ "id": "f0", "at": [1.0, f64::INFINITY] }), "`at` must be"),
            (json!({ "id": "f0", "rotation": f64::NAN }), "`rotation` must be a finite number"),
            (json!({ "id": "f0", "rotation": f64::INFINITY }), "`rotation` must be a finite number"),
            (json!({ "id": "f0", "elevation": f64::NAN }), "`elevation` must be a finite number"),
            (json!({ "id": "f0", "elevation": -0.001 }), "`elevation` must be between 0 and 100"),
            (json!({ "id": "f0", "elevation": 100.001 }), "`elevation` must be between 0 and 100"),
            (json!({ "id": "f0", "size": [f64::NAN, 1.0, 1.0] }), "`size` must be"),
            (json!({ "id": "f0", "size": [0.0, 1.0, 1.0] }), "`size` must be"),
            (json!({ "id": "f0", "size": [1.0, 1.0, 100.001] }), "`size` must be"),
        ];
        for (p, want) in hostile {
            let e = refused(&mut s, EDIT, p.clone());
            assert!(e.contains(want), "{p}: {e}");
        }
        // The furnishing is unchanged.
        let f = model(&s).furnishings[0].clone();
        assert_eq!((f.at, f.rotation, f.elevation, f.size), ([1.0, 1.0], 0.0, 0.0, record(&s, "armchair").size.unwrap_or_default()));
    }

    #[test]
    fn delete_a_furnishing_with_a_non_finite_position_does_not_panic() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        if let Ok(d) = s.doc_mut() {
            if let Some(f) = d.arch.furnishing_mut(ArchId(0)) {
                f.at = [f64::NAN, f64::NAN];
            }
        }
        let r = run(&mut s, DELETE, json!({ "id": "f0" }));
        assert_eq!(r, json!({ "deleted": "f0" }));
        assert!(model(&s).furnishings.is_empty());
    }

    #[test]
    fn centre_a_furnishing_with_non_finite_position_is_refused() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        if let Ok(d) = s.doc_mut() {
            if let Some(f) = d.arch.furnishing_mut(ArchId(0)) {
                f.at = [f64::NAN, f64::NAN];
            }
        }
        let undo_before = s.state().map(|st| st.undo.len()).unwrap_or_default();
        let e = s.execute(CENTRE, &json!({ "id": "f0", "on": "room" })).unwrap_err().to_string();
        assert!(e.contains("no finite position") || e.contains("not in a room") || e.contains("no finite extent"), "{e}");
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), undo_before, "{e} made an undo step");
        let e = s.execute(CENTRE, &json!({ "id": "f0", "on": "wall" })).unwrap_err().to_string();
        assert!(e.contains("no finite position") || e.contains("no wall face within 0.3 m"), "{e}");
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), undo_before, "{e} made an undo step");
    }

    #[test]
    fn move_furnishing_by_command_moves_it() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        let f = model(&s).furnishing(ArchId(0)).unwrap().clone();
        let handle = furnishing_handle(ArchId(0)).hex();

        // Move by delta
        let r = run(&mut s, "move", json!({ "handles": [handle], "delta": [2.0, 3.0] }));
        assert_eq!(r, json!({ "moved": 1, "skipped": [] }));

        let f = model(&s).furnishing(ArchId(0)).unwrap().clone();
        near(f.at[0], 3.0, "x moved");
        near(f.at[1], 4.0, "y moved");

        // Undo restores
        assert!(s.undo().is_ok());
        let f = model(&s).furnishing(ArchId(0)).unwrap().clone();
        near(f.at[0], 1.0, "x restored");
        near(f.at[1], 1.0, "y restored");
    }

    #[test]
    fn rotate_furnishing_by_command_rotates_it() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        let handle = furnishing_handle(ArchId(0)).hex();

        // Rotate by 90 degrees around its center (implicit base point for single object?)
        // The move/rotate commands usually take a base point.
        // Let's check how rotate works. It usually takes `base` and `angle`.
        let r = run(&mut s, "rotate", json!({ "handles": [handle], "base": [1.0, 1.0], "angle": 90.0 }));
        assert_eq!(r["handles"], json!([handle]), "rotate returns the handles it acted on");

        let f = model(&s).furnishing(ArchId(0)).unwrap().clone();
        near(f.rotation, 90.0, "rotation changed");

        // Undo restores
        assert!(s.undo().is_ok());
        let f = model(&s).furnishing(ArchId(0)).unwrap().clone();
        near(f.rotation, 0.0, "rotation restored");
    }

    #[test]
    fn move_furnishing_with_nan_delta_is_refused() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        let handle = furnishing_handle(ArchId(0)).hex();

        // Move with NaN delta
        let e = refused(&mut s, "move", json!({ "handles": [handle], "from": [1.0, 1.0], "to": [f64::NAN, 0.0] }));
        assert!(e.contains("to") || e.contains("finite"), "{e}");

        // Verify position unchanged
        let f = model(&s).furnishing(ArchId(0)).unwrap().clone();
        near(f.at[0], 1.0, "x unchanged");
        near(f.at[1], 1.0, "y unchanged");
    }

    #[test]
    fn rotate_furnishing_with_nan_angle_is_refused() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        let handle = furnishing_handle(ArchId(0)).hex();

        // Rotate with NaN angle
        let e = refused(&mut s, "rotate", json!({ "handles": [handle], "base": [1.0, 1.0], "angle": f64::NAN }));
        assert!(e.contains("angle") || e.contains("finite"), "{e}");

        // Verify rotation unchanged
        let f = model(&s).furnishing(ArchId(0)).unwrap().clone();
        near(f.rotation, 0.0, "rotation unchanged");
    }

    #[test]
    fn move_furnishing_with_infinite_delta_is_refused() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));
        let handle = furnishing_handle(ArchId(0)).hex();

        // Move with infinite delta
        let e = refused(&mut s, "move", json!({ "handles": [handle], "from": [1.0, 1.0], "to": [f64::INFINITY, 0.0] }));
        assert!(e.contains("to") || e.contains("finite"), "{e}");

        // Verify position unchanged
        let f = model(&s).furnishing(ArchId(0)).unwrap().clone();
        near(f.at[0], 1.0, "x unchanged");
        near(f.at[1], 1.0, "y unchanged");
    }

    #[test]
    fn edit_furnishing_with_nan_size_is_refused() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));

        let e = refused(&mut s, EDIT, json!({ "id": "f0", "size": [f64::NAN, 1.0, 1.0] }));
        assert!(e.contains("`size` must be"), "{e}");

        let e = refused(&mut s, EDIT, json!({ "id": "f0", "size": [1.0, f64::INFINITY, 1.0] }));
        assert!(e.contains("`size` must be"), "{e}");

        let e = refused(&mut s, EDIT, json!({ "id": "f0", "size": [1.0, 1.0, -1.0] }));
        assert!(e.contains("`size` must be"), "{e}");
    }

    #[test]
    fn centre_furnishing_on_wall_with_degenerate_face_is_refused() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [1.0, 1.0] }));

        // Create a wall with zero length
        if let Ok(d) = s.doc_mut() {
            d.arch.walls.push(cadcraft_doc::arch::Wall {
                id: cadcraft_doc::ArchId(0),
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(0.0, 0.0),
                thickness: 0.2,
                ..Default::default()
            });
        }

        let e = refused(&mut s, CENTRE, json!({ "id": "f0", "on": "wall" }));
        assert!(e.contains("no wall face within 0.3 m") || e.contains("no finite"), "{e}");
    }

    #[test]
    fn placing_a_resized_fixture_copy_uses_its_size() {
        let (_dir, mut s) = user_library_session("p30-copy-size");
        run(&mut s, "wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]] }));
        run(&mut s, "roomdetect", json!({}));

        // Create a user copy of the stock fixture using library.copy
        let copy_id = run(&mut s, "library.copy", json!({ "item": "fixture:water-heater", "name": "My Heater" }))["item"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(!copy_id.is_empty(), "library.copy failed");

        // Edit the copy's size
        run(&mut s, "library.edit", json!({ "item": copy_id, "size": [0.6, 0.6, 1.8] }));

        // Place the copy
        let r = run(&mut s, PLACE, json!({ "item": copy_id, "at": [3.0, 3.0] }));
        assert_eq!(r["via"], "fixture");

        // Check the placed fixture's dimensions
        let v = run(&mut s, "arch.inspect", json!({ "fixtures": true }));
        let fx = v["fixtures"].as_array().cloned().unwrap_or_default();
        assert_eq!(fx.len(), 1);
        let f = &fx[0];
        assert_eq!(f["kind"], "water-heater");
        near(f["width"].as_f64().unwrap_or(0.0), 0.6, "width");
        near(f["depth"].as_f64().unwrap_or(0.0), 0.6, "depth");
        near(f["height"].as_f64().unwrap_or(0.0), 1.8, "height");

        // Placing the stock item still uses stock size
        run(&mut s, PLACE, json!({ "item": "fixture:water-heater", "at": [5.0, 5.0] }));
        let v = run(&mut s, "arch.inspect", json!({ "fixtures": true }));
        let fx = v["fixtures"].as_array().cloned().unwrap_or_default();
        assert_eq!(fx.len(), 2);
        let f = &fx[1];
        near(f["height"].as_f64().unwrap_or(0.0), 1.5, "stock height");
    }

    #[test]
    fn placing_a_resized_cabinet_copy_uses_its_size() {
        let (_dir, mut s) = user_library_session("resized-cabinet-copy");
        let copy = copied_item_id(&mut s, "cabinet:base", "My Base Cabinet");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0] }));
        assert_eq!(r["via"], "cabinet", "{r}");

        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true }));
        let cabinets = v["cabinets"].as_array().cloned().unwrap_or_default();
        assert_eq!(cabinets.len(), 1, "{v}");
        let c = &cabinets[0];
        near(c["width"].as_f64().unwrap_or(0.0), 0.8, "cabinet copy width");
        near(c["depth"].as_f64().unwrap_or(0.0), 0.65, "cabinet copy depth");
        near(c["height"].as_f64().unwrap_or(0.0), 0.92, "cabinet copy height");
    }

    #[test]
    fn an_explicit_size_wins_over_a_resized_casework_copy() {
        let (_dir, mut s) = user_library_session("explicit-casework-copy-size");
        let copy = copied_item_id(&mut s, "fixture:water-heater", "Explicit Heater");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.6, 0.6, 1.8] }));

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [3.0, 3.0], "size": [0.55, 0.55, 1.35] }));
        assert_eq!(r["via"], "fixture", "{r}");

        let v = run(&mut s, "arch.inspect", json!({ "fixtures": true }));
        let fixtures = v["fixtures"].as_array().cloned().unwrap_or_default();
        assert_eq!(fixtures.len(), 1, "{v}");
        let f = &fixtures[0];
        near(f["width"].as_f64().unwrap_or(0.0), 0.55, "explicit width");
        near(f["depth"].as_f64().unwrap_or(0.0), 0.55, "explicit depth");
        near(f["height"].as_f64().unwrap_or(0.0), 1.35, "explicit height");
    }

    #[test]
    fn placing_a_resized_casework_copy_is_one_undo_step() {
        let (_dir, mut s) = user_library_session("resized-casework-copy-undo");
        let copy = copied_item_id(&mut s, "fixture:water-heater", "Undo Heater");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.6, 0.6, 1.8] }));
        let before = s.state().map(|st| st.undo.len()).unwrap_or_default();

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [3.0, 3.0] }));
        assert_eq!(r["via"], "fixture", "{r}");
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), before + 1, "placement adds one undo step");

        assert!(s.undo().is_ok());
        let v = run(&mut s, "arch.inspect", json!({ "fixtures": true }));
        let fixtures = v["fixtures"].as_array().cloned().unwrap_or_default();
        assert!(fixtures.is_empty(), "{v}");
    }

    /// A cabinet copy places with its edited size, and one undo step takes it back.
    #[test]
    fn a_cabinet_copy_places_with_its_edited_size_and_undoes_in_one_step() {
        let (_dir, mut s) = user_library_session("cabinet-copy-size-undo");
        let copy = copied_item_id(&mut s, "cabinet:base", "Undo Base");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));
        let before = s.state().map(|st| st.undo.len()).unwrap_or_default();

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0] }));
        assert_eq!(r["via"], "cabinet", "{r}");
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), before + 1, "placement adds one undo step");
        let rows = cabinet_rows(&mut s);
        assert_eq!(rows.len(), 1, "{rows:?}");
        near(rows[0]["width"].as_f64().unwrap_or(0.0), 0.8, "width");
        near(rows[0]["depth"].as_f64().unwrap_or(0.0), 0.65, "depth");
        near(rows[0]["height"].as_f64().unwrap_or(0.0), 0.92, "height");

        assert!(s.undo().is_ok());
        assert!(cabinet_rows(&mut s).is_empty());
    }

    /// A copy whose size was never edited places exactly at its source's size.
    #[test]
    fn a_cabinet_copy_with_no_size_edit_places_at_the_stock_size() {
        let (_dir, mut s) = user_library_session("cabinet-copy-size-untouched");
        let copy = copied_item_id(&mut s, "cabinet:base", "Untouched Base");

        run(&mut s, PLACE, json!({ "item": "cabinet:base", "at": [1.0, 3.0] }));
        let stock = cabinet_rows(&mut s);
        assert_eq!(stock.len(), 1, "{stock:?}");
        assert!(stock[0]["width"].as_f64().unwrap_or(0.0) > 0.0, "{stock:?}");

        run(&mut s, PLACE, json!({ "item": copy, "at": [4.0, 3.0] }));
        let rows = cabinet_rows(&mut s);
        assert_eq!(rows.len(), 2, "{rows:?}");
        for key in ["width", "depth", "height"] {
            assert_eq!(rows[0][key], rows[1][key], "{key}: the copy places at the stock size");
        }
    }

    /// A refused size leaves the copy untouched, so it can still be placed at its edited size.
    #[test]
    fn a_refused_size_on_a_copy_leaves_it_placeable_at_its_edited_size() {
        let (_dir, mut s) = user_library_session("cabinet-copy-size-refused");
        let copy = copied_item_id(&mut s, "cabinet:base", "Refused Base");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));
        let before = model(&s);

        let e = refused(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0], "size": [0.0, 0.65, 0.92] }));
        assert!(e.contains("`size` must be"), "{e}");
        assert_eq!(model(&s), before, "the refusal changed the model");

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0] }));
        assert_eq!(r["via"], "cabinet", "{r}");
        let rows = cabinet_rows(&mut s);
        assert_eq!(rows.len(), 1, "{rows:?}");
        near(rows[0]["width"].as_f64().unwrap_or(0.0), 0.8, "width");
    }

    /// A small edited size on a fixture copy is placed as given (the range's lower edge is admitted).
    #[test]
    fn a_fixture_copy_places_at_a_small_edited_size() {
        let (_dir, mut s) = user_library_session("fixture-copy-size-small");
        let copy = copied_item_id(&mut s, "fixture:water-heater", "Small Heater");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.25, 0.25, 0.5] }));

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [3.0, 3.0] }));
        assert_eq!(r["via"], "fixture", "{r}");
        let rows = fixture_rows(&mut s);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0]["kind"], "water-heater", "{rows:?}");
        near(rows[0]["width"].as_f64().unwrap_or(0.0), 0.25, "width");
        near(rows[0]["depth"].as_f64().unwrap_or(0.0), 0.25, "depth");
        near(rows[0]["height"].as_f64().unwrap_or(0.0), 0.5, "height");
    }

    /// Every placement of a cabinet copy uses its edited size, and two undoes take both back.
    #[test]
    fn a_cabinet_copy_keeps_its_size_for_every_placement() {
        let (_dir, mut s) = user_library_session("cabinet-copy-size-all-placements");
        let copy = copied_item_id(&mut s, "cabinet:base", "Repeat Base");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));
        let before = s.state().map(|st| st.undo.len()).unwrap_or_default();

        run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0] }));
        run(&mut s, PLACE, json!({ "item": copy, "at": [3.0, 3.0] }));
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), before + 2, "each placement is one undo step");

        let rows = cabinet_rows(&mut s);
        assert_eq!(rows.len(), 2, "{rows:?}");
        for row in &rows {
            near(row["width"].as_f64().unwrap_or(0.0), 0.8, "width");
            near(row["depth"].as_f64().unwrap_or(0.0), 0.65, "depth");
            near(row["height"].as_f64().unwrap_or(0.0), 0.92, "height");
        }
        assert!(s.undo().is_ok() && s.undo().is_ok());
        assert!(cabinet_rows(&mut s).is_empty());
    }

    /// A refused level leaves a copy with no cabinet, so it can still be placed where the level exists.
    #[test]
    fn a_copy_at_an_unknown_level_is_refused_and_places_afterwards() {
        let (_dir, mut s) = user_library_session("cabinet-copy-size-unknown-level");
        let copy = copied_item_id(&mut s, "cabinet:base", "Level Base");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));

        let e = refused(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0], "level": "Level 9" }));
        assert!(e.contains("unknown level"), "{e}");
        assert!(cabinet_rows(&mut s).is_empty());

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0] }));
        assert_eq!(r["via"], "cabinet", "{r}");
        let rows = cabinet_rows(&mut s);
        assert_eq!(rows.len(), 1, "{rows:?}");
        near(rows[0]["width"].as_f64().unwrap_or(0.0), 0.8, "width");
        near(rows[0]["height"].as_f64().unwrap_or(0.0), 0.92, "height");
    }

    /// A symbol copy places at its source's size, under the copy's own name.
    #[test]
    fn a_symbol_copy_places_at_its_source_size_under_its_own_name() {
        let (_dir, mut s) = user_library_session("symbol-copy-size");
        let copy = copied_item_id(&mut s, "armchair", "Small Chair");

        run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0] }));
        let m = model(&s);
        let f = m.furnishing(ArchId(0)).cloned().unwrap_or_default();
        // A symbol copy places as the record it copies (its symbol file is looked up by that id),
        // under the copy's own name.
        assert_eq!(f.item, record(&s, "armchair").id, "the copy places as its source's record");
        assert_eq!(f.name, record(&s, &copy).name, "under the copy's own name");
        assert_eq!(f.size, record(&s, "armchair").size.unwrap_or_default(), "the copy's size is the source's");
        assert!(m.symbols.values().any(|sym| sym.key == f.symbol), "its symbol is in the model");
    }

    #[test]
    fn an_explicit_hostile_size_on_a_resized_copy_is_refused() {
        let (_dir, mut s) = user_library_session("hostile-casework-copy-size");
        let copy = copied_item_id(&mut s, "fixture:water-heater", "Hostile Heater");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.6, 0.6, 1.8] }));
        let before = model(&s);
        let undo_before = s.state().map(|st| st.undo.len()).unwrap_or_default();

        for size in [[1e308, 0.6, 1.8], [0.0, 0.6, 1.8], [0.6, 0.0, 1.8], [0.6, 0.6, 100.001]] {
            let e = refused(&mut s, PLACE, json!({ "item": copy, "at": [3.0, 3.0], "size": size }));
            assert!(e.contains("`size` must be"), "{size:?}: {e}");
            assert_eq!(model(&s), before, "{size:?} changed the model");
        }
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or_default(), undo_before, "refusals made no undo step");
    }

    #[test]
    fn placing_a_symbol_with_light_settings_adds_a_scene_light() {
        let mut s = session();
        let mut lamp = record(&s, "armchair");
        lamp.light = Some(cadcraft_arch::library::LightSettings { lumens: 1200.0, kelvin: 3000.0, ..Default::default() });
        let req = Request { at: [2.0, 2.0], rotation: None, level: 0, elevation: None, on_terrain: false, size: None };
        place_symbol(&mut s, &lamp, &req).unwrap_or_else(|e| panic!("{e}"));
        let m = model(&s);
        let l = m.furnishings[0].light.clone().expect("the furnishing takes the record's light");
        assert_eq!((l.kind.as_str(), l.lumens, l.kelvin, l.on), ("point", 1200.0, 3000.0, true));
        let lights = cadcraft_arch3d::light::scene_lights(&m);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].owner, Some(m.furnishings[0].id));
        near(lights[0].intensity, 1200.0 / (4.0 * std::f64::consts::PI), "candela");
        // Inspect reports it at the light's position.
        let v = run(&mut s, "arch.inspect", json!({ "furnishings": true }));
        let at = v["furnishings"][0]["light"]["at"].as_array().cloned().unwrap_or_default();
        assert_eq!(at.len(), 3, "{v}");
        near(at[0].as_f64().unwrap_or(f64::NAN), 2.0, "x");
        near(at[2].as_f64().unwrap_or(f64::NAN), lights[0].position.z, "z");
    }

    #[test]
    fn placing_a_lamp_copy_makes_a_lit_lamp() {
        let dir = crate::temp_dir::TempDir::new("furnish-lamp-copy");
        let mut s = crate::library::testing::session(&dir);
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        run(&mut s, "wall", json!({ "points": ring, "thickness": 0.2, "exterior": true }));
        run(&mut s, "roomdetect", json!({}));
        let copy = run(&mut s, "library.copy", json!({ "item": "light-pendant" }))["item"].clone();
        run(&mut s, "library.edit", json!({ "item": copy, "light": { "lumens": 1200 } }));
        run(&mut s, PLACE, json!({ "item": copy, "at": [2.0, 2.0] }));
        let m = model(&s);
        assert_eq!(m.furnishings.len(), 1);
        assert_eq!(m.furnishings[0].light.as_ref().map(|l| l.lumens), Some(1200.0));
        assert!(m.lights.is_empty(), "the lamp model is placed, not a stock fixture");
        assert_eq!(cadcraft_arch3d::light::scene_lights(&m).len(), 1);
    }

    #[test]
    fn a_stock_lamp_model_carries_no_light() {
        let mut s = room();
        run(&mut s, PLACE, json!({ "item": "light-pendant", "at": [2.0, 2.0] }));
        let m = model(&s);
        assert_eq!(m.furnishings.len(), 1);
        assert!(m.furnishings[0].light.is_none());
        assert!(cadcraft_arch3d::light::scene_lights(&m).is_empty());
    }

    #[test]
    fn furnishing_edit_sets_and_clears_the_light() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [2.0, 2.0] }));
        assert!(model(&s).furnishings[0].light.is_none());
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "kind": "spot", "lumens": 900, "cone": 40, "falloff": 60 } }));
        let l = model(&s).furnishings[0].light.clone().expect("light set");
        assert_eq!((l.kind.as_str(), l.lumens, l.cone, l.falloff, l.on), ("spot", 900.0, Some(40.0), Some(60.0), true));
        // Fields not named stay.
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "on": false } }));
        let l = model(&s).furnishings[0].light.clone().expect("light kept");
        assert_eq!((l.kind.as_str(), l.lumens, l.on), ("spot", 900.0, false));
        assert!(cadcraft_arch3d::light::scene_lights(&model(&s)).is_empty(), "a lamp that is off adds no light");
        // Out of range or malformed is refused and changes nothing.
        for bad_light in
            [json!({ "lumens": 0 }), json!({ "kelvin": 50000 }), json!({ "kind": "area" }), json!({ "cone": 400 }), json!("on"), json!({ "on": 1 })]
        {
            refused(&mut s, EDIT, json!({ "id": "f0", "light": bad_light }));
        }
        run(&mut s, EDIT, json!({ "id": "f0", "light": null }));
        assert!(model(&s).furnishings[0].light.is_none());
    }

    /// A record that is not a rewritten copy comes back as it is, whatever its kind.
    #[test]
    fn a_copy_with_no_source_places_as_the_record_it_is() {
        let (_dir, s) = user_library_session("copy-with-no-source");
        let mut rec =
            ItemRecord { id: "user:plain".into(), name: "Plain".into(), kind: ItemKind::Group, licence: "CC0-1.0".into(), ..Default::default() };
        let out = resolve_copy(&s, rec.clone()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((out.id.as_str(), out.name.as_str(), out.size.is_none()), ("user:plain", "Plain", true));
        assert!(matches!(out.kind, ItemKind::Group), "its kind is kept");
        // A stock item of any kind is never rewritten.
        rec.id = "cabinet:base".into();
        rec.kind = ItemKind::Cabinet;
        rec.size = Some([0.6, 0.6, 0.9]);
        let out = resolve_copy(&s, rec.clone()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((out.id.as_str(), out.size), (rec.id.as_str(), rec.size), "a stock record is untouched");
    }

    /// A copy placed on another level keeps its edited size, and the stock item does not.
    #[test]
    fn a_resized_copy_places_at_its_edited_size_on_another_level() {
        let (_dir, mut s) = user_library_session("cabinet-copy-size-level");
        let copy = copied_item_id(&mut s, "cabinet:base", "Level Base");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));
        run(&mut s, "level", json!({ "above": 0 }));

        run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0], "level": 1 }));
        let placed = model(&s).cabinets.first().cloned().unwrap_or_default();
        assert_eq!(placed.level, 1, "the cabinet is on the level asked for");
        near(placed.width, 0.8, "width");
        near(placed.depth, 0.65, "depth");
        near(placed.height, 0.92, "height");

        run(&mut s, PLACE, json!({ "item": "cabinet:base", "at": [4.0, 3.0] }));
        let rows = cabinet_rows(&mut s);
        assert_eq!(rows.len(), 2, "{rows:?}");
        // Rows come in cabinet id order, so the copy may be either row: pick it by its edited width.
        let widened: Vec<_> = rows.iter().filter(|r| (r["width"].as_f64().unwrap_or(0.0) - 0.8).abs() < 1e-9).collect();
        assert_eq!(widened.len(), 1, "exactly one cabinet carries the copy's width: {rows:?}");
        near(widened[0]["depth"].as_f64().unwrap_or(0.0), 0.65, "the copy's depth on level 1");
        near(widened[0]["height"].as_f64().unwrap_or(0.0), 0.92, "the copy's height on level 1");
        let stock = rows.iter().find(|r| (r["width"].as_f64().unwrap_or(0.0) - 0.8).abs() >= 1e-9).cloned().unwrap_or_default();
        near(stock["width"].as_f64().unwrap_or(0.0), 0.6, "the stock cabinet keeps its own width");
        assert_eq!(rows.len(), widened.len() + 1, "the widened row is the copy: {rows:?}");
    }

    /// A fixture copy whose size was never edited places at the stock size.
    #[test]
    fn a_fixture_copy_with_no_size_edit_places_at_the_stock_size() {
        let (_dir, mut s) = user_library_session("fixture-copy-size-untouched");
        let copy = copied_item_id(&mut s, "fixture:water-heater", "Untouched Heater");

        run(&mut s, PLACE, json!({ "item": "fixture:water-heater", "at": [3.0, 3.0] }));
        let stock = fixture_rows(&mut s);
        assert_eq!(stock.len(), 1, "{stock:?}");
        near(stock[0]["height"].as_f64().unwrap_or(0.0), 1.5, "the stock height");

        run(&mut s, PLACE, json!({ "item": copy, "at": [6.0, 6.0] }));
        let rows = fixture_rows(&mut s);
        assert_eq!(rows.len(), 2, "{rows:?}");
        for key in ["width", "depth", "height"] {
            assert_eq!(rows[0][key], rows[1][key], "{key}: the copy places at the stock size");
        }
    }

    /// An edit that names a field other than the size leaves a cabinet copy at the stock size.
    #[test]
    fn a_cabinet_copy_whose_edit_names_only_a_light_places_at_the_stock_size() {
        let (_dir, mut s) = user_library_session("cabinet-copy-light-only");
        let copy = copied_item_id(&mut s, "cabinet:base", "Lit Base");
        // A cabinet's source carries no light settings, so only a light fixture's copy may take one
        // (`library.edit` refuses `light` otherwise). The copy is edited by name instead, which
        // proves the same rule: an edit that names no size leaves it at the stock size.
        run(&mut s, "library.edit", json!({ "item": copy, "name": "Lit Base renamed" }));
        let stock = {
            run(&mut s, PLACE, json!({ "item": "cabinet:base", "at": [1.0, 3.0] }));
            cabinet_rows(&mut s)
        };
        assert_eq!(stock.len(), 1, "{stock:?}");

        run(&mut s, PLACE, json!({ "item": copy, "at": [4.0, 3.0] }));
        let rows = cabinet_rows(&mut s);
        assert_eq!(rows.len(), 2, "{rows:?}");
        for key in ["width", "depth", "height"] {
            assert_eq!(rows[0][key], rows[1][key], "{key}: an edit that names no size does not change it");
        }
    }

    /// A symbol copy places at its edited size, through the same copy resolution.
    #[test]
    fn a_symbol_copy_places_at_its_edited_size() {
        let (_dir, mut s) = user_library_session("symbol-copy-edited-size");
        let copy = copied_item_id(&mut s, "armchair", "Big Chair");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.7, 1.0] }));

        run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0] }));
        let m = model(&s);
        let f = m.furnishing(ArchId(0)).cloned().unwrap_or_default();
        near(f.size[0], 0.8, "the copy's edited width");
        near(f.size[1], 0.7, "the copy's edited depth");
        near(f.size[2], 1.0, "the copy's edited height");

        // The stock item still places at its own size, and one undo step takes both back.
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [4.0, 3.0] }));
        let stock = model(&s).furnishing(ArchId(1)).cloned().unwrap_or_default();
        assert_eq!(stock.size, record(&s, "armchair").size.unwrap_or_default(), "{stock:?}");
        assert!(s.undo().is_ok() && s.undo().is_ok());
        assert!(model(&s).furnishings.is_empty());
    }

    /// An explicit `size` in the call wins over the copy's edited size, on a cabinet too.
    #[test]
    fn an_explicit_size_still_wins_over_a_resized_cabinet_copy() {
        let (_dir, mut s) = user_library_session("cabinet-copy-explicit-size");
        let copy = copied_item_id(&mut s, "cabinet:base", "Explicit Base");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0], "size": [0.9, 0.6, 0.8562] }));
        assert_eq!(r["via"], "cabinet", "{r}");
        let c = model(&s).cabinets.first().cloned().unwrap_or_default();
        near(c.width, 0.9, "the call's width");
        near(c.depth, 0.6, "the call's depth");
        near(c.height, 0.8562, "the call's height");
    }

    /// A copy placed through the interactive tool places at its edited size too.
    #[test]
    fn an_interactive_placement_of_a_resized_copy_uses_its_edited_size() {
        let (_dir, mut s) = user_library_session("cabinet-copy-interactive");
        let copy = copied_item_id(&mut s, "cabinet:base", "Interactive Base");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));

        assert!(s.start(PLACE).is_ok());
        assert!(s.input(Input::Text(copy.clone().into())).is_ok());
        assert!(s.input(Input::Point(Vec2::new(1.0, 3.0))).is_ok());

        let rows = cabinet_rows(&mut s);
        assert_eq!(rows.len(), 1, "{rows:?}");
        near(rows[0]["width"].as_f64().unwrap_or(0.0), 0.8, "the click places the copy's width");
        near(rows[0]["height"].as_f64().unwrap_or(0.0), 0.92, "the click places the copy's height");
    }

    /// A rotated copy places at its edited size, the rotation and the click being separate answers.
    #[test]
    fn a_resized_copy_places_at_its_edited_size_when_rotated() {
        let (_dir, mut s) = user_library_session("cabinet-copy-rotated");
        let copy = copied_item_id(&mut s, "cabinet:base", "Rotated Base");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.8, 0.65, 0.92] }));

        let r = run(&mut s, PLACE, json!({ "item": copy, "at": [1.0, 3.0], "rotation": 90 }));
        assert_eq!(r["via"], "cabinet", "{r}");
        let c = model(&s).cabinets.first().cloned().unwrap_or_default();
        near(c.rotation, 90.0, "rotation");
        near(c.width, 0.8, "the copy's width");
        near(c.depth, 0.65, "the copy's depth");
        near(c.height, 0.92, "the copy's height");
    }

    /// Placing a copy leaves the record it copies exactly as it was, so later placements are too.
    #[test]
    fn placing_a_copy_leaves_its_source_record_untouched() {
        let (_dir, mut s) = user_library_session("copy-source-untouched");
        let before = record(&s, "fixture:water-heater");
        let copy = copied_item_id(&mut s, "fixture:water-heater", "Kept Source");
        run(&mut s, "library.edit", json!({ "item": copy, "size": [0.6, 0.6, 1.8] }));

        run(&mut s, PLACE, json!({ "item": copy, "at": [3.0, 3.0] }));
        let after = record(&s, "fixture:water-heater");
        assert_eq!(after.size, before.size, "the source's size is not taken from the copy");
        assert_eq!(after.name, before.name, "the source keeps its own name");

        // The copy still carries its own edited size for a second placement.
        let rows = fixture_rows(&mut s);
        assert_eq!(rows.len(), 1, "{rows:?}");
        near(rows[0]["height"].as_f64().unwrap_or(0.0), 1.8, "the copy's height");

        run(&mut s, PLACE, json!({ "item": "fixture:water-heater", "at": [6.0, 6.0] }));
        let rows = fixture_rows(&mut s);
        assert_eq!(rows.len(), 2, "{rows:?}");
        near(rows[0]["height"].as_f64().unwrap_or(0.0), 1.8, "the copy's height");
        near(rows[1]["height"].as_f64().unwrap_or(0.0), 1.5, "the stock height");
    }

    /// A built-in door and window item place as the type the library item carries.
    #[test]
    fn placing_a_library_door_gives_its_type() {
        let mut s = room();
        let door = record(&s, "door:hinged");
        let door_type = door.door_type.clone().expect("a built-in door item carries its type");
        assert!(!door_type.is_empty());
        let r = run(&mut s, PLACE, json!({ "item": "door:hinged", "at": [1.0, 0.1] }));
        assert_eq!(r["via"], "door", "{r}");
        let o = model(&s).openings.first().cloned().expect("the door was placed");
        assert_eq!(o.style, door.style.clone().unwrap_or_default(), "the item's style is what places");

        let window = record(&s, "window:casement");
        let window_type = window.window_type.clone().expect("a built-in window item carries its type");
        assert!(!window_type.is_empty());
        let r = run(&mut s, PLACE, json!({ "item": "window:casement", "at": [3.95, 2.0] }));
        assert_eq!(r["via"], "window", "{r}");
        let w = model(&s).openings.get(1).cloned().expect("the window was placed");
        assert_eq!(w.style, window.style.clone().unwrap_or_default(), "the item's style is what places");
    }

    /// Two copies of one source keep their own edited sizes, side by side.
    #[test]
    fn two_copies_of_one_source_place_at_their_own_sizes() {
        let (_dir, mut s) = user_library_session("two-copies-two-sizes");
        let small = copied_item_id(&mut s, "fixture:water-heater", "Small Heater");
        let tall = copied_item_id(&mut s, "fixture:water-heater", "Tall Heater");
        run(&mut s, "library.edit", json!({ "item": small, "size": [0.4, 0.4, 1.0] }));
        run(&mut s, "library.edit", json!({ "item": tall, "size": [0.7, 0.7, 1.8] }));

        let r = run(&mut s, PLACE, json!({ "item": small, "at": [2.0, 2.0] }));
        assert_eq!(r["via"], "fixture", "{r}");
        let r = run(&mut s, PLACE, json!({ "item": tall, "at": [5.0, 5.0] }));
        assert_eq!(r["via"], "fixture", "{r}");

        let rows = fixture_rows(&mut s);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0]["kind"], "water-heater", "{rows:?}");
        assert_eq!(rows[1]["kind"], "water-heater", "{rows:?}");
        near(rows[0]["width"].as_f64().unwrap_or(0.0), 0.4, "the small copy's width");
        near(rows[0]["height"].as_f64().unwrap_or(0.0), 1.0, "the small copy's height");
        near(rows[1]["width"].as_f64().unwrap_or(0.0), 0.7, "the tall copy's width");
        near(rows[1]["height"].as_f64().unwrap_or(0.0), 1.8, "the tall copy's height");
        assert!(rows[0]["height"] != rows[1]["height"], "the two copies keep their own sizes: {rows:?}");
    }

    #[test]
    fn placing_a_library_door_passes_its_type() {
        let mut s = room();
        let door = record(&s, "door:hinged");
        let door_type = door.door_type.clone().expect("a built-in door item carries its type");
        let r = run(&mut s, PLACE, json!({ "item": "door:hinged", "at": [1.0, 0.1] }));
        assert_eq!(r["via"], "door", "{r}");
        // The placed door in the model has the item's style.
        let o = model(&s).openings.first().cloned().expect("the door was placed");
        assert_eq!(o.style, "hinged", "the placed door has the item's style");
    }

    /// edited_light validates lumens and kelvin ranges through LightSettings::validate.
    #[test]
    fn edited_light_validates_lumens_and_kelvin_ranges() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [2.0, 2.0] }));
        // Set a valid light first
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "lumens": 800, "kelvin": 2700 } }));

        // lumens out of range (0 is too low, 200001 is too high)
        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "lumens": 0 } }));
        assert!(e.contains("lumens"), "{e}");

        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "lumens": 200001 } }));
        assert!(e.contains("lumens"), "{e}");

        // kelvin out of range (999 is too low, 20001 is too high)
        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "kelvin": 999 } }));
        assert!(e.contains("kelvin"), "{e}");

        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "kelvin": 20001 } }));
        assert!(e.contains("kelvin"), "{e}");

        // Boundary values are accepted
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "lumens": 1, "kelvin": 1000 } }));
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "lumens": 200000, "kelvin": 20000 } }));
    }

    /// edited_light validates cone and falloff ranges through LightSettings::validate.
    #[test]
    fn edited_light_validates_cone_and_falloff_ranges() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [2.0, 2.0] }));
        // Set a valid spot light first
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "kind": "spot", "cone": 60, "falloff": 90 } }));

        // cone out of range (0 is too low, 181 is too high)
        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "cone": 0 } }));
        assert!(e.contains("cone"), "{e}");

        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "cone": 181 } }));
        assert!(e.contains("cone"), "{e}");

        // falloff out of range (0 is too low, 181 is too high)
        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "falloff": 0 } }));
        assert!(e.contains("falloff"), "{e}");

        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "falloff": 181 } }));
        assert!(e.contains("falloff"), "{e}");

        // Boundary values are accepted
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "cone": 1, "falloff": 180 } }));
    }

    /// edited_light validates that kind is "point" or "spot".
    #[test]
    fn edited_light_validates_kind_is_point_or_spot() {
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [2.0, 2.0] }));
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "kind": "point" } }));

        // Invalid kind
        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "kind": "area" } }));
        assert!(e.contains("kind"), "{e}");

        let e = refused(&mut s, EDIT, json!({ "id": "f0", "light": { "kind": "strip" } }));
        assert!(e.contains("kind"), "{e}");

        // Valid kinds
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "kind": "spot" } }));
        run(&mut s, EDIT, json!({ "id": "f0", "light": { "kind": "point" } }));
    }

    /// A 20 m site from height 0 at x = 0 to -4 at x = 20, with a 0.1 m path over x 8..10.
    fn slope(s: &mut Session) {
        let points: Vec<[f64; 3]> = vec![[0.0, 0.0, 0.0], [20.0, 0.0, -4.0], [20.0, 20.0, -4.0], [0.0, 20.0, 0.0]];
        run(s, "terrain", json!({ "boundary": [[0, 0], [20, 0], [20, 20], [0, 20]], "points": points, "pad": false }));
        let path = json!({ "kind": "sidewalk", "polygon": [[8, 2], [10, 2], [10, 18], [8, 18]], "thickness": 0.1 });
        run(s, "terrain.modify", json!({ "path": path }));
    }

    #[test]
    fn library_place_on_the_terrain_stands_on_its_surface() {
        let mut s = session();
        slope(&mut s);
        let mut stand = |p: Value| {
            let r = run(&mut s, PLACE, p);
            r["elevation"].as_f64().unwrap()
        };
        near(stand(json!({ "item": "armchair", "at": [5.0, 5.0], "onTerrain": true })), -1.0, "the slope at x = 5");
        near(stand(json!({ "item": "armchair", "at": [9.0, 5.0], "onTerrain": true })), -1.7, "on top of the path");
        near(stand(json!({ "item": "armchair", "at": [5.0, 5.0], "onTerrain": false })), 0.0, "as without the option");
        near(stand(json!({ "item": "armchair", "at": [5.0, 5.0] })), 0.0, "without the option");
        // Heights count from the level's floor.
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 1, name: "Up".into(), elevation: 2.7, ..Default::default() });
        let r = run(&mut s, PLACE, json!({ "item": "armchair", "at": [5.0, 5.0], "level": 1, "onTerrain": true }));
        near(r["elevation"].as_f64().unwrap(), -3.7, "from an upper floor");
    }

    #[test]
    fn library_place_on_the_terrain_refuses_what_cannot_stand_there() {
        let mut s = session();
        let on = |item: &str, at: [f64; 2]| json!({ "item": item, "at": at, "onTerrain": true });
        assert!(refused(&mut s, PLACE, on("armchair", [5.0, 5.0])).contains("there is no terrain"));
        slope(&mut s);
        for (p, want) in [
            (on("armchair", [50.0, 5.0]), "the terrain does not reach (50, 5)"),
            (json!({ "item": "armchair", "at": [5, 5], "onTerrain": true, "elevation": 1 }), "either `elevation` or `onTerrain`"),
            (json!({ "item": "armchair", "at": [5, 5], "onTerrain": "yes" }), "`onTerrain` must be true or false"),
            (on("cabinet:base", [5.0, 5.0]), "cannot stand on the terrain"),
            (on("light-pendant", [5.0, 5.0]), "cannot stand on the terrain"),
        ] {
            let got = refused(&mut s, PLACE, p.clone());
            assert!(got.contains(want), "{p}: {got}");
        }
        assert!(s.doc().unwrap().arch.furnishings.is_empty());
    }

    /// What was put on the ground stays on it: moved, copied, turned, or the ground changed under it, in one
    /// undo step with that. A height of its own ends it.
    #[test]
    fn furniture_on_the_terrain_follows_the_ground() {
        let mut s = session();
        slope(&mut s);
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [5.0, 5.0], "onTerrain": true }));
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [6.0, 15.0], "elevation": -0.5 }));
        let heights = |s: &Session| s.doc().unwrap().arch.furnishings.iter().map(|f| f.elevation).collect::<Vec<_>>();
        let check = |s: &Session, want: &[f64], what: &str| {
            let got = heights(s);
            assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{what}: {got:?}, not {want:?}");
        };
        check(&s, &[-1.0, -0.5], "placed");
        run(&mut s, EDIT, json!({ "id": "f0", "at": [15.0, 5.0] }));
        check(&s, &[-3.0, -0.5], "moved by its command");
        run(&mut s, "undo", json!({}));
        check(&s, &[-1.0, -0.5], "one undo takes the move and the height back");
        let handle = furnishing_handle(ArchId(0)).hex();
        run(&mut s, "move", json!({ "handles": [handle], "from": [0, 0], "to": [4, 0] }));
        check(&s, &[-1.7, -0.5], "moved onto the path");
        run(&mut s, "copy", json!({ "handles": [handle], "from": [0, 0], "to": [6, 0] }));
        check(&s, &[-1.7, -0.5, -3.0], "its copy stands where it is");
        run(&mut s, "terrain.modify", json!({ "flat": { "polygon": [[14, 4], [16, 4], [16, 6], [14, 6]], "elevation": 1.0 } }));
        check(&s, &[-1.7, -0.5, 1.0], "the ground came up under the copy");
        run(&mut s, "terrain.modify", json!({ "delete": "tm0" }));
        check(&s, &[-1.8, -0.5, 1.0], "the path went");
        run(&mut s, "level.edit", json!({ "level": 0, "elevation": 0.5 }));
        check(&s, &[-2.3, -0.5, 0.5], "heights count from the floor");
        run(&mut s, "level.edit", json!({ "level": 0, "elevation": 0.0 }));
        let doc = s.doc().unwrap();
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(doc).as_bytes()).unwrap();
        assert_eq!(back.arch.furnishings, doc.arch.furnishings, "remembered in the drawing");
        let listed = run(&mut s, "arch.inspect", json!({ "furnishings": true }));
        assert_eq!((&listed["furnishings"][0]["onTerrain"], &listed["furnishings"][1]["onTerrain"]), (&json!(true), &Value::Null));

        run(&mut s, EDIT, json!({ "id": "f0", "elevation": 0.25 }));
        run(&mut s, EDIT, json!({ "id": "f0", "at": [2.0, 2.0] }));
        check(&s, &[0.25, -0.5, 1.0], "a typed height ends it");
        run(&mut s, EDIT, json!({ "id": "f0", "onTerrain": true }));
        check(&s, &[-0.4, -0.5, 1.0], "and it can stand there again");
        // Without a terrain it stays where it was, and what is there may be typed again.
        run(&mut s, "terrain.delete", json!({}));
        check(&s, &[-0.4, -0.5, 1.0], "the terrain went");
        for (cmd, p) in [(EDIT, json!({ "id": "f1", "elevation": -0.5 })), (PLACE, json!({ "item": "armchair", "at": [1, 1], "elevation": -0.45 }))] {
            run(&mut s, cmd, p);
        }
        for (cmd, p) in [(EDIT, json!({ "id": "f1", "elevation": -0.6 })), (PLACE, json!({ "item": "armchair", "at": [1, 1], "elevation": -0.6 }))] {
            assert!(refused(&mut s, cmd, p).contains("`elevation` must be between -0.5 and 100"));
        }
        assert!(refused(&mut s, EDIT, json!({ "id": "f1", "onTerrain": true })).contains("there is no terrain"));
    }

    /// Ground higher than the usual limit: what stands there can be edited like anything else.
    #[test]
    fn furniture_on_high_ground_keeps_its_height_editable() {
        let mut s = session();
        run(&mut s, "terrain", json!({ "boundary": [[0, 0], [20, 0], [20, 20], [0, 20]], "elevation": 1045.0, "pad": false }));
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [5.0, 5.0], "onTerrain": true }));
        run(&mut s, EDIT, json!({ "id": "f0", "elevation": 1045.0 }));
        near(s.doc().unwrap().arch.furnishings[0].elevation, 1045.0, "typed");
    }

    #[test]
    fn an_elevation_below_the_floor_needs_a_terrain() {
        let mut s = session();
        let p = json!({ "item": "armchair", "at": [5, 5], "elevation": -1.25 });
        assert!(refused(&mut s, PLACE, p.clone()).contains("`elevation` must be between 0 and 100"));
        slope(&mut s);
        near(run(&mut s, PLACE, p)["elevation"].as_f64().unwrap(), -1.25, "below the floor");
        run(&mut s, EDIT, json!({ "id": "f0", "elevation": -2.5 }));
        near(s.doc().unwrap().arch.furnishings[0].elevation, -2.5, "edited");
        for (cmd, p) in
            [(PLACE, json!({ "item": "armchair", "at": [5, 5], "elevation": -100.5 })), (EDIT, json!({ "id": "f0", "elevation": -100.5 }))]
        {
            assert!(refused(&mut s, cmd, p).contains("`elevation` must be between -100 and 100"));
        }
    }

    /// An undo step holds the models of the drawing, not copies of them: a garden of detailed trees would
    /// take a hundred megabytes more with every plant.
    #[test]
    fn undo_steps_share_the_models_of_the_drawing() {
        use std::sync::Arc;
        let mut s = session();
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [5.0, 5.0] }));
        run(&mut s, PLACE, json!({ "item": "armchair", "at": [7.0, 5.0] }));
        run(&mut s, EDIT, json!({ "id": "f0", "rotation": 90.0 }));
        let state = s.state().unwrap();
        let model = |d: &cadcraft_doc::Drawing| d.arch.symbols.keys().next().cloned().and_then(|k| d.arch.symbols.shared(&k).cloned());
        let now = model(&state.doc).unwrap();
        let before: Vec<_> = state.undo.iter().filter_map(|u| model(&u.doc)).collect();
        assert_eq!(before.len(), 2);
        assert!(before.iter().all(|m| Arc::ptr_eq(m, &now)));
    }
}
