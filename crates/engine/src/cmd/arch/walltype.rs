//! `walltype`, `walltype.edit`, `walltype.delete`, `walltype.list`, `walltype.use`: the drawing's own wall types, layer by
//! layer from outside to inside. A type made or changed here rules its walls: they are as thick as its layers together, and
//! they follow it in the same undo step.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{
    ArchId, ArchModel, BelowPart, CONCRETE_WALL_TYPE, DimensionTo, LayerFunction, LumberSize, MAX_WALL_TYPES, RefSide, Side, WallLayer, WallType, is_builtin_wall_type,
    is_glass_type, wall_label,
};
use serde_json::{Map, Value, json};

use super::wall_edit::{change_walls, follow_types};
use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

const NEW: &str = "walltype";
const EDIT: &str = "walltype.edit";
const DELETE: &str = "walltype.delete";
const LIST: &str = "walltype.list";
const USE: &str = "walltype.use";

/// The most walls a refusal names.
const NAMED: usize = 12;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(NEW, "New Wall Type", run_new).menu(&["Architecture", "Walls", "New Wall Type"]),
        CommandSpec::new(EDIT, "Edit Wall Type", run_edit).menu(&["Architecture", "Walls", "Edit Wall Type"]),
        CommandSpec::new(DELETE, "Delete Wall Type", run_delete).menu(&["Architecture", "Walls", "Delete Wall Type"]),
        CommandSpec::new(LIST, "List Wall Types", run_list).menu(&["Architecture", "Walls", "List Wall Types"]),
        CommandSpec::new(USE, "Draw With Wall Type", run_use).menu(&["Architecture", "Walls", "Draw With Wall Type"]),
    ]
}

/// The name `key` of the call.
fn name_of(cmd: &str, p: &Value, key: &str) -> Result<String> {
    let name = p.get(key).and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
    name.map(str::to_string).ok_or_else(|| bad(cmd, format!("`{key}` is required: the name of a wall type")))
}

/// Whether the program itself has a type of this name.
fn own(name: &str) -> bool {
    is_builtin_wall_type(name.trim()) || name.trim().eq_ignore_ascii_case(CONCRETE_WALL_TYPE)
}

/// Layer `n` of the call, counted from 1.
fn layer_of(cmd: &str, n: usize, v: &Value) -> Result<WallLayer> {
    let o = v.as_object().ok_or_else(|| bad(cmd, format!("`layers`: layer {n} must be an object with material, thickness and function")))?;
    let given = |key: &str| o.get(key).filter(|v| !v.is_null());
    let text = |key: &str| match given(key) {
        None => Ok(None),
        Some(v) => v.as_str().map(|t| Some(t.trim().to_string())).ok_or_else(|| bad(cmd, format!("layer {n}: `{key}` must be text"))),
    };
    let number = |key: &str| match given(key) {
        None => Ok(None),
        Some(v) => v.as_f64().map(Some).ok_or_else(|| bad(cmd, format!("layer {n}: `{key}` must be a number"))),
    };
    let functions = || LayerFunction::ALL.map(LayerFunction::key).join(", ");
    let function = text("function")?.ok_or_else(|| bad(cmd, format!("layer {n}: `function` is required: {}", functions())))?;
    Ok(WallLayer {
        name: text("name")?.unwrap_or_default(),
        thickness: number("thickness")?.ok_or_else(|| bad(cmd, format!("layer {n}: `thickness` is required, in metres")))?,
        material: text("material")?.ok_or_else(|| bad(cmd, format!("layer {n}: `material` is required")))?,
        function: Some(LayerFunction::from_key(&function).ok_or_else(|| bad(cmd, format!("layer {n}: unknown function `{function}`: {}", functions())))?),
        fill: text("fill")?,
        line: number("line")?,
        r_value: number("rValue")?,
    })
}

/// What the call says about `t`; what it leaves out stays. `Ok(false)`: it says nothing.
fn read(cmd: &str, p: &Value, t: &mut WallType) -> Result<bool> {
    let mut said = false;
    let mut given = |key: &str| {
        let v = p.get(key);
        said |= v.is_some();
        v
    };
    if let Some(v) = given("layers") {
        let list = v.as_array().ok_or_else(|| bad(cmd, "`layers` must be a list of layers from outside to inside"))?;
        t.layers = list.iter().enumerate().map(|(i, v)| layer_of(cmd, i + 1, v)).collect::<Result<_>>()?;
        // A main layer said before that is not there any more is not said any more.
        t.main_layer = t.main_layer.filter(|m| usize::try_from(*m).is_ok_and(|m| m <= t.layers.len()));
    }
    match given("mainLayer") {
        None => {}
        Some(Value::Null) => t.main_layer = None,
        Some(v) => {
            let n = v.as_u64().and_then(|n| u32::try_from(n).ok());
            t.main_layer = Some(n.ok_or_else(|| bad(cmd, "`mainLayer` must be the number of one layer, counted from 1 from outside"))?);
        }
    }
    if let Some(v) = given("dimensionTo") {
        let known = || DimensionTo::ALL.map(DimensionTo::key).join(", ");
        t.dimension_to = v.as_str().and_then(DimensionTo::from_key).ok_or_else(|| bad(cmd, format!("`dimensionTo` must be one of {}", known())))?;
    }
    if let Some(v) = given("reference") {
        t.reference = v.as_str().and_then(RefSide::from_key).ok_or_else(|| bad(cmd, "`reference` must be outside, inside or center"))?;
    }
    match given("studSize") {
        None => {}
        Some(Value::Null) => t.stud = None,
        Some(v) => {
            let text = v.as_str().ok_or_else(|| bad(cmd, "`studSize` must be a size such as \"2x6\" or \"38x140\""))?;
            t.stud = Some(LumberSize::parse(text).map_err(|e| bad(cmd, format!("`studSize`: {e}")))?);
        }
    }
    match given("studSpacing") {
        None => {}
        Some(Value::Null) => t.stud_spacing = None,
        Some(v) => t.stud_spacing = Some(v.as_f64().ok_or_else(|| bad(cmd, "`studSpacing` must be a number of metres"))?),
    }
    match given("below") {
        None => {}
        Some(Value::Null) => t.below = None,
        Some(v) => {
            let wall_type = v.get("type").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
            let height = v.get("height").and_then(Value::as_f64);
            let (Some(name), Some(height)) = (wall_type, height) else {
                return Err(bad(cmd, "`below` must be {type, height}: the wall type under this one, and up to which height in metres"));
            };
            t.below = Some(BelowPart { wall_type: name.to_string(), height });
        }
    }
    Ok(said)
}

/// `t` as it can go into `m`: checked, with the name of the type below it as that type has it.
fn checked(cmd: &str, m: &ArchModel, mut t: WallType) -> Result<WallType> {
    m.check_type(&t).map_err(|e| bad(cmd, e))?;
    if let Some(below) = &mut t.below
        && let Some(b) = m.wall_type(below.wall_type.trim())
    {
        below.wall_type = b.name.clone();
    }
    t.rules = true;
    Ok(t)
}

fn run_new(s: &mut Session, p: &Value) -> Result<Value> {
    let name = name_of(NEW, p, "name")?;
    let m = &s.doc()?.arch;
    if own(&name) {
        return Err(bad(NEW, format!("`{name}` is a type the program has itself; `walltype.edit` changes it, or take another name")));
    }
    if let Some(t) = m.wall_type(&name) {
        return Err(bad(NEW, format!("there is a wall type `{}` already", t.name)));
    }
    if m.types.len() >= MAX_WALL_TYPES {
        return Err(bad(NEW, format!("the drawing has {MAX_WALL_TYPES} wall types: no more fit")));
    }
    if p.get("layers").is_none_or(Value::is_null) {
        return Err(bad(NEW, "`layers` is required: a list from outside to inside, each with material, thickness and function"));
    }
    let mut t = WallType { name: name.clone(), reference: RefSide::Right, ..WallType::default() };
    read(NEW, p, &mut t)?;
    let t = checked(NEW, m, t)?;
    let d = s.doc_mut()?;
    d.arch.types.push(t);
    d.touch_arch();
    let m = &s.doc()?.arch;
    Ok(json!({ "type": m.wall_type(&name).map(|t| type_row(m, t)) }))
}

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let asked = name_of(EDIT, p, "name")?;
    let before = s.doc()?.arch.clone();
    let Some(was) = before.wall_type(&asked) else {
        let why = if own(&asked) { "has no layers to change; make a type of your own" } else { "is not a wall type of this drawing" };
        return Err(bad(EDIT, format!("`{asked}` {why}")));
    };
    let old = was.name.clone();
    if is_glass_type(&old) {
        return Err(bad(EDIT, "`Glass` is one pane and has no layers to change; make a type of your own"));
    }
    if old.eq_ignore_ascii_case(CONCRETE_WALL_TYPE) {
        return Err(bad(EDIT, format!("`{old}` is the foundation's own; make a type of your own")));
    }
    let mut t = was.clone();
    let mut said = read(EDIT, p, &mut t)?;
    if p.get("newName").is_some_and(|v| !v.is_null()) {
        let name = name_of(EDIT, p, "newName")?;
        if own(&old) {
            return Err(bad(EDIT, format!("`{old}` is a type the program has itself and keeps its name")));
        }
        if own(&name) || before.wall_type(&name).is_some_and(|o| o.name != old) {
            return Err(bad(EDIT, format!("there is a wall type `{name}` already")));
        }
        t.name = name;
        said = true;
    }
    if !said {
        return Err(bad(EDIT, "give what to change: layers, mainLayer, dimensionTo, reference, studSize, studSpacing, below or newName"));
    }
    let name = t.name.clone();
    let mut base = before.clone();
    // Under its new name it must not be below itself either.
    rename(&mut base, &old, &name);
    if let Some(below) = t.below.as_mut().filter(|b| b.wall_type.eq_ignore_ascii_case(&old)) {
        below.wall_type = name.clone();
    }
    let t = checked(EDIT, &base, t)?;
    for over in base.types_over(&name) {
        if t.total() + 1e-9 < over.total() {
            let says = format!("`{name}` is below `{}`, {:.3} m thick: it must be at least that thick", over.name, over.total());
            return Err(bad(EDIT, says));
        }
    }
    if let Some(slot) = base.types.iter_mut().find(|x| x.name == name) {
        *slot = t;
    }
    let ids: Vec<ArchId> = base.walls_of_type(&name).iter().map(|w| w.id).collect();
    let grown = change_walls(s, None, |m| {
        *m = base;
        follow_types(EDIT, m, &before, &ids)
    })?;
    let m = &s.doc()?.arch;
    let rows = ids.iter().filter_map(|id| Some((before.wall(*id)?, m.wall(*id)?))).filter(|(a, b)| (a.thickness - b.thickness).abs() > 1e-9);
    let rows: Vec<Value> = rows.map(|(a, b)| json!({ "id": wall_label(b.id), "was": a.thickness, "thickness": b.thickness })).collect();
    Ok(json!({
        "type": m.wall_type(&name).map(|t| type_row(m, t)),
        "walls": rows,
        "grownBothWays": grown.into_iter().map(wall_label).collect::<Vec<_>>(),
    }))
}

/// Call the type `old` `new` wherever it is named.
fn rename(m: &mut ArchModel, old: &str, new: &str) {
    if old == new {
        return;
    }
    let is = |n: &str| n.trim().eq_ignore_ascii_case(old);
    for w in &mut m.walls {
        if is(&w.wall_type) {
            w.wall_type = new.to_string();
        }
        if let Some(s) = w.split.as_mut().filter(|s| is(&s.upper)) {
            s.upper = new.to_string();
        }
    }
    for t in &mut m.types {
        if is(&t.name) {
            t.name = new.to_string();
        }
        if let Some(b) = t.below.as_mut().filter(|b| is(&b.wall_type)) {
            b.wall_type = new.to_string();
        }
    }
    if m.defaults.get("wall").and_then(|d| d.get("type")).and_then(Value::as_str).is_some_and(is) {
        m.defaults.insert("wall".into(), json!({ "type": new }));
    }
}

fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let asked = name_of(DELETE, p, "name")?;
    let m = &s.doc()?.arch;
    if own(&asked) {
        return Err(bad(DELETE, format!("`{asked}` is a type the program has itself and stays")));
    }
    let name = m.wall_type(&asked).map(|t| t.name.clone()).ok_or_else(|| bad(DELETE, format!("`{asked}` is not a wall type of this drawing")))?;
    // Walls that have it only through a type over it are that type's: it says so below.
    let is = |n: &str| n.trim().eq_ignore_ascii_case(&name);
    let users: Vec<String> =
        m.walls.iter().filter(|w| is(&w.wall_type) || w.split.as_ref().is_some_and(|s| is(&s.upper))).map(|w| wall_label(w.id)).collect();
    if !users.is_empty() {
        let more = users.len().saturating_sub(NAMED);
        let list = users.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
        let list = if more > 0 { format!("{list} and {more} more") } else { list };
        return Err(bad(DELETE, format!("`{name}` is the type of {list}: give them another type first")));
    }
    if let Some(over) = m.types_over(&name).first() {
        return Err(bad(DELETE, format!("`{name}` is below `{}`: take it off there first", over.name)));
    }
    let d = s.doc_mut()?;
    d.arch.types.retain(|t| !is(&t.name));
    if d.arch.defaults.get("wall").and_then(|d| d.get("type")).and_then(Value::as_str).is_some_and(is) {
        d.arch.defaults.remove("wall");
    }
    d.touch_arch();
    Ok(json!({ "deleted": name }))
}

fn run_list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "types": type_rows(&s.doc()?.arch) }))
}

/// Which type the Wall tool draws from now on: `null` ends it.
fn run_use(s: &mut Session, p: &Value) -> Result<Value> {
    let name = match p.get("name") {
        Some(Value::Null) => None,
        _ => {
            let asked = name_of(USE, p, "name")?;
            let m = &s.doc()?.arch;
            let t = m.wall_type(&asked).filter(|t| !is_glass_type(&t.name));
            Some(t.map(|t| t.name.clone()).ok_or_else(|| bad(USE, format!("`{asked}` is not a wall type of this drawing one can draw with")))?)
        }
    };
    let d = s.doc_mut()?;
    match &name {
        Some(n) => d.arch.defaults.insert("wall".into(), json!({ "type": n })),
        None => d.arch.defaults.remove("wall"),
    };
    d.touch_arch();
    Ok(json!({ "type": name }))
}

/// The type the Wall tool draws, when one was named that is still there.
pub(crate) fn drawn_type(m: &ArchModel) -> Option<String> {
    let name = m.defaults.get("wall")?.get("type")?.as_str()?;
    m.wall_type(name).map(|t| t.name.clone())
}

pub(crate) fn type_rows(m: &ArchModel) -> Vec<Value> {
    m.types.iter().map(|t| type_row(m, t)).collect()
}

/// One type as the commands show it.
fn type_row(m: &ArchModel, t: &WallType) -> Value {
    let layers = t.layers.iter().enumerate().map(|(i, l)| {
        json!({
            "layer": i + 1, "name": l.name, "material": l.material, "thickness": l.thickness, "function": l.role().key(),
            "fill": l.filling(), "line": l.line, "rValue": l.r_value,
        })
    });
    json!({
        "name": t.name,
        "builtIn": own(&t.name),
        "rules": t.rules,
        "thickness": t.total(),
        "mainLayer": t.main().map(|i| i + 1),
        "dimensionTo": t.dimension_to.key(),
        "reference": t.reference.key(),
        "layers": layers.collect::<Vec<_>>(),
        "rValue": t.r_total(),
        "studSize": t.stud.as_ref().map(ToString::to_string),
        "studSpacing": t.stud_spacing,
        "below": t.below.as_ref().map(|b| json!({ "type": b.wall_type, "height": b.height })),
        "walls": m.walls_of_type(&t.name).iter().map(|w| wall_label(w.id)).collect::<Vec<_>>(),
    })
}

/// Add `wallTypes` and `wallLayers` to an `arch.inspect` reply that asks for them.
pub(crate) fn inspect_types(m: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    let flag = |key: &str| p.get(key).and_then(Value::as_bool).unwrap_or(false);
    if flag("wallTypes") {
        out.insert("wallTypes".into(), Value::Array(type_rows(m)));
    }
    if flag("wallLayers") {
        out.insert("wallLayers".into(), Value::Array(layer_rows(m)));
    }
}

fn layer_rows(m: &ArchModel) -> Vec<Value> {
    let pts = |line: Vec<cadcraft_geom::Vec2>| line.into_iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>();
    let rows = cadcraft_arch::wall_layers::wall_layers(m, false).into_iter().map(|w| {
        let areas = cadcraft_arch::wall_layers::net_areas(m, &w);
        let layers = w.ty.layers.iter().enumerate().map(|(i, l)| {
            json!({
                "layer": i + 1, "material": l.material, "function": l.role().key(), "thickness": l.thickness,
                "netArea": areas.get(i), "polygons": w.rings(i).into_iter().map(pts).collect::<Vec<_>>(),
            })
        });
        let boundaries = w.offsets.iter().enumerate().map(|(k, n)| {
            json!({ "boundary": k, "offset": n, "lines": w.boundary_lines(k).into_iter().map(pts).collect::<Vec<_>>() })
        });
        json!({
            "wall": wall_label(w.wall), "type": w.ty.name, "part": w.part.key(),
            "layers": layers.collect::<Vec<_>>(), "boundaries": boundaries.collect::<Vec<_>>(),
        })
    });
    rows.collect()
}

/// How far each wall of `after` goes to its left so that the face its type names stays where it was in `before`.
pub(super) fn shifts(before: &ArchModel, after: &ArchModel, ids: &[ArchId]) -> BTreeMap<ArchId, f64> {
    let of = |id: &ArchId| {
        let (was, now) = (before.wall(*id)?, after.wall(*id)?);
        let by = match after.wall_ruler(now)?.reference {
            RefSide::Right => (now.thickness - was.thickness) / 2.0,
            RefSide::Left => (was.thickness - now.thickness) / 2.0,
            RefSide::Centre => 0.0,
        };
        // Inwards is to the left where outside is right.
        let by = if cadcraft_arch::outer_side::outer_side(before, was) == Side::Right { by } else { -by };
        Some((*id, by))
    };
    ids.iter().filter_map(of).collect()
}
