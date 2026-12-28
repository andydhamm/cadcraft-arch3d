//! `wall.trim`, `opening.trim`, `room.wainscot` and `room.beams`: the boards on walls, round
//! openings and under ceilings, set on several objects at once, and their `arch.inspect` rows.

use super::paint::with_materials;
use cadcraft_arch::boards::Board;
use cadcraft_arch::frame::HouseFrame;
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{
    ArchId, ArchModel, CeilingBeamLayout, CeilingBeams, Opening, OpeningKind, OpeningSides, OpeningTop, OpeningTrim, Room, Side, Wainscot,
    WainscotStyle, Wall, WallBase, WallTrim, opening_label, room_label, wall_label,
};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use super::framing::{material_key, number};
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// The faces of `wall` that `key` of `p` names: `left` and `right` as the wall runs, `outside` and `inside` as its
/// building has them. A wall of no building has its outside on its right.
pub(super) fn sides_of(cmd: &str, p: &Value, key: &str, model: &ArchModel, wall: Option<&Wall>) -> Result<Option<OpeningSides>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let out = || wall.and_then(|w| cadcraft_arch::wall_trim::outside(model, w)).unwrap_or(Side::Right);
    let face = |side: Side| OpeningSides { left: side == Side::Left, right: side == Side::Right, ..OpeningSides::NONE };
    let word = v.as_str().map(|w| w.trim().to_ascii_lowercase()).unwrap_or_default();
    let sides = match word.as_str() {
        "outside" => Some(face(out())),
        "inside" => Some(face(if out() == Side::Left { Side::Right } else { Side::Left })),
        w => OpeningSides::parse(w),
    };
    sides.map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be outside, inside, left, right, both or none")))
}

/// The objects a command works on: the ids under `key`, the one under `id` where `key` is `ids`, or every one that fits.
pub(super) fn targets(
    cmd: &str,
    p: &Value,
    key: &str,
    prefix: char,
    all: impl Fn() -> Vec<ArchId>,
    known: impl Fn(ArchId) -> bool,
) -> Result<(Vec<ArchId>, bool)> {
    let named = |k: &str| p.get(k).filter(|v| !v.is_null());
    let one = if key == "ids" { named("id") } else { None };
    if one.is_some() && named(key).is_some() {
        return Err(bad(cmd, "give `id` or `ids`, not both"));
    }
    let given = named(key).or(one);
    let list: Vec<&Value> = match given {
        None => return Ok((all(), false)),
        Some(Value::String(s)) if s.trim().eq_ignore_ascii_case("all") => return Ok((all(), false)),
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) => vec![v],
    };
    let mut out = Vec::new();
    for v in list {
        let id = v.as_str().and_then(|s| {
            let t = s.trim();
            t.strip_prefix([prefix, prefix.to_ascii_uppercase()]).unwrap_or(t).parse::<u32>().ok().map(ArchId)
        });
        let id = id.filter(|id| known(*id)).ok_or_else(|| bad(cmd, format!("unknown {key} {v}")))?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok((out, true))
}

pub(super) fn set(cmd: &str, p: &Value, key: &str, slot: &mut f64) -> Result<()> {
    *slot = number(cmd, p, key)?.unwrap_or(*slot);
    Ok(())
}

pub(super) fn set_material(cmd: &str, p: &Value, key: &str, slot: &mut Option<String>) -> Result<()> {
    if let Some(m) = material_key(cmd, p, key)? {
        *slot = m;
    }
    Ok(())
}

/// The `style` given, in lower case; an error when it is not one of `words`.
pub(super) fn style(cmd: &str, p: &Value, words: &[&str]) -> Result<Option<String>> {
    match p.get("style").filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => match v.as_str().and_then(|s| words.iter().find(|w| w.eq_ignore_ascii_case(s.trim()))) {
            Some(w) => Ok(Some(w.to_ascii_lowercase())),
            None => Err(bad(cmd, format!("`style` must be one of {}", words.join(", ")))),
        },
    }
}

/// Whether `p` names nothing but its targets: then the command has nothing to set.
fn names_only(p: &Value, key: &str) -> bool {
    p.as_object().is_none_or(|m| m.keys().all(|k| k == key || k == "id"))
}

const WALL_STYLES: [&str; 5] = ["none", "simple", "craftsman", "belted", "slabEdge"];

fn wall_style(name: &str) -> Option<WallTrim> {
    let base = WallBase { material: Some("finish:brick".into()), cap_material: Some("finish:concrete".into()), ..Default::default() };
    match name {
        "simple" => Some(WallTrim { corner: 0.1, frieze: 0.15, ..Default::default() }),
        "craftsman" => Some(WallTrim { corner: 0.14, frieze: 0.24, water_table: 0.14, base: Some(base), ..Default::default() }),
        "belted" => Some(WallTrim { corner: 0.12, frieze: 0.2, water_table: 0.2, belt: 0.14, belt_at: 1.2, ..Default::default() }),
        // The edge of a concrete floor slab along the top of the wall.
        "slabedge" => {
            let concrete = Some("finish:concrete".to_string());
            Some(WallTrim { belt: 0.3, belt_at_top: true, belt_projection: 0.2, belt_material: concrete, ..Default::default() })
        }
        _ => None,
    }
}

/// `trim` with the params applied; `None` leaves the wall bare.
fn wall_params(cmd: &str, p: &Value, trim: Option<WallTrim>) -> Result<Option<WallTrim>> {
    let named = style(cmd, p, &WALL_STYLES)?;
    if named.as_deref() == Some("none") {
        return Ok(None);
    }
    let mut t = match named.as_deref() {
        Some(name) => wall_style(name),
        None if names_only(p, "ids") => wall_style("craftsman"),
        None => trim,
    }
    .unwrap_or_default();
    set(cmd, p, "thickness", &mut t.thickness)?;
    set(cmd, p, "cornerWidth", &mut t.corner)?;
    set(cmd, p, "friezeHeight", &mut t.frieze)?;
    set(cmd, p, "waterTableHeight", &mut t.water_table)?;
    set(cmd, p, "beltHeight", &mut t.belt)?;
    if p.get("beltAt").and_then(Value::as_str).is_some_and(|w| w.trim().eq_ignore_ascii_case("top")) {
        (t.belt_at, t.belt_at_top) = (0.0, true);
    } else if let Some(at) = number(cmd, p, "beltAt")? {
        (t.belt_at, t.belt_at_top) = (at, false);
    }
    set(cmd, p, "beltProjection", &mut t.belt_projection)?;
    set_material(cmd, p, "beltMaterial", &mut t.belt_material)?;
    set_material(cmd, p, "material", &mut t.material)?;
    const BASE: [&str; 6] = ["baseHeight", "baseThickness", "baseCapThickness", "capOverhang", "baseMaterial", "capMaterial"];
    if number(cmd, p, "baseHeight")? == Some(0.0) {
        t.base = None;
    } else if t.base.is_some() || BASE.iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null())) {
        let b = t.base.get_or_insert_with(WallBase::default);
        set(cmd, p, "baseHeight", &mut b.height)?;
        set(cmd, p, "baseThickness", &mut b.thickness)?;
        set(cmd, p, "baseCapThickness", &mut b.cap)?;
        set(cmd, p, "capOverhang", &mut b.cap_overhang)?;
        set_material(cmd, p, "baseMaterial", &mut b.material)?;
        set_material(cmd, p, "capMaterial", &mut b.cap_material)?;
    }
    t.check().map_err(|e| bad(cmd, e))?;
    Ok((!t.is_empty()).then_some(t))
}

/// Refuse boards that lie over the wall's top or over one another.
fn check_wall(cmd: &str, model: &ArchModel, w: &Wall, t: &WallTrim) -> Result<()> {
    let label = wall_label(w.id);
    if w.divider || w.is_curved() {
        return Err(bad(cmd, format!("{label} is {} and takes no trim", if w.divider { "a room divider" } else { "curved" })));
    }
    let Some((foot, top)) = cadcraft_arch::molding_runs::wall_z_span(model, w) else { return Ok(()) };
    let high = top - foot;
    let low = t.base.as_ref().map_or(0.0, |b| b.height) + t.water_table;
    if low + t.frieze > high {
        return Err(bad(cmd, format!("the base, water table and frieze do not fit in {label}, which is {high:.3} m high")));
    }
    let belt = t.belt_foot(high);
    if t.belt > 0.0 && (belt < low - 1e-9 || belt + t.belt > high - t.frieze + 1e-9) {
        return Err(bad(cmd, format!("the belt of {label} must lie between {low:.3} and {:.3} m", high - t.frieze)));
    }
    Ok(())
}

fn run_wall_trim(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "wall.trim";
    let model = &s.doc()?.arch;
    let outside = || model.walls.iter().filter(|w| w.exterior && !w.divider && !w.is_curved()).map(|w| w.id).collect();
    let (ids, _) = targets(cmd, p, "ids", 'w', outside, |id| model.wall(id).is_some())?;
    if ids.is_empty() {
        return Err(bad(cmd, "the drawing has no outside wall"));
    }
    let mut made = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(w) = model.wall(id) else { continue };
        let trim = wall_params(cmd, p, w.trim.clone())?;
        if let Some(t) = &trim {
            check_wall(cmd, model, w, t)?;
        }
        made.push((id, trim));
    }
    let labels: Vec<String> = made.iter().map(|(id, _)| wall_label(*id)).collect();
    let doc = s.doc_mut()?;
    for (id, trim) in made {
        if let Some(w) = doc.arch.walls.iter_mut().find(|w| w.id == id) {
            w.trim = trim;
        }
    }
    doc.touch_arch();
    Ok(json!({ "walls": labels }))
}

const OPENING_STYLES: [&str; 4] = ["none", "flat", "craftsman", "classic"];

fn opening_style(name: &str) -> OpeningTrim {
    let d = OpeningTrim::default();
    match name {
        "craftsman" => OpeningTrim {
            width: 0.11,
            thickness: 0.022,
            head: 0.16,
            head_overhang: 0.025,
            cap: 0.035,
            sill: 0.035,
            projection: 0.05,
            apron: 0.1,
            ..d
        },
        "classic" => OpeningTrim { head: 0.13, cap: 0.045, sill: 0.03, projection: 0.06, apron: 0.09, plinth: 0.18, ..d },
        _ => d,
    }
}

fn opening_params(cmd: &str, p: &Value, model: &ArchModel, o: &Opening) -> Result<Option<OpeningTrim>> {
    let trim = o.trim.clone();
    let named = style(cmd, p, &OPENING_STYLES)?;
    if named.as_deref() == Some("none") {
        return Ok(None);
    }
    let kept = trim.as_ref().map(|t| t.sides);
    let mut t = match named.as_deref() {
        Some(name) => opening_style(name),
        None if names_only(p, "ids") => opening_style("craftsman"),
        None => trim.unwrap_or_default(),
    };
    t.sides = kept.unwrap_or(t.sides);
    t.sides = sides_of(cmd, p, "sides", model, model.wall(o.host))?.unwrap_or(t.sides);
    set(cmd, p, "width", &mut t.width)?;
    set(cmd, p, "thickness", &mut t.thickness)?;
    set(cmd, p, "headBoardHeight", &mut t.head)?;
    set(cmd, p, "headOverhang", &mut t.head_overhang)?;
    set(cmd, p, "capThickness", &mut t.cap)?;
    set(cmd, p, "sillThickness", &mut t.sill)?;
    set(cmd, p, "projection", &mut t.projection)?;
    set(cmd, p, "apronHeight", &mut t.apron)?;
    set(cmd, p, "plinthHeight", &mut t.plinth)?;
    set(cmd, p, "keystoneWidth", &mut t.keystone)?;
    set_material(cmd, p, "material", &mut t.material)?;
    t.check().map_err(|e| bad(cmd, e))?;
    Ok((t.sides != OpeningSides::NONE).then_some(t))
}

fn run_opening_trim(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "opening.trim";
    let model = &s.doc()?.arch;
    let takes = |o: &Opening| o.kind != OpeningKind::Niche;
    let word = p.get("ids").and_then(Value::as_str).map(|w| w.trim().to_ascii_lowercase());
    let all = |fits: &dyn Fn(&Opening) -> bool| model.openings.iter().filter(|o| takes(o) && fits(o)).map(|o| o.id).collect::<Vec<_>>();
    let ids = match word.as_deref() {
        Some("windows") => all(&|o| o.kind == OpeningKind::Window),
        Some("doors") => all(&|o| o.kind != OpeningKind::Window),
        _ => targets(cmd, p, "ids", 'o', || all(&|_| true), |id| model.openings.iter().any(|o| o.id == id && takes(o)))?.0,
    };
    if ids.is_empty() {
        return Err(bad(cmd, "the drawing has no door or window for it"));
    }
    let find = |id: ArchId| model.openings.iter().find(|o| o.id == id);
    let made = ids.iter().filter_map(|id| find(*id)).map(|o| Ok((o.id, opening_params(cmd, p, model, o)?))).collect::<Result<Vec<_>>>()?;
    for (o, t) in made.iter().filter_map(|(id, t)| Some((find(*id)?, t.as_ref()?))) {
        if t.keystone > 0.0 && matches!(o.top, OpeningTop::Square | OpeningTop::Roof) && p.get("keystoneWidth").is_some() && ids.len() == 1 {
            return Err(bad(cmd, format!("{} has no arched top for a keystone", opening_label(o.id))));
        }
    }
    let labels: Vec<String> = made.iter().map(|(id, _)| opening_label(*id)).collect();
    let doc = s.doc_mut()?;
    for (id, trim) in made {
        if let Some(o) = doc.arch.openings.iter_mut().find(|o| o.id == id) {
            o.trim = trim;
        }
    }
    doc.touch_arch();
    Ok(json!({ "openings": labels }))
}

/// The rooms a command works on. A named room that cannot take the work is an error, one among all
/// of them is passed over.
fn rooms_for(cmd: &str, model: &ArchModel, p: &Value, fits: &dyn Fn(&Room) -> std::result::Result<(), String>) -> Result<Vec<ArchId>> {
    let all = || model.rooms.iter().filter(|r| fits(r).is_ok()).map(|r| r.id).collect();
    let (ids, named) = targets(cmd, p, "ids", 'r', all, |id| model.rooms.iter().any(|r| r.id == id))?;
    if named {
        for r in model.rooms.iter().filter(|r| ids.contains(&r.id)) {
            fits(r).map_err(|e| bad(cmd, format!("{} {e}", room_label(r.id))))?;
        }
    }
    if ids.is_empty() { Err(bad(cmd, "the drawing has no room for it")) } else { Ok(ids) }
}

const WAINSCOT_STYLES: [&str; 5] = ["none", "flat", "raised", "boardAndBatten", "shiplap"];

fn wainscot_params(cmd: &str, p: &Value, now: Option<Wainscot>) -> Result<Option<Wainscot>> {
    let named = style(cmd, p, &WAINSCOT_STYLES)?;
    if named.as_deref() == Some("none") {
        return Ok(None);
    }
    let mut w = now.unwrap_or_default();
    if let Some(style) = named.as_deref().and_then(WainscotStyle::parse) {
        if style != w.style {
            // The sizes that suit the style, unless they are given.
            let d = Wainscot { height: w.height, material: w.material.clone(), ..Default::default() };
            w = match style {
                WainscotStyle::BoardAndBatten => Wainscot { style, panel: 0.4, rail: 0.07, ..d },
                WainscotStyle::Shiplap => Wainscot { style, panel: 0.15, thickness: 0.02, ..d },
                _ => Wainscot { style, ..d },
            };
        }
    }
    set(cmd, p, "height", &mut w.height)?;
    set(cmd, p, "panelSize", &mut w.panel)?;
    set(cmd, p, "railWidth", &mut w.rail)?;
    set(cmd, p, "thickness", &mut w.thickness)?;
    set(cmd, p, "capThickness", &mut w.cap)?;
    set_material(cmd, p, "material", &mut w.material)?;
    w.check().map_err(|e| bad(cmd, e))?;
    Ok(Some(w))
}

fn run_wainscot(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "room.wainscot";
    let model = &s.doc()?.arch;
    let fits = |r: &Room| {
        if r.room_type.has_floor() && r.room_type != cadcraft_doc::arch::RoomType::Deck { Ok(()) } else { Err("has no walls to panel".to_string()) }
    };
    let ids = rooms_for(cmd, model, p, &fits)?;
    let rooms = model.rooms.iter().filter(|r| ids.contains(&r.id));
    let made = rooms.map(|r| Ok((r.id, wainscot_params(cmd, p, r.wainscot.clone())?))).collect::<Result<Vec<_>>>()?;
    finish_rooms(s, made, |r, w| r.wainscot = w)
}

/// Store what was worked out on each room as one change.
fn finish_rooms<T>(s: &mut Session, made: Vec<(ArchId, T)>, put: impl Fn(&mut Room, T)) -> Result<Value> {
    let labels: Vec<String> = made.iter().map(|(id, _)| room_label(*id)).collect();
    let doc = s.doc_mut()?;
    for (id, v) in made {
        if let Some(r) = doc.arch.rooms.iter_mut().find(|r| r.id == id) {
            put(r, v);
        }
    }
    doc.touch_arch();
    Ok(json!({ "rooms": labels }))
}

const BEAM_STYLES: [&str; 3] = ["none", "beams", "coffers"];

fn ceiling_params(cmd: &str, p: &Value, now: Option<CeilingBeams>) -> Result<Option<CeilingBeams>> {
    let named = style(cmd, p, &BEAM_STYLES)?;
    if named.as_deref() == Some("none") {
        return Ok(None);
    }
    let mut c = now.unwrap_or_default();
    let layout = match named.as_deref() {
        Some("coffers") => CeilingBeamLayout::Coffers,
        Some(_) => CeilingBeamLayout::Beams,
        None => c.layout,
    };
    if layout != c.layout {
        let d = CeilingBeams { layout, material: c.material.clone(), ..Default::default() };
        // White coffers with a molding in them; bare timber beams.
        c = if layout == CeilingBeamLayout::Coffers {
            CeilingBeams { width: 0.2, molding: 0.06, material: d.material.clone().or_else(|| Some("#f4f2ec".into())), ..d }
        } else {
            d
        };
    }
    set(cmd, p, "spacing", &mut c.spacing)?;
    set(cmd, p, "width", &mut c.width)?;
    set(cmd, p, "depth", &mut c.depth)?;
    set(cmd, p, "moldingSize", &mut c.molding)?;
    if p.get("direction").is_some() {
        c.direction = number(cmd, p, "direction")?;
    }
    set_material(cmd, p, "material", &mut c.material)?;
    c.check().map_err(|e| bad(cmd, e))?;
    Ok(Some(c))
}

fn run_ceiling_beams(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "room.beams";
    let model = &s.doc()?.arch;
    let fits = |r: &Room| {
        if !r.room_type.has_ceiling() {
            Err("has no ceiling".to_string())
        } else if cadcraft_arch::panelling::flat_height(model, r).is_none() {
            Err("has a ceiling that follows the roof; beams need a flat one".to_string())
        } else {
            Ok(())
        }
    };
    let ids = rooms_for(cmd, model, p, &fits)?;
    let mut made = Vec::new();
    for r in model.rooms.iter().filter(|r| ids.contains(&r.id)) {
        let beams = ceiling_params(cmd, p, r.ceiling_beams.clone())?;
        if let Some(b) = &beams {
            let level = model.level(r.level).map_or(0.0, |l| l.elevation);
            let clear = cadcraft_arch::panelling::flat_height(model, r).map_or(f64::INFINITY, |z| z - level - b.depth);
            if clear < 0.5 {
                return Err(bad(cmd, format!("beams {:.3} m deep leave no room under them in {}", b.depth, room_label(r.id))));
            }
        }
        made.push((r.id, beams));
    }
    finish_rooms(s, made, |r, b| r.ceiling_beams = b)
}

/// How many boards of each part `boards` holds.
fn counts(boards: &[Board]) -> Value {
    let mut out: Map<String, Value> = Map::new();
    for b in boards {
        let n = out.get(b.part).and_then(Value::as_u64).unwrap_or(0);
        out.insert(b.part.to_string(), json!(n + 1));
    }
    Value::Object(out)
}

/// A wall's trim under the names `wall.trim` takes. A belt along the top of the wall has the word `top` for its place.
fn wall_trim_json(t: &WallTrim) -> Value {
    let mut out = json!({
        "thickness": t.thickness, "cornerWidth": t.corner, "friezeHeight": t.frieze, "waterTableHeight": t.water_table,
        "beltHeight": t.belt, "beltAt": if t.belt_at_top { json!("top") } else { json!(t.belt_at) },
        "beltProjection": t.belt_projection, "beltMaterial": t.belt_material, "material": t.material, "baseHeight": 0.0,
    });
    if let (Some(b), Some(o)) = (&t.base, out.as_object_mut()) {
        o.insert("baseHeight".to_string(), json!(b.height));
        o.insert("baseThickness".to_string(), json!(b.thickness));
        o.insert("baseCapThickness".to_string(), json!(b.cap));
        o.insert("capOverhang".to_string(), json!(b.cap_overhang));
        o.insert("baseMaterial".to_string(), json!(b.material));
        o.insert("capMaterial".to_string(), json!(b.cap_material));
    }
    out
}

/// An opening's trim under the names `opening.trim` takes.
fn opening_trim_json(t: &OpeningTrim) -> Value {
    json!({
        "sides": t.sides.name(), "width": t.width, "thickness": t.thickness, "headBoardHeight": t.head,
        "headOverhang": t.head_overhang, "capThickness": t.cap, "sillThickness": t.sill, "projection": t.projection,
        "apronHeight": t.apron, "plinthHeight": t.plinth, "keystoneWidth": t.keystone, "material": t.material,
    })
}

/// A room's wainscot under the names `room.wainscot` takes.
fn wainscot_json(w: &Wainscot) -> Value {
    json!({
        "style": w.style, "height": w.height, "panelSize": w.panel, "railWidth": w.rail, "thickness": w.thickness,
        "capThickness": w.cap, "material": w.material,
    })
}

/// The beams of a room's ceiling under the names `room.beams` takes.
fn ceiling_beams_json(c: &CeilingBeams) -> Value {
    json!({
        "style": c.layout, "spacing": c.spacing, "width": c.width, "depth": c.depth, "direction": c.direction,
        "moldingSize": c.molding, "material": c.material,
    })
}

/// `arch.inspect {"trim": true}`: the walls, openings and rooms that carry boards, with their
/// settings and the boards built from them.
pub(crate) fn inspect_trim(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    if p.get("trim").and_then(Value::as_bool) != Some(true) {
        return;
    }
    let boards = cadcraft_arch::wall_trim::wall_boards(model);
    let none = Vec::new();
    let mut rows: Vec<Value> = Vec::new();
    for (w, t) in model.walls.iter().filter_map(|w| Some((w, w.trim.as_ref()?))) {
        rows.push(json!({ "id": wall_label(w.id), "trim": wall_trim_json(t), "boards": counts(boards.get(&w.id).unwrap_or(&none)) }));
    }
    for (o, t) in model.openings.iter().filter_map(|o| Some((o, o.trim.as_ref()?))) {
        rows.push(json!({ "id": opening_label(o.id), "trim": opening_trim_json(t) }));
    }
    let frame = if cadcraft_arch::frame::is_shown(model) { HouseFrame::make(model, None) } else { HouseFrame::default() };
    for r in &model.rooms {
        if let Some(w) = &r.wainscot {
            let boards = counts(&cadcraft_arch::panelling::wainscot_boards(model, r, &frame));
            rows.push(json!({ "id": room_label(r.id), "wainscot": wainscot_json(w), "boards": boards }));
        }
        if let Some(c) = &r.ceiling_beams {
            let (boards, coffers) = cadcraft_arch::panelling::ceiling_boards(model, r);
            rows.push(json!({ "id": room_label(r.id), "beams": ceiling_beams_json(c), "boards": counts(&boards), "moldings": coffers.len() }));
        }
    }
    out.insert("trim".to_string(), Value::Array(rows));
}

/// What a trim tool's clicks pick.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Wall,
    /// One wall, passed as `wall`; there is no "all".
    OneWall,
    Opening,
    /// Windows only.
    Window,
    Room,
}

/// The interactive trim tools: choose a style, then pick objects one by one, or press Enter first
/// for all of them.
struct TrimM {
    command: &'static str,
    pick: Pick,
    /// The styles as keywords, and the one in use.
    words: &'static [&'static str],
    style: &'static str,
    picked: usize,
}

impl Pick {
    /// The object of the shown level under `p`.
    pub(super) fn under(self, model: &ArchModel, p: Vec2) -> Option<ArchId> {
        let level = model.plan_level.unwrap_or(0);
        let on = |w: &&Wall| w.base_level == level && !w.divider;
        let off = |w: &Wall| cadcraft_arch::poly::point_segment_dist(p, w.start, w.end);
        match self {
            Pick::Room => cadcraft_arch::room::room_at(model, level, p),
            Pick::Wall | Pick::OneWall => {
                let near = model.walls.iter().filter(on).filter(|w| off(w) <= w.thickness / 2.0 + 0.1);
                near.min_by(|a, b| off(a).total_cmp(&off(b))).map(|w| w.id)
            }
            Pick::Opening | Pick::Window => {
                let fits = |o: &&Opening| self == Pick::Opening || o.kind == OpeningKind::Window;
                let at = |o: &Opening| {
                    let w = model.walls.iter().filter(on).find(|w| w.id == o.host)?;
                    let d = p - (w.start + (w.end - w.start).normalized() * o.offset);
                    let along = d.dot((w.end - w.start).normalized()).abs();
                    let across = d.cross((w.end - w.start).normalized()).abs();
                    (along <= o.width / 2.0 + 0.1 && across <= w.thickness / 2.0 + 0.3).then_some(d.len())
                };
                let near = model.openings.iter().filter(fits).filter_map(|o| Some((at(o)?, o.id)));
                near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, id)| id)
            }
        }
    }

    /// The outline of what a click at `cursor` would pick.
    pub(super) fn preview(self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let Ok(d) = s.doc() else { return Vec::new() };
        let Some(id) = Some(cursor).filter(|c| c.is_finite()).and_then(|c| self.under(&d.arch, c)) else { return Vec::new() };
        let ring = match self {
            Pick::Room => d.arch.rooms.iter().find(|r| r.id == id).map(|r| r.polygon.clone()),
            Pick::Wall | Pick::OneWall => d.arch.wall(id).and_then(cadcraft_arch::wall::wall_ring),
            Pick::Opening | Pick::Window => d.arch.openings.iter().find(|o| o.id == id).and_then(|o| {
                let w = d.arch.wall(o.host)?;
                let dir = (w.end - w.start).normalized();
                let (c, a, b) = (w.start + dir * o.offset, dir * (o.width / 2.0), dir.perp() * (w.thickness / 2.0));
                Some(vec![c - a - b, c + a - b, c + a + b, c - a + b])
            }),
        };
        super::framing::outline_preview(&ring.unwrap_or_default())
    }
}

impl TrimM {
    fn run(&self, s: &mut Session, id: Option<ArchId>) -> Result<()> {
        let (key, label): (&str, fn(ArchId) -> String) = match self.pick {
            Pick::Wall => ("ids", wall_label),
            Pick::OneWall => ("wall", wall_label),
            Pick::Opening | Pick::Window => ("ids", opening_label),
            Pick::Room => ("ids", room_label),
        };
        let which = id.map_or_else(|| json!("all"), |id| json!([label(id)]));
        let params = if self.words.is_empty() { json!({ key: which }) } else { json!({ key: which, "style": self.style }) };
        s.execute(self.command, &params).map(|_| ()).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })
    }
}

impl Interactive for TrimM {
    fn name(&self) -> &'static str {
        self.command
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = match (self.pick, self.picked) {
            (Pick::Wall, 0) => "Pick a wall, or press Enter for every outside wall",
            (Pick::Opening, 0) => "Pick a door or a window, or press Enter for all of them",
            (Pick::Room, 0) => "Pick a point inside a room, or press Enter for all rooms",
            (Pick::OneWall, 0) => "Pick a wall",
            (Pick::Wall | Pick::OneWall, _) => "Pick the next wall",
            (Pick::Opening, _) => "Pick the next door or window",
            (Pick::Window, 0) => "Pick a window, or press Enter for every window",
            (Pick::Window, _) => "Pick the next window",
            (Pick::Room, _) => "Pick a point inside the next room",
        };
        let prompt = Prompt::new(message, Accept::POINT);
        if self.words.is_empty() { prompt } else { prompt.kw(self.words).default(self.style.to_string()) }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter if self.picked > 0 || self.pick == Pick::OneWall => return Ok(Step::Done),
            Input::Enter => {
                self.run(s, None)?;
                return Ok(Step::Done);
            }
            Input::Keyword(k) => {
                let word = self.words.iter().find(|w| w.eq_ignore_ascii_case(&k));
                self.style = word.ok_or_else(|| EngineError::Other("Choose one of the listed styles.".into()))?;
            }
            Input::Point(p) if p.is_finite() => {
                let id = self.pick.under(&s.doc()?.arch, p).ok_or_else(|| EngineError::Other("Nothing there takes it. Pick again.".into()))?;
                self.run(s, Some(id))?;
                self.picked += 1;
            }
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        self.pick.preview(s, cursor)
    }
}

/// The tool of `command`: what its clicks pick, its styles as keywords, and the one it starts with.
pub(super) fn tool(command: &'static str, pick: Pick, words: &'static [&'static str], style: &'static str) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(TrimM { command, pick, words, style, picked: 0 }))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("wall.trim", "Exterior Trim", |s, p| with_materials("wall.trim", s, p, run_wall_trim))
            .menu(&["Architecture", "Walls", "Trim and Panelling", "Exterior Trim"])
            .interactive(|_| tool("wall.trim", Pick::Wall, &["None", "Simple", "Craftsman", "Belted", "SLabEdge"], "Craftsman")),
        CommandSpec::new("opening.trim", "Door and Window Trim", |s, p| with_materials("opening.trim", s, p, run_opening_trim))
            .menu(&["Architecture", "Walls", "Trim and Panelling", "Door and Window Trim"])
            .interactive(|_| tool("opening.trim", Pick::Opening, &["None", "Flat", "CRaftsman", "Classic"], "CRaftsman")),
        CommandSpec::new("room.wainscot", "Wainscot", |s, p| with_materials("room.wainscot", s, p, run_wainscot))
            .menu(&["Architecture", "Walls", "Trim and Panelling", "Wainscot"])
            .interactive(|_| tool("room.wainscot", Pick::Room, &["None", "Flat", "Raised", "BoardAndBatten", "Shiplap"], "Flat")),
        CommandSpec::new("room.beams", "Ceiling Beams", |s, p| with_materials("room.beams", s, p, run_ceiling_beams))
            .menu(&["Architecture", "Roof and Ceilings", "Ceiling Beams"])
            .interactive(|_| tool("room.beams", Pick::Room, &["None", "Beams", "Coffers"], "Beams")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": [[4, 0], [4, 6]], "exterior": false })).unwrap();
        s.execute("door", &json!({ "wall": "w0", "offset": 2.0 })).unwrap();
        s.execute("window", &json!({ "wall": "w0", "offset": 6.0, "width": 1.0, "sill": 1.1 })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    fn arch(s: &Session) -> ArchModel {
        s.doc().unwrap().arch.clone()
    }

    #[test]
    fn one_and_several_are_not_given_together() {
        let mut s = Session::new();
        let walls = json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "thickness": 0.2, "exterior": true});
        s.execute("wall", &walls).unwrap();
        assert!(s.execute("wall.trim", &json!({"id": "w0", "ids": ["w1"], "style": "simple"})).is_err());
        // A null is as good as nothing: one wall is dressed, not all of them.
        s.execute("wall.trim", &json!({"id": "w0", "ids": null, "style": "simple"})).unwrap();
        let dressed = s.doc().unwrap().arch.walls.iter().filter(|w| w.trim.is_some()).count();
        assert_eq!(dressed, 1);
    }

    #[test]
    fn styles_dress_everything_that_fits_and_none_takes_it_away() {
        let mut s = house();
        let bare = arch(&s);
        s.execute("wall.trim", &json!({})).unwrap();
        s.execute("opening.trim", &json!({ "style": "craftsman" })).unwrap();
        s.execute("room.wainscot", &json!({ "style": "raised" })).unwrap();
        s.execute("room.beams", &json!({ "style": "coffers" })).unwrap();
        let m = arch(&s);
        assert!(m.walls.iter().all(|w| w.trim.is_some() == w.exterior) && m.openings.iter().all(|o| o.trim.is_some()));
        assert!(m.rooms.iter().all(|r| r.wainscot.is_some() && r.ceiling_beams.is_some()));
        let v = s.execute("arch.inspect", &json!({ "trim": true })).unwrap();
        let rows = v["trim"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["id"] == "w0" && r["boards"]["base"].as_u64() == Some(2)), "the door cuts the base of w0 in two");
        assert!(rows.iter().any(|r| r["boards"]["field"].as_u64() > Some(10)));
        for (cmd, _) in [("wall.trim", 0), ("opening.trim", 0), ("room.wainscot", 0), ("room.beams", 0)] {
            s.execute(cmd, &json!({ "style": "none" })).unwrap();
        }
        assert_eq!(arch(&s), bare);
    }

    #[test]
    fn a_number_changes_one_board_and_what_does_not_fit_changes_nothing() {
        let mut s = house();
        s.execute("wall.trim", &json!({ "ids": ["w0"], "style": "simple" })).unwrap();
        s.execute("wall.trim", &json!({ "id": "w0", "friezeHeight": 0.3, "baseHeight": 0.6, "baseMaterial": "brick" })).unwrap();
        let t = arch(&s).walls[0].trim.clone().unwrap();
        assert_eq!((t.corner, t.frieze, t.base.map(|b| b.height)), (0.1, 0.3, Some(0.6)));
        s.execute("undo", &json!({})).unwrap();
        assert!(arch(&s).walls[0].trim.as_ref().unwrap().base.is_none(), "one undo step");
        s.execute("room.wainscot", &json!({ "ids": ["r0"] })).unwrap();
        let before = arch(&s);
        for (cmd, p) in [
            ("wall.trim", json!({ "ids": ["w9"], "style": "simple" })),
            ("wall.trim", json!({ "ids": ["w0"], "style": "gothic" })),
            ("wall.trim", json!({ "ids": ["w0"], "friezeHeight": 2.0, "baseHeight": 1.0 })),
            ("wall.trim", json!({ "ids": ["w0"], "beltHeight": 0.1, "beltAt": 9.0 })),
            ("wall.trim", json!({ "ids": ["w0"], "cornerWidth": -1 })),
            ("opening.trim", json!({ "ids": ["o0"], "headBoardHeight": 0.01 })),
            ("opening.trim", json!({ "ids": ["o0"], "keystoneWidth": 0.1 })),
            ("opening.trim", json!({ "ids": ["o0"], "sides": "up" })),
            ("room.wainscot", json!({ "ids": ["r0"], "height": 0.1 })),
            ("room.wainscot", json!({ "ids": ["r7"], "style": "flat" })),
            ("room.beams", json!({ "ids": ["r0"], "spacing": 0.1 })),
            ("room.beams", json!({ "ids": ["r0"], "depth": 5 })),
        ] {
            assert!(s.execute(cmd, &p).is_err(), "{cmd} {p}");
            assert_eq!(arch(&s), before, "{cmd} {p}");
        }
    }

    #[test]
    fn a_house_turned_a_quarter_keeps_its_woodwork_the_same_way_round() {
        let mut s = house();
        s.execute("wall.trim", &json!({ "style": "craftsman" })).unwrap();
        s.execute("opening.trim", &json!({ "sides": "outside", "style": "classic" })).unwrap();
        s.execute("room.beams", &json!({ "style": "beams", "direction": 0 })).unwrap();
        let boards = |s: &Session| {
            let m = arch(s);
            let all: Vec<Board> = cadcraft_arch::wall_trim::wall_boards(&m).into_values().flatten().collect();
            let beams: usize = m.rooms.iter().map(|r| cadcraft_arch::panelling::ceiling_boards(&m, r).0.len()).sum();
            (all.len(), all.iter().map(|b| cadcraft_arch::poly::ring_area(&b.ring) * (b.z.1 - b.z.0)).sum::<f64>(), beams)
        };
        let before = boards(&s);
        let m = arch(&s);
        let mut hs: Vec<String> = m.walls.iter().map(|w| cadcraft_doc::arch::arch_handle(w.id).hex()).collect();
        hs.extend(m.rooms.iter().map(|r| cadcraft_doc::arch::room_handle(r.id).hex()));
        s.execute("rotate", &json!({ "handles": hs, "base": [0, 0], "angle": 90 })).unwrap();
        let after = boards(&s);
        assert_eq!((before.0, before.2), (after.0, after.2));
        assert!((before.1 - after.1).abs() < 1e-6, "{before:?} {after:?}");
        assert!(
            arch(&s).rooms.iter().all(|r| r.ceiling_beams.as_ref().and_then(|c| c.direction).is_some_and(|d| (d - 90.0).abs() < 1e-6)),
            "the beams turn with the room"
        );
        s.execute("mirror", &json!({ "handles": hs, "p1": [0, 0], "p2": [0, 1], "erase": true })).unwrap();
        assert!((before.1 - boards(&s).1).abs() < 1e-6);
        assert!(arch(&s).openings.iter().all(|o| o.trim.as_ref().is_some_and(|t| t.sides == OpeningSides::RIGHT)));
    }

    #[test]
    fn a_slab_edge_runs_along_the_top_of_the_walls() {
        let mut s = house();
        s.execute("wall.trim", &json!({ "style": "slabEdge" })).unwrap();
        let m = arch(&s);
        let boards = cadcraft_arch::wall_trim::wall_boards(&m);
        let belts: Vec<_> = boards.values().flatten().collect();
        assert_eq!(belts.len(), 4);
        let top = cadcraft_arch::molding_runs::wall_z_span(&m, &m.walls[0]).unwrap().1;
        assert!(belts.iter().all(|b| (b.z.1 - top).abs() < 1e-9 && b.material.as_deref() == Some("finish:concrete")));
    }

    #[test]
    fn a_vaulted_room_is_refused_by_name_and_passed_over_among_all() {
        let mut s = house();
        s.execute("roofauto", &json!({ "style": "gable" })).unwrap();
        s.execute("room.edit", &json!({ "id": "r0", "flatCeiling": false })).unwrap();
        assert!(s.execute("room.beams", &json!({ "ids": ["r0"], "style": "beams" })).is_err());
        let r = s.execute("room.beams", &json!({ "style": "beams" })).unwrap();
        assert_eq!(r["rooms"], json!(["r1"]));
    }

    #[test]
    fn the_tools_dress_what_is_picked_or_everything_on_enter() {
        let mut s = house();
        s.start("wall.trim").unwrap();
        s.input(Input::Text("Simple".into())).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.05))).unwrap();
        assert!(s.input(Input::Point(Vec2::new(2.0, 3.0))).is_err() || arch(&s).walls.iter().filter(|w| w.trim.is_some()).count() == 1);
        s.input(Input::Enter).unwrap();
        assert_eq!(arch(&s).walls.iter().filter(|w| w.trim.is_some()).count(), 1);
        s.start("opening.trim").unwrap();
        s.input(Input::Point(Vec2::new(6.1, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(arch(&s).openings[0].trim.is_none() && arch(&s).openings[1].trim.is_some());
        s.start("room.wainscot").unwrap();
        s.input(Input::Text("Shiplap".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(arch(&s).rooms.iter().all(|r| r.wainscot.as_ref().is_some_and(|w| w.style == WainscotStyle::Shiplap)));
    }

    #[test]
    fn a_cased_opening_takes_an_arched_top() {
        let mut s = house();
        for (offset, top) in [(1.0, "round"), (3.0, "ellipse"), (5.0, "tudor")] {
            s.execute("casedopening", &json!({ "wall": "w4", "offset": offset, "width": 1.2, "topShape": top, "topRise": 0.4 })).unwrap();
        }
        assert!(s.execute("door", &json!({ "wall": "w2", "offset": 3.0, "topShape": "tudor" })).is_err(), "a door with a leaf does not");
        s.execute("opening.trim", &json!({ "ids": ["o3"], "keystoneWidth": 0.12 })).unwrap();
        assert_eq!(arch(&s).openings[3].top, OpeningTop::Ellipse);
    }

    #[test]
    fn a_slab_edge_goes_up_and_down_with_its_wall() {
        let mut s = house();
        s.execute("wall.trim", &json!({ "style": "slabEdge" })).unwrap();
        let belts = |s: &Session| -> Vec<(f64, f64)> {
            cadcraft_arch::wall_trim::wall_boards(&arch(s)).values().flatten().filter(|b| b.part == "belt").map(|b| b.z).collect()
        };
        for high in [3.1, 2.6] {
            s.doc_mut().unwrap().arch.walls.iter_mut().for_each(|w| w.height = high);
            let m = arch(&s);
            let top = cadcraft_arch::molding_runs::wall_z_span(&m, &m.walls[0]).unwrap().1;
            let all = belts(&s);
            assert!(all.len() == 4 && all.iter().all(|z| (z.1 - top).abs() < 1e-9 && (z.1 - z.0 - 0.3).abs() < 1e-9), "{high}: {all:?}");
        }
        // Put at a height, it stays there; `top` sends it back up.
        s.execute("wall.trim", &json!({ "beltAt": 1.0 })).unwrap();
        assert!(belts(&s).iter().all(|z| (z.0 - 1.0).abs() < 1e-9));
        s.execute("wall.trim", &json!({ "beltAt": "top" })).unwrap();
        assert!(arch(&s).walls[..4].iter().all(|w| w.trim.as_ref().is_some_and(|t| t.belt_at == 0.0)));
        assert!(belts(&s).iter().all(|z| z.0 > 1.5));
        assert!(s.execute("wall.trim", &json!({ "beltAt": "middle" })).is_err());
    }
}
