//! The `room` command: create an architectural room from a drawn polygon.
//!
//! JSON parameters (create path):
//! - `points`: required, `[[x, y], ...]` — an explicitly closed ring (the last
//!   point repeats the first within 1e-6). After dropping the trailing duplicate,
//!   4 or more distinct points must form a simple polygon with finite area at
//!   least `MIN_ROOM_AREA`.
//! - `name`: optional, the room's name.
//! - `type`: optional, case-insensitive
//!   `living|bedroom|kitchen|bath|closet|utility|garage|porch|deck|openbelow|open-below|open below|other`.
//!   Unknown values are refused (never coerced to `Other`).
//! - `level`: optional, a level's name or its numeric index; absent means index 0.
//!   Unknown names/indices are refused (never a silent default).
//! - `ceiling`: optional positive height, stored as the room's ceiling height: its ROUGH
//!   ceiling (the underside of the structure above, from the level's floor).
//! - `floor`: optional height of the room's floor above its level's floor, negative for a
//!   sunken room. Refused out of range, at or above the ceiling, on a porch, a deck or an
//!   Open Below room, where it would leave too little height in a room below, and where a
//!   door raised with it would reach over its wall (`cadcraft_arch::floor`).
//! - `flatCeiling`: optional `true` (the default: a flat ceiling) or `false` (under a
//!   roof the ceiling follows the roof's underside: a cathedral or vaulted ceiling).
//!   Any other JSON value is refused.
//! - `ceilingStack`: optional finish stack under the rough ceiling, top to bottom: a
//!   template name (`cadcraft_arch::ceiling::stack::template_names`, case-insensitive)
//!   or `[{"name"?, "material": string | null (an air gap), "thickness"}, ...]`,
//!   checked by `stack::validate`. Anything else is refused.
//! - A flat ceiling that would rise above the roof underside over the room is refused
//!   (`cadcraft_arch::ceiling::vault::check_flat_ceiling`).
//!
//!
//! JSON parameters (edit path — `id` present; `points`, `level` are ignored):
//! - `id`: the room to edit — `"r12"` (case-insensitive, the leading `r` may be
//!   omitted) or a plain non-negative integer; unknown ids are refused.
//! - `name` / `type` / `ceiling` / `floor` / `flatCeiling` / `ceilingStack`: only
//!   keys present change (an absent `ceiling` or `floor` keeps the stored height,
//!   `null` clears it, a number sets it); all are validated before the model is
//!   written, and an edit with none of them is refused. An edit that raises a flat
//!   ceiling (or turns `flatCeiling` on) is refused above the roof underside; one that
//!   keeps or lowers it never is. The level's ceiling-hung items, and with `floor` those of
//!   the levels below, are re-seated after the edit. Areas are refreshed by the area pass.
//!
//! Returns `{"id": "r0", "handle": "...", "type": ..., "interiorArea": n,
//! "standardArea": n, "flatCeiling": bool, "ceilingStack": [{name, material,
//! thickness}]}` for create; `{"id": "r0", "name": ..., "type": ...,
//! "interiorArea": n, "standardArea": n, "flatCeiling", "ceilingStack"}` for edit.

use cadcraft_arch::ceiling::{flat_ceiling_z_with, reseat, seated_ceiling_items, stack, vault};
use cadcraft_arch::poly::{ensure_ccw, is_simple, region_area, ring_area};
use cadcraft_doc::arch::{ArchId, CeilingLayer, MAX_ROOMS, MIN_ROOM_AREA, Room, RoomType};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::parse_room_id;
use crate::cmd::{CommandSpec, bad, distinct_points, points_param, size_param, str_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// Distance (metres) within which a click on the outline's first corner is that corner.
const CLOSE_DISTANCE: f64 = 0.1;

/// Command specs for the room module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("room", "Room", run_room)
            .menu(&["Architecture", "Rooms and Levels", "Room"])
            .alias(&["rm"])
            .params(
                "{points: closed-ring [[x,y],...], name?, type?, level?, ceiling?, floor?, flatCeiling?: bool, \
                 ceilingStack?: name | [{name?, material: string|null, thickness}, ...]} \
                 | {id, name?, type?, ceiling?: m|null, floor?: m|null, flatCeiling?: bool, ceilingStack?: name|[...]}",
            )
            .interactive(|_| Ok(Box::new(RoomM::default()))),
    ]
}

/// Map a case-insensitive room-type name to a [`RoomType`].
///
/// Recognised names: `living`, `bedroom`, `kitchen`, `bath`, `closet`, `utility`,
/// `garage`, `porch`, `deck`, `openbelow` / `open-below` / `open below`, and `other`.
/// Unknown strings return [`None`]; the caller refuses them rather than coercing to
/// [`RoomType::Other`].
fn parse_room_type(s: &str) -> Option<RoomType> {
    match s.trim().to_ascii_lowercase().as_str() {
        "living" => Some(RoomType::Living),
        "bedroom" => Some(RoomType::Bedroom),
        "kitchen" => Some(RoomType::Kitchen),
        "bath" => Some(RoomType::Bath),
        "closet" => Some(RoomType::Closet),
        "utility" => Some(RoomType::Utility),
        "dining" => Some(RoomType::Dining),
        "family" => Some(RoomType::Family),
        "entry" => Some(RoomType::Entry),
        "laundry" => Some(RoomType::Laundry),
        "garage" => Some(RoomType::Garage),
        "porch" => Some(RoomType::Porch),
        "deck" => Some(RoomType::Deck),
        "openbelow" | "open-below" | "open below" => Some(RoomType::OpenBelow),
        "other" => Some(RoomType::Other),
        _ => None,
    }
}

/// Resolve a level reference (a level name or its numeric index) to a position in the
/// arch model's levels. Mirrors `cmd/arch/level.rs`'s `find_level` but reads a plain `&str`.
/// An unknown name/index is an error, never a silent fallback to level 0.
fn find_room_level(arch: &cadcraft_doc::arch::ArchModel, ref_val: &str) -> Result<usize> {
    let s = ref_val.trim();
    // Try integer parse first, then float (accepting only integer-valued floats like 1.0 or 1e0).
    if let Ok(i) = s.parse::<u64>() {
        if i < arch.levels.len() as u64 {
            return Ok(i as usize);
        }
    } else if let Ok(f) = s.parse::<f64>() {
        if f.is_finite() && f >= 0.0 && (f % 1.0) == 0.0 && f <= u64::MAX as f64 {
            let i = f as u64;
            if i < arch.levels.len() as u64 {
                return Ok(i as usize);
            }
        }
    }
    if let Some((i, l)) = arch.levels.iter().enumerate().find(|(_, l)| l.name == s) {
        return Ok(i);
    }
    Err(bad("room", format!("unknown level `{ref_val}`")))
}

/// The lowerCamelCase key of a [`RoomType`], matching the JSON output names
/// (`openbelow` in input maps to `openBelow` in output). Single table of type
/// keys, shared by `room_type_name` and the `room` command replies.
pub(crate) fn room_type_key(t: RoomType) -> &'static str {
    match t {
        RoomType::Living => "living",
        RoomType::Bedroom => "bedroom",
        RoomType::Kitchen => "kitchen",
        RoomType::Bath => "bath",
        RoomType::Closet => "closet",
        RoomType::Utility => "utility",
        RoomType::Dining => "dining",
        RoomType::Family => "family",
        RoomType::Entry => "entry",
        RoomType::Laundry => "laundry",
        RoomType::Garage => "garage",
        RoomType::Porch => "porch",
        RoomType::Deck => "deck",
        RoomType::OpenBelow => "openBelow",
        RoomType::Other => "other",
    }
}

/// The lowerCamelCase name of a [`RoomType`], matching the JSON output names
/// (`openbelow` in input maps to `openBelow` in output).
#[allow(dead_code)]
fn room_type_name(t: RoomType) -> &'static str {
    room_type_key(t)
}

fn same_ring_vertices(a: &[cadcraft_geom::Vec2], b: &[cadcraft_geom::Vec2]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut used = vec![false; b.len()];
    for p in a {
        let mut match_idx = None;
        for (i, q) in b.iter().enumerate() {
            if used[i] || !p.near(*q, 1e-9) {
                continue;
            }
            match_idx = Some(i);
            break;
        }
        let Some(i) = match_idx else {
            return false;
        };
        used[i] = true;
    }
    true
}

/// `flatCeiling`: absent is `None`; `true` / `false`; any other JSON value (null included) is refused.
fn flat_ceiling_param(p: &Value) -> Result<Option<bool>> {
    match p.get("flatCeiling") {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(other) => Err(bad("room", format!("`flatCeiling` must be true or false, got `{other}`"))),
    }
}

/// `ceilingStack`: absent is `None`; a template name (case-insensitive); or a list of
/// `{"name"?, "material": string | null, "thickness"}` layers, top to bottom, that
/// `stack::validate` accepts. Anything else is refused.
fn ceiling_stack_param(p: &Value) -> Result<Option<Vec<CeilingLayer>>> {
    let v = match p.get("ceilingStack") {
        None => return Ok(None),
        Some(v) => v,
    };
    let layers = match v {
        Value::String(name) => stack::template(name)
            .ok_or_else(|| bad("room", format!("unknown ceiling stack `{name}`; known: {}", stack::template_names().join(", "))))?,
        Value::Array(items) => {
            if items.len() > stack::MAX_CEILING_LAYERS {
                return Err(bad("room", format!("a ceiling stack has at most {} layers, got {}", stack::MAX_CEILING_LAYERS, items.len())));
            }
            let mut layers = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                let n = i + 1;
                let o = item.as_object().ok_or_else(|| bad("room", format!("ceiling layer {n} must be {{\"material\", \"thickness\"}}")))?;
                let name = match o.get("name") {
                    None | Some(Value::Null) => "",
                    Some(Value::String(t)) => t.as_str(),
                    Some(_) => return Err(bad("room", format!("ceiling layer {n}: `name` must be a string"))),
                };
                let material = match o.get("material") {
                    Some(Value::Null) => None,
                    Some(Value::String(m)) => Some(m.as_str()),
                    None => return Err(bad("room", format!("ceiling layer {n}: `material` (a name, or null for an air gap) is required"))),
                    Some(_) => return Err(bad("room", format!("ceiling layer {n}: `material` must be a name or null"))),
                };
                let thickness = o
                    .get("thickness")
                    .and_then(Value::as_f64)
                    .filter(|t| t.is_finite())
                    .ok_or_else(|| bad("room", format!("ceiling layer {n}: `thickness` (metres) is required")))?;
                layers.push(CeilingLayer::new(name, material, thickness));
            }
            layers
        }
        other => {
            return Err(bad(
                "room",
                format!("`ceilingStack` must be a stack name ({}) or a list of layers, got `{other}`", stack::template_names().join(", ")),
            ));
        }
    };
    stack::validate(&layers).map_err(|m| bad("room", m))?;
    Ok(Some(layers))
}

/// An edited height: absent is `None` (keep), `null` is `Some(None)` (clear), a positive number
/// is `Some(Some(x))`; anything else is refused like `size_param`.
fn edit_height_param(p: &Value, key: &str) -> Result<Option<Option<f64>>> {
    match p.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(_) => size_param("room", p, key, false).map(Some),
    }
}

/// `floor` on create: absent and `null` are `None`; any finite number is a height (its range is
/// [`cadcraft_arch::floor::check`]'s); anything else is refused.
fn floor_param(p: &Value) -> Result<Option<f64>> {
    match p.get("floor") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_f64().filter(|h| h.is_finite()) {
            Some(h) => Ok(Some(h)),
            None => Err(bad("room", format!("`floor` must be a height in metres above the level's floor, negative for a sunken room, got `{v}`"))),
        },
    }
}

/// Refuse `room`'s floor height where [`cadcraft_arch::floor::check`] does, or where it would push a
/// door over the top of its wall. `index` is where the room is in `arch` (the end for a new one).
fn guard_floor_height(arch: &cadcraft_doc::arch::ArchModel, index: usize, room: &Room) -> Result<()> {
    cadcraft_arch::floor::check(arch, room).map_err(|m| bad("room", m))?;
    if cadcraft_arch::floor::room_offset(room) <= 0.0 {
        return Ok(());
    }
    let mut after = arch.clone();
    match after.rooms.get_mut(index) {
        Some(r) => *r = room.clone(),
        None => after.rooms.push(room.clone()),
    }
    guard_doors(arch, &after, "room")
}

/// Refuse a change from `before` to `after` that leaves a door standing on a floor too high for its wall.
pub(crate) fn guard_doors(before: &cadcraft_doc::arch::ArchModel, after: &cadcraft_doc::arch::ArchModel, cmd: &str) -> Result<()> {
    let over = cadcraft_arch::floor::doors_over_walls(after);
    if over.is_empty() {
        return Ok(());
    }
    let was = cadcraft_arch::floor::doors_over_walls(before);
    match over.iter().find(|id| !was.contains(id)) {
        Some(id) => Err(bad(cmd, format!("on its floor, door {} would reach over the top of its wall", cadcraft_doc::arch::opening_label(*id)))),
        None => Ok(()),
    }
}

/// Refuse a door that would reach over the top of its wall from the floor it stands on.
pub(crate) fn guard_door(arch: &cadcraft_doc::arch::ArchModel, o: &cadcraft_doc::arch::Opening, cmd: &str) -> Result<()> {
    if cadcraft_arch::floor::over_its_wall(arch, o) {
        return Err(bad(cmd, "on the raised floor beside it, the door would reach over the top of its wall: make it lower"));
    }
    Ok(())
}

/// The ceiling-hung items of the levels below `level`.
fn seated_below(arch: &cadcraft_doc::arch::ArchModel, level: u32) -> Vec<ArchId> {
    let z = cadcraft_arch::floor::level_floor(arch, level);
    arch.levels.iter().filter(|l| l.elevation < z).flat_map(|l| seated_ceiling_items(arch, l.index)).collect()
}

/// The ceiling stack as reply JSON: `[{name, material, thickness}]`, `material` null for an air gap.
pub(crate) fn ceiling_stack_json(stack: &[CeilingLayer]) -> Value {
    Value::Array(stack.iter().map(|l| json!({ "name": l.name, "material": l.material, "thickness": l.thickness })).collect())
}

/// Refuse a flat ceiling on `room` above the roof underside over it (no-op for a vaulted room or
/// one without a ceiling).
fn guard_flat_ceiling(arch: &cadcraft_doc::arch::ArchModel, room: &Room) -> Result<()> {
    if room.flat_ceiling
        && let Some(z) = flat_ceiling_z_with(room, arch.level(room.level))
    {
        vault::check_flat_ceiling(arch, room, z).map_err(|m| bad("room", m))?;
    }
    Ok(())
}

/// Run the `room` command from JSON parameters. Never opens a dialog.
fn run_room(s: &mut Session, p: &Value) -> Result<Value> {
    // If a level is requested but the model has no levels yet, make sure the
    // ground level exists so `find_room_level` can resolve index 0. This runs
    // before the edit path and never commits on its own (no `touch_arch`), so a
    // refused call leaves no undo step.
    if p.get("level").is_some_and(|v| !v.is_null()) && s.doc().is_ok_and(|d| d.arch.levels.is_empty()) {
        let d = s.doc_mut()?;
        d.arch.ensure_ground_level();
    }

    // --- Edit path: modify an existing room by `id`. Every field is validated
    // before the model is written (on a copy of the room, read through `doc()`, so a
    // refusal leaves no undo step), only present fields are touched, and the arch
    // revision is touched exactly once. ---
    if let Some(id_val) = p.get("id") {
        let label = id_val.to_string();
        let id = parse_room_id("room", id_val)?;
        let name = str_param(p, "name").map(|t| t.to_string());
        let room_type = match str_param(p, "type") {
            None => None,
            Some(t) => match parse_room_type(t) {
                Some(rt) => Some(rt),
                None => return Err(bad("room", format!("unknown room type `{t}`"))),
            },
        };
        let ceiling = edit_height_param(p, "ceiling")?;
        let floor = if p.get("floor").is_some() { Some(floor_param(p)?) } else { None };
        let flat = flat_ceiling_param(p)?;
        let ceiling_stack = ceiling_stack_param(p)?;

        let (idx, edited, seated) = {
            let arch = &s.doc()?.arch;
            let idx = arch.room_index(id).ok_or_else(|| bad("room", format!("no such room `{label}`")))?;
            let stored = arch.rooms.get(idx).ok_or_else(|| bad("room", format!("no such room `{label}`")))?;
            if name.is_none() && room_type.is_none() && ceiling.is_none() && floor.is_none() && flat.is_none() && ceiling_stack.is_none() {
                return Err(bad("room", "nothing to change"));
            }
            let mut edited = stored.clone();
            if let Some(n) = name {
                edited.name = n;
            }
            if let Some(rt) = room_type {
                if rt != edited.room_type {
                    edited.floor_finish = None;
                }
                edited.room_type = rt;
            }
            if let Some(c) = ceiling {
                edited.ceiling_height = c;
            }
            if let Some(f) = floor {
                edited.floor_height = f;
            }
            if let Some(f) = flat {
                edited.flat_ceiling = f;
            }
            if let Some(st) = ceiling_stack {
                edited.ceiling_stack = st;
            }
            // Only an edit that raises a flat ceiling is checked against the roof (turning
            // `flatCeiling` on, a ceiling above the stored one, or a ceiling where the stored
            // room had none), so a ceiling a roof edit left above the underside can still be
            // renamed or lowered.
            let new_z = if edited.flat_ceiling { flat_ceiling_z_with(&edited, arch.level(edited.level)) } else { None };
            if let Some(z) = new_z {
                let old_z = flat_ceiling_z_with(stored, arch.level(stored.level));
                let raises = !stored.flat_ceiling || old_z.is_none_or(|o| z > o + 1e-9);
                if raises {
                    vault::check_flat_ceiling(arch, &edited, z).map_err(|m| bad("room", m))?;
                }
            }
            // An edit that touches neither the floor nor the ceiling is not checked, so a room can
            // always be renamed.
            if floor.is_some() || ceiling.is_some() || edited.ceiling_stack != stored.ceiling_stack {
                guard_floor_height(arch, idx, &edited)?;
            }
            let mut seated = seated_ceiling_items(arch, edited.level);
            if floor.is_some() {
                seated.extend(seated_below(arch, edited.level));
            }
            (idx, edited, seated)
        };

        let d = s.doc_mut()?;
        if let Some(r) = d.arch.rooms.get_mut(idx) {
            *r = edited;
        }
        cadcraft_arch::area::refresh_areas(&mut d.arch);
        reseat(&mut d.arch, &seated);
        d.touch_arch();

        let room = d.arch.rooms.get(idx).ok_or_else(|| bad("room", format!("no such room `{label}`")))?;
        return Ok(json!({
            "id": format!("r{}", id.0),
            "name": room.name,
            "type": room_type_key(room.room_type),
            "interiorArea": room.interior_area,
            "standardArea": room.standard_area,
            "flatCeiling": room.flat_ceiling,
            "ceilingStack": ceiling_stack_json(&room.ceiling_stack),
        }));
    }

    let d = s.doc()?;
    let arch = &d.arch;

    // --- Points: required, distinct, explicitly closed, >= 4, finite, simple,
    // CCW-normalised, finite area above MIN_ROOM_AREA ---
    let pts = points_param(p, "points").ok_or_else(|| bad("room", "`points` [[x,y],...] (closed ring, 4 or more) is required"))?;
    let pts = distinct_points(&pts);
    // The ring must be explicitly closed: the last point repeats the first.
    if pts.len() < 2 || !pts[pts.len() - 1].near(pts[0], 1e-6) {
        return Err(bad("room", "points must be a closed ring: repeat the first point at the end"));
    }
    // Drop the trailing duplicate.
    let ring: Vec<Vec2> = pts[..pts.len() - 1].to_vec();
    if ring.len() < 4 {
        return Err(bad("room", "`points` [[x,y],...] must have 4 or more distinct points"));
    }
    for pt in &ring {
        if !pt.is_finite() {
            return Err(bad("room", "non-finite coordinate in `points`"));
        }
    }
    if !is_simple(&ring) {
        return Err(bad("room", "`points` do not form a simple polygon (self-intersecting or zero area)"));
    }
    let ring = ensure_ccw(&ring);
    // Reject non-finite or too-small areas (e.g. 1e308 corners).
    let area = ring_area(&ring);
    if !area.is_finite() || area < MIN_ROOM_AREA {
        return Err(bad("room", "`points` do not enclose a valid room area"));
    }

    // --- Level: name or index, else 0; unknown is an error, never a silent default ---
    // A string is a level name or an index string; a bare JSON number is an index, resolved the same way (a fraction,
    // a negative number or an index past the last level is unknown). Anything else is malformed, not "absent".
    let level = match p.get("level") {
        None => 0,
        Some(Value::Null) => 0,
        Some(Value::String(n)) => find_room_level(arch, n)?,
        Some(Value::Number(n)) => find_room_level(arch, &n.to_string())?,
        Some(other) => return Err(bad("room", format!("`level` must be a level name or index, got `{other}`"))),
    };

    // --- Type: known names only; unknown is refused, absent is Other ---
    let room_type = match str_param(p, "type") {
        None => RoomType::default(),
        Some(t) => match parse_room_type(t) {
            Some(rt) => rt,
            None => return Err(bad("room", format!("unknown room type `{t}`"))),
        },
    };

    // --- Ceiling: optional, positive, finite (refused otherwise); floor: optional, finite ---
    let ceiling = size_param("room", p, "ceiling", false)?;
    let floor = floor_param(p)?;
    let flat_ceiling = flat_ceiling_param(p)?.unwrap_or(true);
    let ceiling_stack = ceiling_stack_param(p)?.unwrap_or_default();

    // --- Name ---
    let name = str_param(p, "name").map(|s| s.to_string()).unwrap_or_default();

    // --- Areas ---
    let interior_area = region_area(&ring, &[]);

    // --- Cap, then build and push (all checks above ran before touching the model) ---
    if d.arch.rooms.len() >= MAX_ROOMS {
        return Err(bad("room", "room limit reached"));
    }
    // The standard area is measured against the surrounding walls, so the room must
    // first sit in the model. `standard_area` only reads `arch`; that immutable
    // borrow ends before `push_room` mutates the drawing.
    let mut room = Room {
        name,
        room_type,
        level: level as u32,
        polygon: ring,
        ceiling_height: ceiling,
        floor_height: floor,
        interior_area,
        standard_area: 0.0,
        flat_ceiling,
        ceiling_stack,
        ..Default::default()
    };
    let standard_area = cadcraft_arch::area::standard_area(arch, &room);
    room.standard_area = standard_area;
    guard_flat_ceiling(arch, &room)?;
    guard_floor_height(arch, arch.rooms.len(), &room)?;
    let stack_json = ceiling_stack_json(&room.ceiling_stack);
    let d = s.doc_mut()?;
    let room_level = room.level;
    let changes_below = room.room_type == RoomType::OpenBelow || cadcraft_arch::floor::room_offset(&room) < 0.0;
    let seated_before = if changes_below { seated_below(&d.arch, room_level) } else { Vec::new() };
    let new_poly = room.polygon.clone();
    let id = d.arch.push_room(room);
    if room_type == RoomType::OpenBelow {
        let Some(ip) = cadcraft_geom::region::interior_point(&new_poly) else {
            cadcraft_arch::area::refresh_areas(&mut d.arch);
            d.touch_arch();
            return Ok(json!({
                "id": format!("r{}", id.0),
                "handle": cadcraft_doc::arch::handle_json(cadcraft_arch::room_handle(id)),
                "type": room_type_key(room_type),
                "interiorArea": interior_area,
                "standardArea": standard_area,
                "flatCeiling": flat_ceiling,
                "ceilingStack": stack_json,
            }));
        };
        if let Some(host_idx) = d.arch.rooms.iter().position(|r| {
            r.id != id
                && r.level == room_level
                && r.room_type != RoomType::OpenBelow
                && r.polygon.len() >= 3
                && cadcraft_geom::point_in_polygon(&r.polygon, ip)
                && !r.holes.iter().any(|h| h.len() >= 3 && cadcraft_geom::point_in_polygon(h, ip))
        }) {
            let host = &mut d.arch.rooms[host_idx];
            if !host.holes.iter().any(|h| same_ring_vertices(h, &new_poly)) {
                host.holes.push(new_poly);
            }
        }
    }
    cadcraft_arch::area::refresh_areas(&mut d.arch);
    reseat(&mut d.arch, &seated_before);
    d.touch_arch();

    Ok(json!({
        "id": format!("r{}", id.0),
        "handle": cadcraft_doc::arch::handle_json(cadcraft_arch::room_handle(id)),
        "type": room_type_key(room_type),
        "interiorArea": interior_area,
        "standardArea": standard_area,
        "flatCeiling": flat_ceiling,
        "ceilingStack": stack_json,
    }))
}

/// Interactive `room` machine: collect points for a room polygon, then finish with the
/// `Close` keyword or an empty Enter. The machine delegates to the JSON `room` command
/// on finish so there is exactly one implementation path and one undo step.
pub struct RoomM {
    pts: Vec<Vec2>,
    base: Option<Vec2>,
}

impl Default for RoomM {
    fn default() -> Self {
        Self { pts: Vec::new(), base: None }
    }
}

impl Interactive for RoomM {
    fn name(&self) -> &'static str {
        "room"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = if self.pts.is_empty() { "Specify start point:".to_string() } else { "Specify next point or [Close]:".to_string() };
        let keywords = if self.pts.is_empty() { Vec::new() } else { vec!["Close".to_string()] };
        Prompt {
            message,
            keywords,
            default: None,
            accept: Accept::POINT,
            base: self.base,
            corner: false,
            xy: false,
            grip: None,
            picker: None,
            distance: false,
            deferred: false,
            raw: false,
            picks_one: false,
            takes_block: false,
            angle: false,
            factor: true,
            factor_size: None,
            factor_unit: None,
            displacement: false,
            quoted_names: false,
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let closes = match i {
            Input::Enter => true,
            Input::Keyword(_) => true,
            Input::Text(ref txt) => {
                let l = txt.trim().to_ascii_lowercase();
                l.is_empty() || l == "close"
            }
            _ => false,
        };
        if closes {
            // Fewer than 3 points: re-prompt instead of erroring (never a model change).
            if self.pts.len() < 3 {
                return Ok(Step::Continue);
            }
            let params = self.build_params(s);
            return s.execute("room", &params).map(|_| Step::Done);
        }
        match i {
            Input::Point(pt) => {
                if !pt.is_finite() {
                    return Ok(Step::Continue);
                }
                self.pts.push(pt);
                self.base = Some(pt);
                Ok(Step::Continue)
            }
            Input::Cancel => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
}

impl RoomM {
    /// Build the JSON parameter object the JSON `room` command accepts. Only the fields the
    /// interactive form set (points) are emitted.
    fn build_params(&self, s: &Session) -> Value {
        // Enter and Close close the outline themselves; a last click on the first corner (as near
        // as a person clicks) is that corner.
        let mut pts = self.pts.clone();
        if let (Some(first), Some(last)) = (pts.first().copied(), pts.last().copied()) {
            if pts.len() > 3 && last.dist(first) <= CLOSE_DISTANCE {
                pts.pop();
            }
            pts.push(first);
        }
        let points: Vec<Value> = pts.iter().map(|p| json!([p.x, p.y])).collect();
        let mut p = json!({ "points": points });
        // The room goes on the level the plan shows (`plan_level`), when one is shown.
        if let Some(lv) = s.doc().ok().and_then(|d| d.arch.plan_level) {
            p["level"] = json!(lv);
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_doc::arch::RoomType;
    use serde_json::json;

    fn new_session() -> Session {
        Session::new()
    }

    #[test]
    fn enter_and_close_finish_the_outline() {
        for (last, answer) in [(None, Input::Enter), (None, Input::Keyword("Close".into())), (Some((0.02, -0.03)), Input::Enter)] {
            let mut s = new_session();
            s.start("room").unwrap();
            for (x, y) in [(0.0, 0.0), (3.0, 0.0), (3.0, 3.0), (0.0, 3.0)].into_iter().chain(last) {
                s.input(Input::Point(Vec2::new(x, y))).unwrap();
            }
            s.input(answer).unwrap();
            let rooms = s.doc().unwrap().arch.rooms.clone();
            assert_eq!(rooms.len(), 1);
            assert_eq!(rooms[0].polygon.len(), 4);
            assert!((rooms[0].interior_area - 9.0).abs() < 1e-9);
        }
    }

    /// A 3 x 3 m closed square (area 9.0).
    fn square_points() -> Value {
        json!([[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0], [0.0, 0.0]])
    }

    #[test]
    fn room_command_creates_a_room() {
        let mut s = new_session();
        let before = s.doc().unwrap().arch.rooms.len();
        let p = json!({ "points": square_points() });
        let r = s.execute("room", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.rooms.len(), before + 1);
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(r["interiorArea"].as_f64().unwrap(), 9.0);
        assert_eq!(r["standardArea"].as_f64().unwrap(), 9.0);
        assert_eq!(r["handle"], "a0010000");
        assert_eq!(d.arch.room(d.arch.rooms.last().unwrap().id).unwrap().polygon.len(), 4);
        assert_eq!(d.arch.room(d.arch.rooms.last().unwrap().id).unwrap().level, 0);
        assert_eq!(d.arch.room(d.arch.rooms.last().unwrap().id).unwrap().room_type, RoomType::Other);
    }

    /// A square house on level 0 and an identical square on level 1, with level 1 shown.
    fn two_level_square() -> Session {
        let mut s = new_session();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        s.execute("wall", &json!({ "points": ring, "thickness": 0.2, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": ring, "thickness": 0.2, "exterior": true, "level": 1 })).unwrap();
        s.doc_mut().unwrap().arch.plan_level = Some(1);
        s
    }

    /// The room tool places the room on the level the plan shows (`plan_level`), not always level 0.
    #[test]
    fn room_tool_draws_on_the_shown_level() {
        let mut s = two_level_square();
        // Click a closed square and close the room.
        assert!(s.start("room").is_ok());
        for p in [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0], [0.0, 0.0]] {
            assert!(s.input(Input::Point(Vec2::new(p[0], p[1]))).is_ok());
        }
        assert!(s.input(Input::Enter).is_ok());
        assert_eq!(s.doc().unwrap().arch.rooms[0].level, 1);
    }

    #[test]
    fn room_open_below_cuts_a_hole_in_its_level_room() {
        let mut s = new_session();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
                "level": 1,
                "thickness": 0.2,
                "height": 2.4,
                "exterior": true,
            }),
        )
        .unwrap();
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        let host_id = s.doc().unwrap().arch.rooms[0].id;
        s.execute(
            "room",
            &json!({
                "points": [[1.5, 1.5], [2.5, 1.5], [2.5, 4.8], [1.5, 4.8], [1.5, 1.5]],
                "type": "openBelow",
                "level": "Level 2",
            }),
        )
        .unwrap();
        let d = s.doc().unwrap();
        let open_id = d.arch.rooms.iter().find(|r| r.room_type == RoomType::OpenBelow).unwrap().id;
        let host = d.arch.rooms.iter().find(|r| r.id == host_id).unwrap();
        assert_eq!(host.holes.len(), 1);
        assert_eq!(host.holes[0].len(), 4);
        assert!(host.holes.iter().any(|hole| same_ring_vertices(hole, &d.arch.room(open_id).unwrap().polygon)));
    }

    /// An Open Below room with no host room on its level is created but cuts no hole.
    #[test]
    fn room_open_below_with_no_host_room() {
        let mut s = new_session();
        // No walls at all — no host room can exist.
        s.execute(
            "room",
            &json!({
                "points": [[1.5, 1.5], [2.5, 1.5], [2.5, 2.5], [1.5, 2.5], [1.5, 1.5]],
                "type": "openBelow",
            }),
        )
        .unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.rooms.len(), 1);
        assert_eq!(d.arch.rooms[0].room_type, RoomType::OpenBelow);
        assert!(d.arch.rooms.iter().all(|r| r.holes.is_empty()));
    }

    /// Two Open Below rooms on the same level each cut a hole in the host room.
    #[test]
    fn room_open_below_multiple_cut_holes() {
        let mut s = new_session();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
                "level": 1,
                "thickness": 0.2,
                "height": 2.4,
                "exterior": true,
            }),
        )
        .unwrap();
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        s.execute(
            "room",
            &json!({
                "points": [[1.5, 1.5], [2.5, 1.5], [2.5, 2.5], [1.5, 2.5], [1.5, 1.5]],
                "type": "openBelow",
                "level": "Level 2",
            }),
        )
        .unwrap();
        s.execute(
            "room",
            &json!({
                "points": [[6.0, 5.0], [7.0, 5.0], [7.0, 6.0], [6.0, 6.0], [6.0, 5.0]],
                "type": "openBelow",
                "level": "Level 2",
            }),
        )
        .unwrap();
        let d = s.doc().unwrap();
        let host = d.arch.rooms.iter().find(|r| r.level == 1 && r.room_type != RoomType::OpenBelow).unwrap();
        assert_eq!(host.holes.len(), 2);
    }

    /// Undoing an Open Below room creation removes the hole it cut.
    #[test]
    fn room_open_below_undo_removes_hole() {
        let mut s = new_session();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
                "level": 1,
                "thickness": 0.2,
                "height": 2.4,
                "exterior": true,
            }),
        )
        .unwrap();
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        s.execute(
            "room",
            &json!({
                "points": [[1.5, 1.5], [2.5, 1.5], [2.5, 2.5], [1.5, 2.5], [1.5, 1.5]],
                "type": "openBelow",
                "level": "Level 2",
            }),
        )
        .unwrap();
        {
            let d = s.doc().unwrap();
            let host = d.arch.rooms.iter().find(|r| r.level == 1 && r.room_type != RoomType::OpenBelow).unwrap();
            assert_eq!(host.holes.len(), 1);
        }
        s.undo().unwrap();
        let d = s.doc().unwrap();
        let host = d.arch.rooms.iter().find(|r| r.level == 1 && r.room_type != RoomType::OpenBelow).unwrap();
        assert_eq!(host.holes.len(), 0);
    }

    /// The new room types ("dining", "family", "entry", "laundry") parse and
    /// report by key; parsing is trim- and case-insensitive; "attic" is
    /// refused.
    #[test]
    fn new_room_types_parse() {
        let types = [("dining", RoomType::Dining), ("family", RoomType::Family), ("entry", RoomType::Entry), ("laundry", RoomType::Laundry)];
        for (input, want) in types {
            assert_eq!(parse_room_type(input), Some(want));
            assert_eq!(room_type_key(want), input);
            let mut s = new_session();
            let r = s.execute("room", &json!({ "points": square_points(), "type": input })).unwrap();
            assert_eq!(r["type"].as_str().unwrap(), input);
            assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, want);
        }
        // Trim + case-insensitive.
        assert_eq!(parse_room_type("DINING"), Some(RoomType::Dining));
        assert_eq!(parse_room_type(" dining "), Some(RoomType::Dining));
        let mut s = new_session();
        let r = s.execute("room", &json!({ "points": square_points(), "type": " dining " })).unwrap();
        assert_eq!(r["type"].as_str().unwrap(), "dining");
        assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, RoomType::Dining);
        // "attic" is refused.
        let mut s = new_session();
        let r = s.execute("room", &json!({ "points": square_points(), "type": "attic" }));
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    #[test]
    fn room_rejects_an_unknown_type() {
        let mut s = new_session();
        let p = json!({
            "points": square_points(),
            "type": "bogus",
        });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    #[test]
    fn room_rejects_an_unclosed_polygon() {
        // A self-intersecting "polygon" is not a valid closed region.
        let mut s = new_session();
        let p = json!({ "points": [[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]] });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);

        // And a 2-point "polygon" (after implicit closure) is also rejected.
        let p = json!({ "points": [[0.0, 0.0], [3.0, 0.0]] });
        assert!(s.execute("room", &p).is_err());
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    #[test]
    fn room_command_is_undoable() {
        let mut s = new_session();
        let before = s.doc().unwrap().arch.rooms.len();
        let p = json!({ "points": square_points() });
        let _ = s.execute("room", &p).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.len(), before + 1);
        assert_eq!(s.undo().unwrap(), Some("Room".to_string()));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), before);
    }

    #[test]
    fn room_command_never_panics_on_garbage() {
        let mut s = new_session();
        let garbage = [
            json!({}),
            json!({"points": "nope"}),
            json!({"points": []}),
            json!({"points": [[1.0, 1.0], [1.0, 1.0], [2.0, 2.0]]}),
            json!({"points": [[f64::NAN, 0.0], [1.0, 0.0], [1.0, 1.0]]}),
            json!({"points": [[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]]}),
            json!({"id": "r0"}),
            json!({"points": square_points(), "level": "nope"}),
            json!({"points": square_points(), "level": 7}),
        ];
        for g in garbage {
            let r = s.execute("room", &g);
            assert!(r.is_err(), "garbage `{g}` should be refused");
            assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
        }
    }

    /// Edit `type` on an existing room; the id is accepted, the response reports
    /// the lowerCamelCase type name, and untouched fields (name/area) are intact.
    #[test]
    fn room_edit_changes_the_type() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points(), "name": "Old" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, RoomType::Other);
        let r = s.execute("room", &json!({ "id": "r0", "type": "kitchen" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, RoomType::Kitchen);
        assert_eq!(s.doc().unwrap().arch.rooms[0].name, "Old");
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(r["type"].as_str().unwrap(), "kitchen");
        assert_eq!(r["name"].as_str().unwrap(), "Old");
        assert_eq!(r["interiorArea"].as_f64().unwrap(), 9.0);
    }

    #[test]
    fn type_change_clears_the_floor_finish() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        s.doc_mut().unwrap().arch.rooms[0].floor_finish = Some(cadcraft_doc::arch::Finish::Wood);
        s.execute("room", &json!({ "id": "r0", "type": "bath" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_finish, None);
    }

    #[test]
    fn same_type_keeps_it() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        s.doc_mut().unwrap().arch.rooms[0].floor_finish = Some(cadcraft_doc::arch::Finish::Tile);
        s.execute("room", &json!({ "id": "r0", "type": "other" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_finish, Some(cadcraft_doc::arch::Finish::Tile));
    }

    /// An unknown or malformed id is refused and the model is untouched.
    #[test]
    fn room_edit_rejects_unknown_id() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let r = s.execute("room", &json!({ "id": "r999", "type": "kitchen" }));
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        // Malformed / unparseable ids are also refused.
        for id in [json!("r"), json!("r-1"), json!("1e3"), json!(7.5), json!(-3), json!(true), json!(null)] {
            let r = s.execute("room", &json!({ "id": id, "type": "kitchen" }));
            assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        }
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 1);
        assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, RoomType::Other);
    }

    /// An unknown type is refused, never coerced to Other, and the room is
    /// otherwise untouched.
    #[test]
    fn room_edit_rejects_unknown_type() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let r = s.execute("room", &json!({ "id": "r0", "type": "not-a-type" }));
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, RoomType::Other);
    }

    /// A bad `ceiling` (zero, negative, non-number) is refused without mutating;
    /// a valid edit still lands afterwards.
    #[test]
    fn room_edit_rejects_a_bad_ceiling() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        for c in [json!(0.0), json!(-0.5), json!("tall"), json!(true)] {
            let r = s.execute("room", &json!({ "id": "r0", "ceiling": c }));
            assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
            assert_eq!(s.doc().unwrap().arch.rooms[0].ceiling_height, None);
        }
        // A valid edit still works after the rejections.
        let r = s.execute("room", &json!({ "id": "r0", "ceiling": 3.0 })).unwrap();
        assert_eq!(r["interiorArea"].as_f64().unwrap(), 9.0);
        assert_eq!(s.doc().unwrap().arch.rooms[0].ceiling_height, Some(3.0));
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_height, None);
    }

    /// An edit is a single undoable step: undo restores the pre-edit state of
    /// every field.
    #[test]
    fn room_edit_is_one_undo_step() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let _ = s.execute("room", &json!({ "id": "r0", "name": "Kitchen", "type": "kitchen", "ceiling": 3.0 })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].name, "Kitchen");
        // One undo brings us back to the created (pre-edit) state.
        assert_eq!(s.undo().unwrap(), Some("Room".to_string()));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 1);
        assert_eq!(s.doc().unwrap().arch.rooms[0].name, "");
        assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, RoomType::Other);
        assert_eq!(s.doc().unwrap().arch.rooms[0].ceiling_height, None);
    }

    /// The south room's standard area is measured against the host walls'
    /// reference lines (outer face for exterior, centre line for interior), so it
    /// exceeds the interior area.
    #[test]
    fn room_standard_area_follows_wall_reference_lines() {
        let mut s = new_session();

        // Phase-1 house: four exterior walls (thickness 0.2), two interior
        // walls (thickness 0.1, `exterior: false`).
        let ext: f64 = 0.2;
        for w in [
            json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": ext }),
            json!({ "points": [[10.0, 0.0], [10.0, 8.0]], "thickness": ext }),
            json!({ "points": [[10.0, 8.0], [0.0, 8.0]], "thickness": ext }),
            json!({ "points": [[0.0, 8.0], [0.0, 0.0]], "thickness": ext }),
            json!({ "points": [[0.0, 3.0], [10.0, 3.0]], "thickness": 0.1, "exterior": false }),
            json!({ "points": [[6.0, 3.0], [6.0, 8.0]], "thickness": 0.1, "exterior": false }),
        ] {
            let _ = s.execute("wall", &w).unwrap();
        }

        // The south room: 9.8 wide x 2.85 deep = 27.93 interior.
        let p = json!({
            "points": [[0.1, 0.1], [9.9, 0.1], [9.9, 2.95], [0.1, 2.95], [0.1, 0.1]],
        });
        let r = s.execute("room", &p).unwrap();
        assert!((r["interiorArea"].as_f64().unwrap() - 27.93).abs() < 1e-3);
        // Exterior faces pushed to -0.1 / 10.1, interior wall to its centre line
        // at y = 3.0 -> 10.2 x 3.1 = 31.62.
        assert!((r["standardArea"].as_f64().unwrap() - 31.62).abs() < 1e-3);
    }

    /// With no host walls the offset is degenerate, so the standard area falls
    /// back to the interior area.
    #[test]
    fn room_standard_area_falls_back_without_walls() {
        let mut s = new_session();
        let r = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let interior = r["interiorArea"].as_f64().unwrap();
        let standard = r["standardArea"].as_f64().unwrap();
        assert!((standard - interior).abs() < 1e-9);
        assert!((interior - 9.0).abs() < 1e-9);
    }

    /// Two rooms sharing an interior wall each get their standard area measured
    /// to the wall's centre line, not to each other. Uses the phase-1 house
    /// geometry with the documented reference values.
    #[test]
    fn room_standard_area_with_two_adjacent_rooms() {
        let mut s = new_session();

        // Phase-1 house walls
        let ext: f64 = 0.2;
        for w in [
            json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": ext }),
            json!({ "points": [[10.0, 0.0], [10.0, 8.0]], "thickness": ext }),
            json!({ "points": [[10.0, 8.0], [0.0, 8.0]], "thickness": ext }),
            json!({ "points": [[0.0, 8.0], [0.0, 0.0]], "thickness": ext }),
            json!({ "points": [[0.0, 3.0], [10.0, 3.0]], "thickness": 0.1, "exterior": false }),
            json!({ "points": [[6.0, 3.0], [6.0, 8.0]], "thickness": 0.1, "exterior": false }),
        ] {
            let _ = s.execute("wall", &w).unwrap();
        }

        // South room: interior 9.8 x 2.85 = 27.93, standard 10.2 x 3.1 = 31.62
        let south = s
            .execute(
                "room",
                &json!({
                    "points": [[0.1, 0.1], [9.9, 0.1], [9.9, 2.95], [0.1, 2.95], [0.1, 0.1]],
                }),
            )
            .unwrap();
        assert!((south["interiorArea"].as_f64().unwrap() - 27.93).abs() < 1e-3);
        assert!((south["standardArea"].as_f64().unwrap() - 31.62).abs() < 1e-3);

        // North-west room: interior 5.85 x 4.85 = 28.3725, standard 6.1 x 5.1 = 31.11
        let nw = s
            .execute(
                "room",
                &json!({
                    "points": [[0.1, 3.05], [5.95, 3.05], [5.95, 7.9], [0.1, 7.9], [0.1, 3.05]],
                }),
            )
            .unwrap();
        assert!((nw["interiorArea"].as_f64().unwrap() - 28.3725).abs() < 1e-3);
        assert!((nw["standardArea"].as_f64().unwrap() - 31.11).abs() < 1e-3);
    }

    /// The standard area is always at least as large as the interior area,
    /// because it is measured to the walls' reference lines which lie outside
    /// (or on) the room's inner edges.
    #[test]
    fn room_standard_area_is_at_least_interior_area() {
        let mut s = new_session();

        // A room with walls on all four sides
        for w in [
            json!({ "points": [[0.0, 0.0], [5.0, 0.0]], "thickness": 0.2 }),
            json!({ "points": [[5.0, 0.0], [5.0, 4.0]], "thickness": 0.2 }),
            json!({ "points": [[5.0, 4.0], [0.0, 4.0]], "thickness": 0.2 }),
            json!({ "points": [[0.0, 4.0], [0.0, 0.0]], "thickness": 0.2 }),
        ] {
            let _ = s.execute("wall", &w).unwrap();
        }

        let r = s
            .execute(
                "room",
                &json!({
                    "points": [[0.1, 0.1], [4.9, 0.1], [4.9, 3.9], [0.1, 3.9], [0.1, 0.1]],
                }),
            )
            .unwrap();

        let interior = r["interiorArea"].as_f64().unwrap();
        let standard = r["standardArea"].as_f64().unwrap();
        assert!(standard >= interior - 1e-9, "standard {} < interior {}", standard, interior);
    }

    /// Editing a room's type (which triggers `refresh_areas`) does not change
    /// its standard area, confirming the create and edit paths agree on the
    /// computed value.
    #[test]
    fn room_standard_area_unchanged_by_type_edit() {
        let mut s = new_session();

        let _ = s
            .execute(
                "room",
                &json!({
                    "points": square_points(),
                    "name": "Test",
                }),
            )
            .unwrap();

        let before = s.doc().unwrap().arch.rooms[0].standard_area;

        let _ = s
            .execute(
                "room",
                &json!({
                    "id": "r0",
                    "type": "kitchen",
                }),
            )
            .unwrap();

        let after = s.doc().unwrap().arch.rooms[0].standard_area;
        assert!((before - after).abs() < 1e-9, "standard area changed from {} to {}", before, after);
    }

    /// A non-closed point list (3 points, last != first) is refused with the
    /// explicit-closure error, and the model is untouched.
    #[test]
    fn room_requires_an_explicitly_closed_ring() {
        let mut s = new_session();
        // Three points that form a triangle without repeating the first at the end.
        let p = json!({ "points": [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]] });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// A closed triangle (4 points, last == first) only yields 3 distinct
    /// vertices after dropping the duplicate, so it is refused.
    #[test]
    fn room_rejects_a_closed_triangle() {
        let mut s = new_session();
        // Closed triangle: 4 points where the last repeats the first.
        let p = json!({ "points": [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]] });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// Coordinates of magnitude 1e308 make the area computation overflow to
    /// infinity; such a ring is refused before any model write.
    #[test]
    fn room_rejects_non_finite_area() {
        let mut s = new_session();
        let big = 1e308f64;
        let p = json!({
            "points": [[0.0, 0.0], [big, 0.0], [big, big], [0.0, big], [0.0, 0.0]],
        });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// The new explicit-closure requirement still accepts a valid closed
    /// rectangle, so normal creation continues to work.
    #[test]
    fn room_create_still_accepts_a_closed_rectangle() {
        let mut s = new_session();
        let p = json!({
            "points": [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0], [0.0, 0.0]],
        });
        let r = s.execute("room", &p).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 1);
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(r["interiorArea"].as_f64().unwrap(), 9.0);
        assert_eq!(r["standardArea"].as_f64().unwrap(), 9.0);
    }

    /// `room` create path stores both interior and standard areas on the model.
    #[test]
    fn room_create_stores_areas() {
        let mut s = new_session();
        let p = json!({ "points": square_points() });
        let r = s.execute("room", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.rooms.len(), 1);
        assert!(d.arch.rooms[0].interior_area > 0.0, "stored interior_area should be > 0");
        assert!(d.arch.rooms[0].standard_area > 0.0, "stored standard_area should be > 0");
        assert!((d.arch.rooms[0].interior_area - r["interiorArea"].as_f64().unwrap()).abs() < 1e-9);
        assert!((d.arch.rooms[0].standard_area - r["standardArea"].as_f64().unwrap()).abs() < 1e-9);
    }

    /// `room` edit path refreshes stored areas via `refresh_areas`.
    #[test]
    fn room_edit_refreshes_stored_areas() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let _ = s
            .execute(
                "wall",
                &json!({
                    "points": [[0.0, -0.1], [3.0, -0.1]],
                    "thickness": 0.2,
                    "exterior": true,
                }),
            )
            .unwrap();
        let r = s.execute("room", &json!({ "id": "r0", "name": "Test" })).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.rooms[0].standard_area > 0.0, "stored standard_area should be > 0 after refresh, got {}", d.arch.rooms[0].standard_area);
        assert!(
            (d.arch.rooms[0].standard_area - r["standardArea"].as_f64().unwrap()).abs() < 1e-9,
            "stored standard_area should match the reported standardArea"
        );
    }

    /// A closed ring with area below MIN_ROOM_AREA (0.05) is refused.
    #[test]
    fn room_rejects_tiny_room_below_min_area() {
        let mut s = new_session();
        // 0.1 x 0.1 m square = 0.01 m², below MIN_ROOM_AREA of 0.05.
        let p = json!({
            "points": [[0.0, 0.0], [0.1, 0.0], [0.1, 0.1], [0.0, 0.1], [0.0, 0.0]],
        });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// A closed ring with a NaN coordinate is refused.
    #[test]
    fn room_rejects_nan_in_closed_ring() {
        let mut s = new_session();
        let p = json!({
            "points": [[f64::NAN, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0], [0.0, 0.0]],
        });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// A closed ring with an infinity coordinate is refused.
    #[test]
    fn room_rejects_infinity_in_closed_ring() {
        let mut s = new_session();
        let p = json!({
            "points": [[f64::INFINITY, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0], [0.0, 0.0]],
        });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// A bare JSON number that is not a level index (a fraction, a negative number, one past the last level) is
    /// refused, and nothing is drawn. (Until phase 16 every bare number was refused; an integer index is accepted now,
    /// as `stair`, `tray`, `soffit` and `roomdetect` accept it: phase-16 check 16 draws `room {"level": 1}`.)
    #[test]
    fn room_rejects_level_as_bare_number() {
        let mut s = new_session();
        for bad in [json!(1.5), json!(-1), json!(1)] {
            let p = json!({ "points": square_points(), "level": bad });
            let r = s.execute("room", &p);
            assert!(r.is_err(), "level {bad} is refused on a one-level drawing: {r:?}");
        }
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// An integer `level` is the level's index, as `level: "1"` is; the room is drawn on that level.
    #[test]
    fn room_accepts_level_as_integer_index() {
        let mut s = new_session();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let r = s.execute("room", &json!({ "points": square_points(), "level": 1 })).unwrap();
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 1);
        assert_eq!(s.doc().unwrap().arch.rooms[0].level, 1);
    }

    /// `level: 0` on a one-level drawing is index 0 and creates the room there.
    #[test]
    fn room_level_zero_is_index_zero() {
        let mut s = new_session();
        let r = s.execute("room", &json!({ "points": square_points(), "level": 0 })).unwrap();
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(s.doc().unwrap().arch.rooms[0].level, 0);
    }

    /// A float with an integer value (`level: 1.0`) resolves to that index, as `1` does.
    #[test]
    fn room_level_float_with_integer_value() {
        let mut s = new_session();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let r = s.execute("room", &json!({ "points": square_points(), "level": 1.0 })).unwrap();
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(s.doc().unwrap().arch.rooms[0].level, 1);
    }

    /// Scientific notation (`level: 1e0`) is an integer value and resolves to that index.
    #[test]
    fn room_level_scientific_notation() {
        let mut s = new_session();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let r = s.execute("room", &json!({ "points": square_points(), "level": 1e0 })).unwrap();
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(s.doc().unwrap().arch.rooms[0].level, 1);
    }

    /// An integer past the last level (`level: 99`) is refused, nothing is drawn.
    #[test]
    fn room_level_out_of_range_integer() {
        let mut s = new_session();
        let r = s.execute("room", &json!({ "points": square_points(), "level": 99 }));
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// Non-number, non-string `level` values (`true`, `[]`, `{}`) are refused.
    #[test]
    fn room_level_non_number_non_string() {
        let mut s = new_session();
        for bad in [json!(true), json!([0]), json!({ "index": 0 })] {
            let p = json!({ "points": square_points(), "level": bad });
            let r = s.execute("room", &p);
            assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })), "{bad}: {r:?}");
        }
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// `level: null` is treated as absent and defaults to level 0.
    #[test]
    fn room_accepts_level_as_null() {
        let mut s = new_session();
        let p = json!({
            "points": square_points(),
            "level": null,
        });
        let r = s.execute("room", &p).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 1);
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(s.doc().unwrap().arch.rooms[0].level, 0);
    }

    /// A rectangle with an extra collinear point on one edge is accepted
    /// (still a simple polygon).
    #[test]
    fn room_accepts_collinear_extra_point() {
        let mut s = new_session();
        // Rectangle with an extra point at (1.5, 0) on the bottom edge.
        let p = json!({
            "points": [[0.0, 0.0], [1.5, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0], [0.0, 0.0]],
        });
        let r = s.execute("room", &p).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 1);
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(r["interiorArea"].as_f64().unwrap(), 9.0);
    }

    /// All points collinear (zero area) is refused.
    #[test]
    fn room_rejects_collinear_degenerate_polygon() {
        let mut s = new_session();
        // Five points all on the x-axis, closed ring.
        let p = json!({
            "points": [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0], [0.0, 0.0]],
        });
        let r = s.execute("room", &p);
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    /// Consecutive duplicate points in the middle of the ring are handled
    /// by `distinct_points` and the room is created.
    #[test]
    fn room_accepts_consecutive_duplicate_points() {
        let mut s = new_session();
        // Duplicate (3.0, 0.0) in the middle.
        let p = json!({
            "points": [[0.0, 0.0], [3.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0], [0.0, 0.0]],
        });
        let r = s.execute("room", &p).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 1);
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert_eq!(r["interiorArea"].as_f64().unwrap(), 9.0);
    }

    /// Editing multiple fields at once (name, type, ceiling, floor) applies all
    /// of them in a single undo step.
    #[test]
    fn room_edit_multiple_fields_at_once() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let r = s
            .execute(
                "room",
                &json!({
                    "id": "r0",
                    "name": "Master Bedroom",
                    "type": "bedroom",
                    "ceiling": 3.2,
                    "floor": 0.15,
                }),
            )
            .unwrap();
        let room = &s.doc().unwrap().arch.rooms[0];
        assert_eq!(room.name, "Master Bedroom");
        assert_eq!(room.room_type, RoomType::Bedroom);
        assert_eq!(room.ceiling_height, Some(3.2));
        assert_eq!(room.floor_height, Some(0.15));
        assert_eq!(r["name"].as_str().unwrap(), "Master Bedroom");
        assert_eq!(r["type"].as_str().unwrap(), "bedroom");
    }

    /// The edit path accepts a plain numeric id (no "r" prefix) and an
    /// uppercase "R" prefix.
    #[test]
    fn room_edit_accepts_numeric_and_uppercase_ids() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        // Plain number.
        let r = s.execute("room", &json!({ "id": 0, "name": "By number" })).unwrap();
        assert_eq!(r["name"].as_str().unwrap(), "By number");
        // Uppercase R prefix.
        let r = s.execute("room", &json!({ "id": "R0", "name": "By uppercase" })).unwrap();
        assert_eq!(r["name"].as_str().unwrap(), "By uppercase");
        // String without r prefix.
        let r = s.execute("room", &json!({ "id": "0", "name": "By string" })).unwrap();
        assert_eq!(r["name"].as_str().unwrap(), "By string");
    }

    /// An edit with an id but no other fields is refused as "nothing to change"
    /// and leaves the model untouched.
    #[test]
    fn room_edit_rejects_nothing_to_change() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let r = s.execute("room", &json!({ "id": "r0" }));
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.rooms[0].name, "");
    }

    /// The edit path takes a floor above, at or below the level's, and refuses anything that is
    /// not a height in range.
    #[test]
    fn room_edit_rejects_a_bad_floor() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        for f in [json!(-3.1), json!(3.1), json!(2.4), json!("thick"), json!(true)] {
            let r = s.execute("room", &json!({ "id": "r0", "floor": f }));
            assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
            assert_eq!(s.doc().unwrap().arch.rooms[0].floor_height, None);
        }
        for f in [0.0, -1.0] {
            s.execute("room", &json!({ "id": "r0", "floor": f })).unwrap();
            assert_eq!(s.doc().unwrap().arch.rooms[0].floor_height, Some(f));
        }
        let r = s.execute("room", &json!({ "id": "r0", "floor": 0.2 })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_height, Some(0.2));
        assert_eq!(r["interiorArea"].as_f64().unwrap(), 9.0);
    }

    fn refusal(s: &mut Session, p: Value) -> String {
        let before = s.doc().unwrap().arch.clone();
        let e = s.execute("room", &p).unwrap_err().to_string();
        assert_eq!(s.doc().unwrap().arch, before, "a refused edit changes nothing");
        e
    }

    /// A 10 x 4 m house: a living room (r0) and a kitchen (r1) with a door (o0) between them.
    fn two_room_house() -> Session {
        let mut s = new_session();
        s.execute("wall", &json!({ "points": [[0, 0], [10, 0], [10, 4], [0, 4], [0, 0]], "thickness": 0.2, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": [[5, 0], [5, 4]], "thickness": 0.1 })).unwrap();
        s.execute("door", &json!({ "wall": "w4", "offset": 2, "width": 0.9, "height": 2.0 })).unwrap();
        for (name, x0, x1) in [("Living", 0.1, 4.95), ("Kitchen", 5.05, 9.9)] {
            let points = json!([[x0, 0.1], [x1, 0.1], [x1, 3.9], [x0, 3.9], [x0, 0.1]]);
            s.execute("room", &json!({ "points": points, "name": name })).unwrap();
        }
        s
    }

    #[test]
    fn a_sunken_room_builds_lower_and_one_undo_brings_it_back() {
        let mut s = two_room_house();
        let digest = |s: &Session| cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch).digest();
        let level = digest(&s);
        s.execute("room", &json!({ "id": "r0", "floor": -0.4 })).unwrap();
        assert!(cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch).bounds.min[2] < -0.69, "the slab goes down");
        let row = s.execute("arch.inspect", &json!({ "rooms": true })).unwrap();
        assert_eq!(row["rooms"][0]["floorHeight"], -0.4);
        assert!(row["rooms"][1].get("floorHeight").is_none());
        s.undo().unwrap();
        assert_eq!(digest(&s), level);
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_height, None);
        // A new room takes a height below the level's floor too.
        let ring = json!([[20, 0], [24, 0], [24, 4], [20, 4], [20, 0]]);
        s.execute("room", &json!({ "points": ring, "type": "garage", "floor": -0.15 })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.last().unwrap().floor_height, Some(-0.15));
    }

    #[test]
    fn a_floor_height_that_cannot_be_built_is_refused_with_the_reason() {
        let mut s = two_room_house();
        let e = refusal(&mut s, json!({ "id": "r0", "floor": 2.4 }));
        assert!(e.contains("must be below the room's ceiling at 2.40 m"), "{e}");
        let e = refusal(&mut s, json!({ "id": "r0", "floor": -3.5 }));
        assert!(e.contains("from -3 to 3 m"), "{e}");
        let e = refusal(&mut s, json!({ "id": "r0", "floor": "deep" }));
        assert!(e.contains("negative for a sunken room"), "{e}");
        let e = refusal(&mut s, json!({ "id": "r0", "type": "deck", "floor": -0.2 }));
        assert!(e.contains("no floor height of their own"), "{e}");
        // 2.0 m of door and its allowance fit a 2.7 m wall on a floor 0.2 up, not on one 0.8 up.
        let e = refusal(&mut s, json!({ "id": "r0", "floor": 0.8 }));
        assert!(e.contains("door o0 would reach over the top of its wall"), "{e}");
        s.execute("room", &json!({ "id": "r0", "floor": 0.2 })).unwrap();
        // The ceiling cannot come down to the floor either, and a rename is never checked.
        let e = refusal(&mut s, json!({ "id": "r0", "ceiling": 0.2 }));
        assert!(e.contains("must be below"), "{e}");
        // Nor can a door be made, moved or grown over its wall on that floor, or the ceiling come down on it.
        s.execute("room", &json!({ "id": "r0", "floor": 0.5 })).unwrap();
        let before = s.doc().unwrap().arch.clone();
        for (cmd, p) in
            [("door", json!({ "wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.2 })), ("opening.edit", json!({ "id": "o0", "height": 2.3 }))]
        {
            let e = s.execute(cmd, &p).unwrap_err().to_string();
            assert!(e.contains("over the top of its wall"), "{cmd}: {e}");
            assert_eq!(s.doc().unwrap().arch, before, "{cmd}");
        }
        s.execute("door", &json!({ "wall": "w0", "offset": 7.0, "width": 0.9, "height": 2.2 })).unwrap();
        let e = s.execute("arch.opening.move", &json!({ "opening": "o1", "offset": 2.0 })).unwrap_err().to_string();
        assert!(e.contains("over the top of its wall"), "{e}");
        s.doc_mut().unwrap().arch.rooms[0].floor_height = Some(9.0);
        s.execute("room", &json!({ "id": "r0", "name": "Hall" })).unwrap();
    }

    #[test]
    fn the_camera_and_the_counter_heights_follow_the_floor() {
        let mut s = two_room_house();
        s.execute("room", &json!({ "id": "r0", "floor": -0.4 })).unwrap();
        s.execute("cabinet", &json!({ "kind": "base", "at": [2.0, 3.9], "rotation": 180 })).unwrap();
        s.execute("cabinet", &json!({ "kind": "base", "at": [7.0, 3.9], "rotation": 180 })).unwrap();
        let out = s.execute("arch.inspect", &json!({ "cabinets": true })).unwrap();
        let top = |i: usize| out["cabinets"][i]["counterTop"].as_f64().unwrap();
        assert!((top(1) - top(0) - 0.4).abs() < 1e-9, "{} {}", top(0), top(1));
    }

    /// Editing a room's properties does not change its polygon, level, or holes.
    #[test]
    fn room_edit_preserves_geometry() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let before_polygon = s.doc().unwrap().arch.rooms[0].polygon.clone();
        let before_level = s.doc().unwrap().arch.rooms[0].level;
        let before_holes = s.doc().unwrap().arch.rooms[0].holes.clone();
        let _ = s
            .execute(
                "room",
                &json!({
                    "id": "r0",
                    "name": "Changed",
                    "type": "kitchen",
                    "ceiling": 2.8,
                    "floor": 0.1,
                }),
            )
            .unwrap();
        let after = &s.doc().unwrap().arch.rooms[0];
        assert_eq!(after.polygon, before_polygon);
        assert_eq!(after.level, before_level);
        assert_eq!(after.holes, before_holes);
        assert_eq!(after.name, "Changed");
        assert_eq!(after.room_type, RoomType::Kitchen);
    }

    /// An empty string is a valid room name on the edit path.
    #[test]
    fn room_edit_accepts_empty_name() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points(), "name": "Original" })).unwrap();
        let r = s.execute("room", &json!({ "id": "r0", "name": "" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].name, "");
        assert_eq!(r["name"].as_str().unwrap(), "");
    }

    /// Non-finite ceiling values (NaN, ±Infinity) are refused on the edit path.
    #[test]
    fn room_edit_rejects_non_finite_ceiling() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points(), "ceiling": 3.0 })).unwrap();
        // JSON has no NaN or infinity: `json!` turns them into null, which (phase 16) clears the
        // room's own ceiling height. Spelled-out non-numbers are refused and change nothing.
        for c in [json!("NaN"), json!("inf"), json!([1.0])] {
            let r = s.execute("room", &json!({ "id": "r0", "ceiling": c }));
            assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
            assert_eq!(s.doc().unwrap().arch.rooms[0].ceiling_height, Some(3.0));
        }
        for c in [json!(f64::NAN), json!(f64::INFINITY), json!(-f64::INFINITY)] {
            assert!(c.is_null());
            s.execute("room", &json!({ "id": "r0", "ceiling": c })).unwrap();
            assert_eq!(s.doc().unwrap().arch.rooms[0].ceiling_height, None);
        }
    }

    /// The edit path ignores `level` and `points` (they are create-only fields).
    #[test]
    fn room_edit_ignores_level_and_points() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        let before_polygon = s.doc().unwrap().arch.rooms[0].polygon.clone();
        let before_level = s.doc().unwrap().arch.rooms[0].level;
        let r = s
            .execute(
                "room",
                &json!({
                    "id": "r0",
                    "name": "Changed",
                    "level": "1",
                    "points": [[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0], [0.0, 0.0]],
                }),
            )
            .unwrap();
        let after = &s.doc().unwrap().arch.rooms[0];
        assert_eq!(after.name, "Changed");
        assert_eq!(after.level, before_level);
        assert_eq!(after.polygon, before_polygon);
        assert_eq!(r["name"].as_str().unwrap(), "Changed");
    }

    /// The phase-1 house's NE room alone: r0 = 6.05..9.9 x 3.05..7.9 on level 0.
    fn ne_room() -> Value {
        json!([[6.05, 3.05], [9.9, 3.05], [9.9, 7.9], [6.05, 7.9], [6.05, 3.05]])
    }

    fn suspended() -> Value {
        json!([
            {"name": "drywall", "material": "drywall", "thickness": 0.0127},
            {"name": "air", "material": null, "thickness": 0.2},
            {"material": "ceiling-tile", "thickness": 0.016}
        ])
    }

    #[test]
    fn room_accepts_flat_ceiling_and_stack() {
        let mut s = new_session();
        // Create with both keys.
        s.execute("room", &json!({ "points": ne_room(), "flatCeiling": false, "ceilingStack": suspended() })).unwrap();
        let r = s.doc().unwrap().arch.rooms[0].clone();
        assert!(!r.flat_ceiling);
        assert_eq!(r.ceiling_stack.len(), 3);
        assert_eq!(r.ceiling_stack[1].material, None);
        assert_eq!(r.ceiling_stack[2].name, "");
        assert_eq!(r.ceiling_stack[2].material.as_deref(), Some("ceiling-tile"));
        assert!((cadcraft_arch::ceiling::finished_ceiling_at(&s.doc().unwrap().arch, 0, Vec2::new(8.0, 5.0)).unwrap() - 2.1713).abs() < 1e-9);
        // Edit: a template name (case-insensitive) and the flag back on.
        s.execute("room", &json!({ "id": "r0", "ceilingStack": " NONE ", "flatCeiling": true })).unwrap();
        let r = s.doc().unwrap().arch.rooms[0].clone();
        assert!(r.flat_ceiling && r.ceiling_stack.is_empty());
        // Each key alone is a change.
        s.execute("room", &json!({ "id": "r0", "flatCeiling": false })).unwrap();
        assert!(!s.doc().unwrap().arch.rooms[0].flat_ceiling);
        s.execute("room", &json!({ "id": "r0", "ceilingStack": [{"material": "drywall", "thickness": 0.0127}] })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].ceiling_stack.len(), 1);
        // A fresh room is flat with no stack.
        s.execute("room", &json!({ "points": square_points() })).unwrap();
        let r = s.doc().unwrap().arch.rooms[1].clone();
        assert!(r.flat_ceiling && r.ceiling_stack.is_empty());
    }

    #[test]
    fn room_refuses_bad_ceiling_params() {
        let mut s = new_session();
        s.execute("room", &json!({ "points": ne_room() })).unwrap();
        let rooms_before = s.doc().unwrap().arch.rooms.clone();
        let nine: Vec<Value> = (0..9).map(|_| json!({"material": "drywall", "thickness": 0.01})).collect();
        let bad_flags = [json!("no"), json!(1), json!(null), json!([true])];
        let bad_stacks = [
            json!("plaster"),
            json!([{"material": "drywall", "thickness": -0.01}]),
            json!([{"material": null, "thickness": 0.1}]),
            json!([{"material": "drywall", "thickness": 1.5}]),
            json!(nine),
            json!({"material": "drywall"}),
            json!([{"thickness": 0.1}]),
            json!([{"material": 5, "thickness": 0.1}]),
            json!([{"material": "drywall", "thickness": "thin"}]),
            json!([{"material": "drywall"}]),
            json!([{"name": 3, "material": "drywall", "thickness": 0.1}]),
            json!(["drywall"]),
            json!(7),
            json!(null),
        ];
        for f in &bad_flags {
            for p in [json!({ "id": "r0", "flatCeiling": f }), json!({ "points": square_points(), "flatCeiling": f })] {
                let r = s.execute("room", &p);
                assert!(matches!(r, Err(EngineError::BadParams { .. })), "{p}: {r:?}");
            }
        }
        for st in &bad_stacks {
            for p in [json!({ "id": "r0", "ceilingStack": st }), json!({ "points": square_points(), "ceilingStack": st })] {
                let r = s.execute("room", &p);
                assert!(matches!(r, Err(EngineError::BadParams { .. })), "{p}: {r:?}");
            }
        }
        // An unknown template names the known ones.
        let e = s.execute("room", &json!({ "id": "r0", "ceilingStack": "plaster" })).unwrap_err().to_string();
        for n in cadcraft_arch::ceiling::stack::template_names() {
            assert!(e.contains(n), "{e}");
        }
        assert_eq!(s.doc().unwrap().arch.rooms, rooms_before, "refused edits change nothing");
    }

    #[test]
    fn room_edit_keeps_ceiling_when_absent() {
        let mut s = new_session();
        s.execute("room", &json!({ "points": square_points(), "ceiling": 3.0, "floor": 0.2 })).unwrap();
        for p in [json!({ "id": "r0", "name": "Hall" }), json!({ "id": "r0", "type": "bedroom" }), json!({ "id": "r0", "flatCeiling": false })] {
            s.execute("room", &p).unwrap();
            let r = &s.doc().unwrap().arch.rooms[0];
            assert_eq!((r.ceiling_height, r.floor_height), (Some(3.0), Some(0.2)), "{p}");
        }
        s.execute("room", &json!({ "id": "r0", "floor": 0.1 })).unwrap();
        let r = &s.doc().unwrap().arch.rooms[0];
        assert_eq!((r.ceiling_height, r.floor_height), (Some(3.0), Some(0.1)));
    }

    #[test]
    fn room_edit_null_clears_ceiling() {
        let mut s = new_session();
        s.execute("room", &json!({ "points": square_points(), "ceiling": 3.0, "floor": 0.2 })).unwrap();
        s.execute("room", &json!({ "id": "r0", "ceiling": null })).unwrap();
        let r = &s.doc().unwrap().arch.rooms[0];
        assert_eq!((r.ceiling_height, r.floor_height), (None, Some(0.2)));
        s.execute("room", &json!({ "id": "r0", "floor": null })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_height, None);
        // One undo brings the floor back.
        s.undo().unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_height, Some(0.2));
    }

    #[test]
    fn room_reply_reports_ceiling_fields() {
        let mut s = new_session();
        let r = s.execute("room", &json!({ "points": ne_room() })).unwrap();
        assert_eq!(r["flatCeiling"], true);
        assert_eq!(r["ceilingStack"], json!([]));
        let r = s.execute("room", &json!({ "id": "r0", "flatCeiling": false, "ceilingStack": suspended() })).unwrap();
        assert_eq!(r["flatCeiling"], false);
        assert_eq!(
            r["ceilingStack"],
            json!([
                {"name": "drywall", "material": "drywall", "thickness": 0.0127},
                {"name": "air", "material": null, "thickness": 0.2},
                {"name": "", "material": "ceiling-tile", "thickness": 0.016}
            ])
        );
    }

    /// A room edit that moves the ceiling re-seats the ceiling items hung from it; an item moved
    /// off the ceiling by hand stays.
    #[test]
    fn room_type_key_covers_all_variants() {
        // Every RoomType variant must map to a stable lowerCamelCase key.
        assert_eq!(room_type_key(RoomType::Living), "living");
        assert_eq!(room_type_key(RoomType::Bedroom), "bedroom");
        assert_eq!(room_type_key(RoomType::Kitchen), "kitchen");
        assert_eq!(room_type_key(RoomType::Bath), "bath");
        assert_eq!(room_type_key(RoomType::Closet), "closet");
        assert_eq!(room_type_key(RoomType::Utility), "utility");
        assert_eq!(room_type_key(RoomType::Dining), "dining");
        assert_eq!(room_type_key(RoomType::Family), "family");
        assert_eq!(room_type_key(RoomType::Entry), "entry");
        assert_eq!(room_type_key(RoomType::Laundry), "laundry");
        assert_eq!(room_type_key(RoomType::Garage), "garage");
        assert_eq!(room_type_key(RoomType::Porch), "porch");
        assert_eq!(room_type_key(RoomType::Deck), "deck");
        assert_eq!(room_type_key(RoomType::OpenBelow), "openBelow");
        assert_eq!(room_type_key(RoomType::Other), "other");
    }

    #[test]
    fn room_type_name_delegates_to_key() {
        // room_type_name must agree with room_type_key for every variant.
        for (input, variant) in [
            ("living", RoomType::Living),
            ("bedroom", RoomType::Bedroom),
            ("kitchen", RoomType::Kitchen),
            ("bath", RoomType::Bath),
            ("closet", RoomType::Closet),
            ("utility", RoomType::Utility),
            ("dining", RoomType::Dining),
            ("family", RoomType::Family),
            ("entry", RoomType::Entry),
            ("laundry", RoomType::Laundry),
            ("garage", RoomType::Garage),
            ("porch", RoomType::Porch),
            ("deck", RoomType::Deck),
            ("openbelow", RoomType::OpenBelow),
            ("other", RoomType::Other),
        ] {
            assert_eq!(room_type_name(variant), room_type_key(variant), "mismatch for {input}");
        }
    }

    #[test]
    fn room_level_guard_creates_ground_level() {
        // When `level` is specified but no levels exist, the ground level is created
        // before the edit-path branch, and a refused call leaves no undo step.
        // Session::new() already creates a ground level, so the guard is a no-op here,
        // but the refusal path (level 1 doesn't exist on a one-level drawing) is still
        // exercised: no room is created and the level count is unchanged.
        let mut s = new_session();
        let levels_before = s.doc().unwrap().arch.levels.len();
        // This should refuse (level 1 doesn't exist yet).
        let r = s.execute("room", &json!({ "points": square_points(), "level": 1 }));
        assert!(r.is_err());
        // The level count is unchanged.
        assert_eq!(s.doc().unwrap().arch.levels.len(), levels_before);
        // And no room was created.
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    #[test]
    fn room_find_level_rejects_empty_and_whitespace() {
        let mut s = new_session();
        s.doc_mut().unwrap().arch.ensure_ground_level();
        // Empty string is unknown.
        let r = s.execute("room", &json!({ "points": square_points(), "level": "" }));
        assert!(matches!(r, Err(EngineError::BadParams { .. })));
        // Whitespace-only string is unknown.
        let r = s.execute("room", &json!({ "points": square_points(), "level": "   " }));
        assert!(matches!(r, Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 0);
    }

    #[test]
    fn room_edit_reseats_ceiling_items() {
        use cadcraft_doc::arch::{Furnishing, Placement};
        let mut s = new_session();
        s.execute("room", &json!({ "points": ne_room() })).unwrap();
        let hung =
            |at: [f64; 2], elevation: f64| Furnishing { placement: Placement::Ceiling, at, elevation, size: [0.4, 0.4, 0.86], ..Default::default() };
        {
            let d = s.doc_mut().unwrap();
            d.arch.ensure_ground_level();
            d.arch.push_furnishing(hung([8.0, 5.0], 2.4 - 0.86));
            d.arch.push_furnishing(hung([9.0, 6.0], 1.0));
            d.touch_arch();
        }
        s.execute("room", &json!({ "id": "r0", "ceiling": 2.7 })).unwrap();
        let f = &s.doc().unwrap().arch.furnishings;
        assert!((f[0].elevation + f[0].size[2] - 2.7).abs() < 1e-9, "{}", f[0].elevation);
        assert!((f[1].elevation - 1.0).abs() < 1e-12);
        s.execute("room", &json!({ "id": "r0", "ceilingStack": [{"material": "drywall", "thickness": 0.0127}] })).unwrap();
        let f = &s.doc().unwrap().arch.furnishings;
        assert!((f[0].elevation + f[0].size[2] - 2.6873).abs() < 1e-9, "{}", f[0].elevation);
    }

    /// Type change on a room with no floor_finish keeps it None (nothing to clear).
    #[test]
    fn type_change_with_no_floor_finish_keeps_none() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_finish, None);
        s.execute("room", &json!({ "id": "r0", "type": "kitchen" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_finish, None);
        assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, RoomType::Kitchen);
    }

    /// A newly created room with a type has no floor_finish (the template applies).
    #[test]
    fn create_room_with_type_has_no_floor_finish() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points(), "type": "bath" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_finish, None);
        assert_eq!(s.doc().unwrap().arch.rooms[0].room_type, RoomType::Bath);
    }

    /// Multiple type changes each clear floor_finish when the type differs.
    #[test]
    fn repeated_type_changes_clear_floor_finish() {
        let mut s = new_session();
        let _ = s.execute("room", &json!({ "points": square_points() })).unwrap();
        s.doc_mut().unwrap().arch.rooms[0].floor_finish = Some(cadcraft_doc::arch::Finish::Wood);
        s.execute("room", &json!({ "id": "r0", "type": "kitchen" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_finish, None);
        s.doc_mut().unwrap().arch.rooms[0].floor_finish = Some(cadcraft_doc::arch::Finish::Tile);
        s.execute("room", &json!({ "id": "r0", "type": "bedroom" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_finish, None);
        s.doc_mut().unwrap().arch.rooms[0].floor_finish = Some(cadcraft_doc::arch::Finish::Carpet);
        s.execute("room", &json!({ "id": "r0", "type": "bedroom" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].floor_finish, Some(cadcraft_doc::arch::Finish::Carpet));
    }
}
