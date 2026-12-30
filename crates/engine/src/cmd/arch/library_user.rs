//! Commands that add, copy, edit and delete user-catalog items, and manage the trash.

use std::path::Path;

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_doc::arch::{ArchId, Cabinet, Fixture, Furnishing, MAX_KELVIN, MAX_LUMENS, MAX_SPOT_ANGLE, MIN_KELVIN};
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, always, bad};
use crate::library::user::{
    StoredObjects, UserItemFile, empty_trash, list_trash, move_to_trash, read_user_file, restore_from_trash, save_group_item, unique_slug,
    write_user_file,
};
use crate::{Result, Session};

const ADD: &str = "library.add";
const COPY: &str = "library.copy";
const EDIT: &str = "library.edit";
const DELETE: &str = "library.delete";
const TRASH: &str = "library.trash";

fn object(p: &Value) -> Result<&serde_json::Map<String, Value>> {
    match p {
        Value::Object(m) => Ok(m),
        _ => Err(bad(ADD, "the parameters must be an object")),
    }
}

fn field<'a>(m: Option<&'a serde_json::Map<String, Value>>, key: &str) -> Option<&'a Value> {
    m.and_then(|m| m.get(key)).filter(|v| !v.is_null())
}

fn text<'a>(cmd: &str, m: Option<&'a serde_json::Map<String, Value>>, key: &str) -> Result<&'a str> {
    match field(m, key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.trim()),
        Some(Value::String(_)) => Err(bad(cmd, format!("`{key}` is empty"))),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
        None => Err(bad(cmd, format!("`{key}` is required"))),
    }
}

fn parse_id(label: &str) -> Option<(char, u32)> {
    let s = label.trim();
    if let Some(n) = s.strip_prefix("fx") {
        return n.parse::<u32>().ok().map(|v| ('x', v));
    }
    if let Some(n) = s.strip_prefix("cb") {
        return n.parse::<u32>().ok().map(|v| ('c', v));
    }
    if let Some(n) = s.strip_prefix('f') {
        return n.parse::<u32>().ok().map(|v| ('f', v));
    }
    None
}

fn bounding_center(doc: &cadcraft_doc::Drawing, refs: &[String]) -> Option<[f64; 2]> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut seen = false;
    for ref_name in refs {
        if let Some((kind, id)) = parse_id(ref_name) {
            match kind {
                'f' => {
                    if let Some(f) = doc.arch.furnishing(ArchId(id)) {
                        seen = true;
                        min_x = min_x.min(f.at[0]);
                        min_y = min_y.min(f.at[1]);
                        max_x = max_x.max(f.at[0]);
                        max_y = max_y.max(f.at[1]);
                    }
                }
                'c' => {
                    if let Some(c) = doc.arch.cabinets.iter().find(|c| c.id == ArchId(id)) {
                        seen = true;
                        let x = c.position.x;
                        let y = c.position.y;
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max(x);
                        max_y = max_y.max(y);
                    }
                }
                'x' => {
                    if let Some(f) = doc.arch.fixtures.iter().find(|f| f.id == ArchId(id)) {
                        seen = true;
                        let x = f.position.x;
                        let y = f.position.y;
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max(x);
                        max_y = max_y.max(y);
                    }
                }
                _ => {}
            }
        }
    }
    if !seen {
        return None;
    }
    Some([(min_x + max_x) / 2.0, (min_y + max_y) / 2.0])
}

/// The JSON spelling of the kind a copy copies (decision 148): a copy of a copy carries forward
/// what its source says it copies, and anything else is read from the record's own settings, so no
/// per-variant match has to be kept in step with the enum.
fn source_kind_word(rec: &ItemRecord) -> &'static str {
    // Settings an edit gave a user copy do not change what that copy is: a lamp model edited into a
    // light still copies as a lamp model, so placing code reads it against the same kind again.
    if rec.id.starts_with("user:")
        && let Some(of) = rec.of.as_deref()
    {
        return match of {
            "device" => "device",
            "hardware" => "hardware",
            "lightFixture" => "lightFixture",
            "material" => "material",
            _ => "symbol",
        };
    }
    let v = serde_json::to_value(rec).unwrap_or(Value::Null);
    for (key, word) in [("device", "device"), ("hardware", "hardware"), ("light", "lightFixture"), ("material", "material")] {
        if v.get(key).is_some_and(|x| !x.is_null()) {
            return word;
        }
    }
    match rec.kind {
        ItemKind::Fixture => "fixture",
        ItemKind::LightFixture => "lightFixture",
        _ => {
            if rec.id.starts_with("device:") {
                "device"
            } else if rec.id.starts_with("hardware:") {
                "hardware"
            } else {
                "symbol"
            }
        }
    }
}

const MATERIAL_KEYS: &[&str] = &["class", "colour", "texture", "size", "roughness", "metalness", "transparency", "glow", "pattern"];
const DEVICE_KEYS: &[&str] = &["style", "gangs", "ports"];
const HARDWARE_KEYS: &[&str] = &["finish", "size"];
const LIGHT_KEYS: &[&str] = &["kind", "lumens", "kelvin", "cone", "falloff", "ies"];

/// Apply a partial settings object to the item's current one: the named keys replace, the others stay.
fn merge_settings(current: Option<&Value>, patch: &Value, keys: &[&str]) -> std::result::Result<Value, String> {
    let Some(patch) = patch.as_object() else {
        return Err("settings must be an object of named keys".to_string());
    };
    let mut out = match current {
        Some(Value::Object(o)) => o.clone(),
        _ => return Err("this item has no settings to edit yet: Copy to User Catalog first".to_string()),
    };
    for (key, value) in patch {
        if !keys.contains(&key.as_str()) {
            return Err(format!("`{key}` is not a key of these settings"));
        }
        out.insert(key.clone(), value.clone());
    }
    Ok(Value::Object(out))
}

/// A whole number written as a float (`gangs: 1.0`) is written back as an integer, since the
/// record's integer fields do not deserialize a float, whatever its fraction is.
fn whole_numbers(v: &Value, keys: &[&str]) -> Value {
    let Some(map) = v.as_object() else { return v.clone() };
    let mut out = map.clone();
    for key in keys {
        // A whole number written as a float is rewritten as an integer, so the record's integer
        // fields deserialize it. A non-finite value never reaches the cast.
        if let Some(f) = out.get(*key).and_then(Value::as_f64).filter(|f| f.is_finite() && f.fract() == 0.0) {
            out.insert((*key).to_string(), json!(f as i64));
        }
    }
    Value::Object(out)
}

/// A number key, when present, is finite and inside `[lo, hi]`.
fn number_in(v: &Value, key: &str, lo: f64, hi: f64, integer: bool) -> std::result::Result<(), String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(()),
        Some(n) => {
            let n = n.as_f64().filter(|n| n.is_finite()).ok_or_else(|| format!("`{key}` must be a number"))?;
            if n < lo || n > hi {
                return Err(format!("`{key}` must be between {lo} and {hi}"));
            }
            if integer && n.fract() != 0.0 {
                return Err(format!("`{key}` must be a whole number"));
            }
            Ok(())
        }
    }
}

/// A text key, when present, is a non-empty string.
fn text_key(v: &Value, key: &str) -> std::result::Result<(), String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(()),
        Some(t) => t.as_str().filter(|s| !s.trim().is_empty()).map(|_| ()).ok_or_else(|| format!("`{key}` must be a non-empty string")),
    }
}

/// `#rrggbb`.
fn is_hex_colour(s: &str) -> bool {
    let Some(rest) = s.strip_prefix('#') else { return false };
    rest.len() == 6 && rest.chars().all(|c| c.is_ascii_hexdigit())
}

/// A request's `color` may be `#rrggbb` or the record's `[r, g, b]`; the record form is
/// returned, so a merged settings object always deserialises into the record.
fn colour_to_record(colour: &Value) -> std::result::Result<Value, String> {
    match colour {
        Value::String(s) if is_hex_colour(s) => {
            let rest = s.strip_prefix('#').unwrap_or_default();
            let byte = |i: usize| rest.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0);
            Ok(json!([byte(0), byte(1), byte(2)]))
        }
        Value::Array(a) => {
            if a.len() != 3 || a.iter().any(|n| n.as_u64().is_none_or(|n| n > 255)) {
                return Err("`color` must be #rrggbb or [r, g, b]".to_string());
            }
            Ok(colour.clone())
        }
        _ => Err("`color` must be #rrggbb".to_string()),
    }
}

/// The settings of a material as a request names them, under the names the record on disk has, which stay: `color` is
/// `colour` there.
fn material_to_record(material: &mut Value) -> std::result::Result<(), String> {
    let Some(map) = material.as_object_mut() else { return Ok(()) };
    if let Some(color) = map.remove("color") {
        map.insert("colour".to_string(), if color.is_null() { color } else { colour_to_record(&color)? });
    }
    map.get_mut("pattern").map_or(Ok(()), pattern_to_record)
}

/// A request's `pattern` (`colors` as #rrggbb or [r, g, b], `grout: {width, color}`) becomes the record's (`colours` as
/// [r, g, b], `groutWidth`, `groutColour`).
fn pattern_to_record(pattern: &mut Value) -> std::result::Result<(), String> {
    let Some(map) = pattern.as_object_mut() else { return Ok(()) };
    if let Some(colors) = map.remove("colors") {
        map.insert("colours".to_string(), colors);
    }
    if let Some(grout) = map.remove("grout").filter(|g| !g.is_null()) {
        let Some(grout) = grout.as_object() else {
            return Err("`pattern.grout` must be {width, color}".to_string());
        };
        for (key, value) in grout {
            let record_key = match key.as_str() {
                "width" => "groutWidth",
                "color" => "groutColour",
                _ => return Err(format!("`pattern.grout.{key}` is not a grout key")),
            };
            map.insert(record_key.to_string(), value.clone());
        }
    }
    if let Some(Value::Array(colours)) = map.get_mut("colours") {
        for colour in colours {
            *colour = colour_to_record(colour)?;
        }
    }
    if let Some(colour) = map.get_mut("groutColour").filter(|c| !c.is_null()) {
        *colour = colour_to_record(colour)?;
    }
    Ok(())
}

fn material_checks(v: &Value) -> Option<String> {
    for (key, lo, hi, integer) in
        [("roughness", 0.0, 1.0, false), ("metalness", 0.0, 1.0, false), ("transparency", 0.0, 0.95, false), ("glow", 0.0, 1.0e6, false)]
    {
        if let Err(e) = number_in(v, key, lo, hi, integer) {
            return Some(e);
        }
    }
    if let Some(size) = v.get("size").filter(|s| !s.is_null()) {
        let ok = size
            .as_array()
            .is_some_and(|a| a.len() == 2 && a.iter().all(|n| n.as_f64().is_some_and(|n| n.is_finite() && (0.01..=100.0).contains(&n))));
        if !ok {
            return Some("`size` must be [x, y] metres, each 0.01 to 100".to_string());
        }
    }
    if let Some(colour) = v.get("colour").filter(|c| !c.is_null()) {
        let ok = colour.as_array().is_some_and(|a| a.len() == 3 && a.iter().all(|n| n.as_u64().is_some_and(|n| n <= 255)));
        if !ok {
            return Some("`color` must be #rrggbb or [r, g, b]".to_string());
        }
    }
    None
}

fn device_checks(v: &Value, combo: bool) -> Option<String> {
    let res = (|| -> std::result::Result<(), String> {
        text_key(v, "style")?;
        number_in(v, "gangs", 1.0, 4.0, true)?;
        // A saved device always carries `ports` (empty off a combination plate), so only ports that are set count.
        if v.get("ports").is_some_and(|p| !p.is_null() && p.as_array().is_none_or(|a| !a.is_empty())) && !combo {
            return Err("`ports` are only on a combination plate".to_string());
        }
        // `ports` is a list of at most six port names.
        match v.get("ports") {
            None | Some(Value::Null) => Ok(()),
            Some(Value::Array(a))
                if a.len() <= 6 && a.iter().all(|p| p.as_str().is_some_and(|p| ["data", "phone", "coax", "hdmi", "usb"].contains(&p))) =>
            {
                Ok(())
            }
            Some(_) => Err("`ports` must be up to six of data, phone, coax, hdmi, usb".to_string()),
        }
    })();
    res.err()
}

fn hardware_checks(v: &Value) -> Option<String> {
    let res = (|| -> std::result::Result<(), String> {
        text_key(v, "finish")?;
        if let Some(size) = v.get("size").filter(|s| !s.is_null()) {
            let Some(a) = size.as_array() else { return Err("`size` must be [x, y, z]".to_string()) };
            if a.len() != 3 || a.iter().any(|n| n.as_f64().map_or(true, |n| !n.is_finite() || n <= 0.0)) {
                return Err("`size` must be three positive numbers".to_string());
            }
        }
        Ok(())
    })();
    res.err()
}

fn light_checks(v: &Value) -> Option<String> {
    let res = (|| -> std::result::Result<(), String> {
        if v.get("kind").is_some_and(|k| !k.is_null() && !matches!(k.as_str(), Some("point" | "spot"))) {
            return Err("`kind` must be point or spot".to_string());
        }
        text_key(v, "ies")?;
        // The ranges of the `lightfixture` command, so a copy never holds settings its placement refuses.
        number_in(v, "lumens", 0.0, MAX_LUMENS, false)?;
        number_in(v, "kelvin", MIN_KELVIN, MAX_KELVIN, false)?;
        number_in(v, "cone", 0.0, MAX_SPOT_ANGLE, false)?;
        let cone = v.get("cone").and_then(Value::as_f64);
        let kind = v.get("kind").and_then(Value::as_str);
        if kind == Some("spot") && cone.is_some_and(|c| c <= 0.0) {
            return Err("`cone` must be more than 0".to_string());
        }
        number_in(v, "falloff", 0.0, MAX_SPOT_ANGLE, false)?;
        if v.get("falloff").and_then(Value::as_f64).zip(cone).is_some_and(|(f, c)| f < c) {
            return Err("`falloff` must not be below `cone`".to_string());
        }
        Ok(())
    })();
    res.err()
}

fn relative_value<T: serde::Serialize>(value: &T, point: [f64; 2]) -> Value {
    let mut out = serde_json::to_value(value).unwrap_or(Value::Null);
    if let Some(obj) = out.as_object_mut() {
        if let Some(at) = obj.get_mut("at") {
            if let Some(arr) = at.as_array_mut() {
                arr[0] = json!(arr[0].as_f64().unwrap_or_default() - point[0]);
                arr[1] = json!(arr[1].as_f64().unwrap_or_default() - point[1]);
            }
        }
        if let Some(pos) = obj.get_mut("position") {
            match pos {
                Value::Array(arr) => {
                    if arr.len() >= 2 {
                        arr[0] = json!(arr[0].as_f64().unwrap_or_default() - point[0]);
                        arr[1] = json!(arr[1].as_f64().unwrap_or_default() - point[1]);
                    }
                }
                Value::Object(map) => {
                    if let Some(x) = map.get_mut("x") {
                        *x = json!(x.as_f64().unwrap_or_default() - point[0]);
                    }
                    if let Some(y) = map.get_mut("y") {
                        *y = json!(y.as_f64().unwrap_or_default() - point[1]);
                    }
                }
                _ => {}
            }
        }
    }
    out
}

fn save_user_item_file(s: &mut Session, rec: ItemRecord, objects: StoredObjects, source_item: Option<String>) -> Result<Value> {
    let Some(dir) = s.library.user_dir() else {
        return Err(bad(ADD, "there is no library folder"));
    };
    let slug = unique_slug(&rec.name, &dir).map_err(|e| bad(ADD, e))?;
    let id = format!("user:{slug}");
    let mut record = rec;
    record.id = id.clone();
    record.catalog = "user".to_string();
    record.read_only = false;
    if !matches!(record.kind, ItemKind::Molding | ItemKind::WallType) {
        record.kind = ItemKind::Group;
    }
    let item = UserItemFile { record, objects, symbols: Default::default(), source_item };
    write_user_file(&dir, &item).map_err(|e| bad(ADD, e))?;
    s.library.reload();
    Ok(json!({ "item": item.record.id, "objects": item.objects.furnishings.len() + item.objects.cabinets.len() + item.objects.fixtures.len() }))
}

fn store_group_objects(s: &Session, refs: &[String], insertion: Option<[f64; 2]>) -> Result<StoredObjects> {
    let doc = s.doc()?;
    let point = insertion.or_else(|| bounding_center(doc, refs)).ok_or_else(|| bad(ADD, "the objects do not fit in the active drawing"))?;
    let mut out = StoredObjects::default();
    for label in refs {
        let Some((kind, id)) = parse_id(label) else {
            return Err(bad(ADD, format!("unknown object `{label}`")));
        };
        match kind {
            'f' => {
                let f = doc.arch.furnishing(ArchId(id)).ok_or_else(|| bad(ADD, format!("unknown furnishing `{label}`")))?;
                let v = relative_value(f, point);
                out.furnishings.push(v);
            }
            'c' => {
                let c = doc.arch.cabinets.iter().find(|c| c.id == ArchId(id)).ok_or_else(|| bad(ADD, format!("unknown cabinet `{label}`")))?;
                let v = relative_value(c, point);
                out.cabinets.push(v);
            }
            'x' => {
                let x = doc.arch.fixtures.iter().find(|x| x.id == ArchId(id)).ok_or_else(|| bad(ADD, format!("unknown fixture `{label}`")))?;
                let v = relative_value(x, point);
                out.fixtures.push(v);
            }
            _ => {}
        }
    }
    Ok(out)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(ADD, "Add to User Catalog", run_add)
            .menu(&["Architecture", "Library", "User Catalog", "Add to User Catalog"])
            .enabled(always)
            .noundo(),
        CommandSpec::new(COPY, "Copy to User Catalog", run_copy)
            .menu(&["Architecture", "Library", "User Catalog", "Copy to User Catalog"])
            .enabled(always)
            .noundo(),
        CommandSpec::new(EDIT, "Edit Library Item", run_edit)
            .menu(&["Architecture", "Library", "User Catalog", "Edit Library Item"])
            .enabled(always)
            .noundo(),
        CommandSpec::new(DELETE, "Delete Library Item", run_delete)
            .menu(&["Architecture", "Library", "User Catalog", "Delete Library Item"])
            .enabled(always)
            .noundo(),
        CommandSpec::new(TRASH, "Library Trash", run_trash)
            .menu(&["Architecture", "Library", "User Catalog", "Library Trash"])
            .enabled(always)
            .noundo(),
    ]
}

/// The outline of closed LWPOLYLINE `label` with arcs sampled every <= 5 degrees, as a molding profile.
fn molding_outline(s: &Session, label: &str) -> Result<Vec<[f64; 2]>> {
    use cadcraft_doc::EntityKind;
    use cadcraft_geom::Vec2;
    if parse_id(label).is_some() {
        return Err(bad(ADD, "an architecture object is not a molding profile: give a closed polyline"));
    }
    let h = cadcraft_doc::Handle::parse_hex(label).ok_or_else(|| bad(ADD, "`objects` must hold the handle of a closed polyline"))?;
    let doc = s.doc()?;
    let e = doc.entity(h).ok_or_else(|| bad(ADD, "no object with that handle"))?;
    let EntityKind::LwPolyline(pl) = &e.kind else {
        return Err(bad(ADD, "a molding profile must be a closed polyline"));
    };
    if !pl.closed {
        return Err(bad(ADD, "the polyline is open: a molding profile is closed"));
    }
    let cap = cadcraft_doc::arch::MAX_PROFILE_POINTS;
    if pl.vertices.len() > cap {
        return Err(bad(ADD, format!("the polyline has more than {cap} points")));
    }
    let mut pts: Vec<Vec2> = Vec::new();
    for (i, v) in pl.vertices.iter().enumerate() {
        let next = pl.vertices.get((i + 1) % pl.vertices.len()).map_or(v.p, |n| n.p);
        pts.push(v.p);
        if let Some((arc, _)) = cadcraft_geom::bulge_to_arc(v.p, next, v.bulge) {
            let theta = 4.0 * v.bulge.atan();
            let steps = (theta.abs().to_degrees() / 5.0).ceil().max(1.0) as usize;
            for k in 1..steps {
                let a = theta * k as f64 / steps as f64;
                let r = v.p - arc.center;
                let (sn, cs) = a.sin_cos();
                pts.push(arc.center + Vec2::new(r.x * cs - r.y * sn, r.x * sn + r.y * cs));
            }
        }
        if pts.len() > cap {
            return Err(bad(ADD, format!("the polyline has more than {cap} points")));
        }
    }
    cadcraft_arch::molding_profile::profile_from_polyline(&pts).map_err(|e| bad(ADD, format!("not a usable molding profile: {e}")))
}

/// `library.add {kind: "molding", objects: [handle], name}`: a closed polyline becomes a profile item.
fn add_molding(s: &mut Session, m: &serde_json::Map<String, Value>) -> Result<Value> {
    let label = match field(Some(m), "objects") {
        Some(Value::Array(a)) if a.len() == 1 => a[0].as_str().ok_or_else(|| bad(ADD, "`objects` must hold a polyline handle"))?.to_string(),
        _ => return Err(bad(ADD, "a molding profile is exactly one closed polyline: `objects` is [handle]")),
    };
    let name = text(ADD, Some(m), "name")?;
    let points = molding_outline(s, &label)?;
    let max = |i: usize| points.iter().map(|p| p[i]).fold(0.0_f64, f64::max);
    let record = ItemRecord {
        id: "user:temp".to_string(),
        name: name.to_string(),
        category: "User catalog".to_string(),
        folder: "Moldings".to_string(),
        kind: ItemKind::Molding,
        symbol_type: "molding".to_string(),
        size: Some([max(0), 1.0, max(1)]),
        profile: Some(points),
        catalog: "user".to_string(),
        source: "built in".to_string(),
        licence: "CC0-1.0".to_string(),
        author: "CADCraft".to_string(),
        keywords: vec!["molding".to_string(), "trim".to_string()],
        ..Default::default()
    };
    let mut reply = save_user_item_file(s, record, StoredObjects::default(), None)?;
    reply["objects"] = json!(1);
    Ok(reply)
}

/// `library.add {kind: "wallType", objects: [name of a type], name}`: a wall type of the drawing, with the one below it.
/// The item, and the type that comes out of it, are called `name`.
fn add_wall_type(s: &mut Session, m: &serde_json::Map<String, Value>) -> Result<Value> {
    let of = match field(Some(m), "objects").and_then(Value::as_array).map(Vec::as_slice) {
        Some([one]) => one.as_str().map(str::trim).unwrap_or_default().to_string(),
        _ => return Err(bad(ADD, "`objects` must hold the name of one wall type")),
    };
    let name = text(ADD, Some(m), "name")?.to_string();
    let types = super::walltype::for_the_catalog(&s.doc()?.arch, &of, &name).map_err(|e| bad(ADD, e))?;
    let total = types.first().map_or(0.0, cadcraft_doc::arch::WallType::total);
    let record = ItemRecord {
        id: "user:temp".to_string(),
        name,
        category: "User catalog".to_string(),
        folder: "Wall types".to_string(),
        kind: ItemKind::WallType,
        symbol_type: "wallType".to_string(),
        size: Some([1.0, total, 1.0]),
        wall_types: types,
        catalog: "user".to_string(),
        source: "built in".to_string(),
        licence: "CC0-1.0".to_string(),
        author: "CADCraft".to_string(),
        keywords: vec!["wall".to_string(), "type".to_string(), "layers".to_string()],
        ..Default::default()
    };
    let mut reply = save_user_item_file(s, record, StoredObjects::default(), None)?;
    reply["objects"] = json!(1);
    Ok(reply)
}

fn run_add(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(p)?;
    match field(Some(m), "kind") {
        None => {}
        Some(Value::String(k)) if k == "molding" => return add_molding(s, m),
        Some(Value::String(k)) if k == "wallType" => return add_wall_type(s, m),
        Some(_) => return Err(bad(ADD, "`kind` must be \"molding\" or \"wallType\" (or omitted for a group)")),
    }
    let names: Vec<String> = match field(Some(m), "objects") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        _ => return Err(bad(ADD, "`objects` must be a non-empty array of object labels")),
    };
    if names.is_empty() {
        return Err(bad(ADD, "`objects` is empty"));
    }
    let name = text(ADD, Some(m), "name")?;
    let insertion = match field(Some(m), "insertionPoint") {
        Some(Value::Array(a)) if a.len() == 2 => Some([
            a[0].as_f64().ok_or_else(|| bad(ADD, "`insertionPoint` must be [x, y]"))?,
            a[1].as_f64().ok_or_else(|| bad(ADD, "`insertionPoint` must be [x, y]"))?,
        ]),
        None => None,
        _ => return Err(bad(ADD, "`insertionPoint` must be [x, y]")),
    };
    let mut objects = store_group_objects(s, &names, insertion)?;
    let record = ItemRecord {
        id: "user:temp".to_string(),
        name: name.to_string(),
        category: "User catalog".to_string(),
        folder: "User catalog".to_string(),
        kind: ItemKind::Group,
        symbol_type: "group".to_string(),
        catalog: "user".to_string(),
        source: "built in".to_string(),
        licence: "CC0-1.0".to_string(),
        author: "CADCraft".to_string(),
        attribution: String::new(),
        keywords: vec![],
        tags: vec![],
        notes: String::new(),
        ..Default::default()
    };
    save_user_item_file(s, record, objects, None)
}

/// The copy keeps the source's settings; a source without the matching settings gets the kind's
/// defaults. A `device:<kind>` item without `device` settings gets `DeviceSettings::default()`;
/// a hardware item keeps its own record's settings (the clone already carries them).
fn default_copy_settings(copy: &mut ItemRecord, rec: &ItemRecord) {
    // Only a device item needs a default: the clone already carries the source's hardware, light,
    // material and size settings.
    if !rec.id.starts_with("device:") {
        return;
    }
    let rec_v = serde_json::to_value(rec).unwrap_or(Value::Null);
    if rec_v.get("device").is_some_and(|x| !x.is_null()) {
        return; // the source has device settings; the clone already carried them over
    }
    // A device item without settings gets the kind's defaults, read from a default record so the
    // exact `DeviceSettings` type and its fields are not named here.
    let fresh_v = serde_json::to_value(&ItemRecord::default()).unwrap_or(Value::Null);
    let Some(dev) = fresh_v.get("device").filter(|d| !d.is_null()) else {
        return;
    };
    let mut copy_v = serde_json::to_value(&*copy).unwrap_or(Value::Null);
    if let Some(obj) = copy_v.as_object_mut() {
        obj.insert("device".to_string(), dev.clone());
    }
    if let Ok(new_copy) = serde_json::from_value(copy_v) {
        *copy = new_copy;
    }
}

fn run_copy(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(p)?;
    let item = text(COPY, Some(m), "item")?;
    let Some(rec) = s.library.item(item).cloned() else {
        return Err(bad(COPY, format!("no library item `{item}`")));
    };
    // Copy to User Catalog is how a stock (read-only) item becomes editable, so a stock item is exactly what it takes
    // (11-04 it refused one). The copy is named after the item it copies (`sofa-futon` -> `user:sofa-futon`, then -2,
    // -3...), not after its display name.
    let Some(dir) = s.library.user_dir() else {
        return Err(bad(COPY, "there is no library folder"));
    };
    let slug = unique_slug(item.strip_prefix("user:").unwrap_or(item), &dir).map_err(|e| bad(COPY, e))?;
    let mut copy = rec.clone();
    copy.id = format!("user:{slug}");
    copy.catalog = "user".to_string();
    copy.read_only = false;
    // A copy belongs to the User catalog, filed under its source's category (as library.add's groups belong to it).
    copy.folder = rec.category.clone();
    copy.category = cadcraft_arch::library::Category::User.name().to_string();
    // A copy of a wall type is one: nothing of it depends on its source.
    copy.kind = if rec.kind == ItemKind::WallType { ItemKind::WallType } else { ItemKind::Group };
    // Decision 148: the copy says what kind it copies, so placing code can read the copy's settings
    // against the source's kind. Everything else the source carried comes along in `copy`.
    copy.of = Some(source_kind_word(&rec).to_string());
    // A source without the matching settings gets the kind's defaults: a `device:<kind>` item gets
    // `DeviceSettings::default()`, a hardware item keeps its own record's settings.
    default_copy_settings(&mut copy, &rec);
    let (mut objects, mut symbols, mut source_item) = (StoredObjects::default(), Default::default(), Some(item.to_string()));
    // A copy of a user item takes what places it: a group its objects and symbols, a copy its source (so deleting the
    // copy in between changes nothing).
    if item.starts_with("user:") {
        if let Ok(file) = crate::library::user::read_user_file(&dir, item) {
            copy.folder = rec.folder.clone();
            let o = &file.objects;
            if !(o.furnishings.is_empty() && o.cabinets.is_empty() && o.fixtures.is_empty()) {
                (objects, symbols, source_item) = (file.objects, file.symbols, file.source_item);
            } else if file.source_item.is_some() {
                source_item = file.source_item;
            }
        }
    }
    // A material with a picture keeps it: the copy's file is written beside its record, so the
    // copy paints and previews like its source. A source without a readable file leaves the copy
    // to its spec alone.
    #[cfg(not(target_arch = "wasm32"))]
    if rec.kind == ItemKind::Material {
        for (name, bytes) in s.library.item_files(&rec) {
            let target = crate::library::catalog::join_relative(&dir.join("user"), &name);
            crate::atomic_write::write_atomic_making_folders(&target, &bytes)
                .map_err(|e| bad(COPY, format!("cannot save {}: {e}", target.display())))?;
        }
    }
    let file = UserItemFile { record: copy, objects, symbols, source_item };
    write_user_file(&dir, &file).map_err(|e| bad(COPY, e))?;
    s.library.reload();
    Ok(json!({ "item": file.record.id }))
}

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(p)?;
    let item = text(EDIT, Some(m), "item")?;
    let Some(dir) = s.library.user_dir() else {
        return Err(bad(EDIT, "there is no library folder"));
    };
    // Only a user item (`user:<slug>`) is edited or deleted: read_user_file maps a bare stock id to the same slug, so
    // `sofa-futon` would reach the user's copy `user:sofa-futon` (11-05).
    if !item.starts_with("user:") {
        return Err(bad(EDIT, "a stock item is read-only: Copy to User Catalog first"));
    }
    let mut file = read_user_file(&dir, item).map_err(|e| bad(EDIT, e))?;
    if file.record.read_only || !file.record.id.starts_with("user:") {
        return Err(bad(EDIT, "a stock item is read-only: Copy to User Catalog first"));
    }
    let before = file.record.clone();
    if let Some(name) = field(Some(m), "name") {
        if let Some(v) = name.as_str() {
            file.record.name = v.to_string();
        }
    }
    if let Some(keywords) = field(Some(m), "keywords") {
        if let Some(v) = keywords.as_array() {
            file.record.keywords = v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        }
    }
    if let Some(notes) = field(Some(m), "notes") {
        if let Some(v) = notes.as_str() {
            file.record.notes = v.to_string();
        }
    }
    if let Some(size) = field(Some(m), "size") {
        if let Some(a) = size.as_array() {
            let values: Vec<f64> = a.iter().filter_map(|v| v.as_f64()).collect();
            if values.len() == 3 {
                file.record.size = Some([values[0], values[1], values[2]]);
            }
        }
    }
    // Decision 148: the four settings objects are edited as partial objects — the named keys replace,
    // the others stay — and only on a copy that says it copies that kind. A refusal changes nothing.
    let mut changed: Vec<(String, Value)> = Vec::new();
    let mut record_value = serde_json::to_value(&file.record).map_err(|e| bad(EDIT, e.to_string()))?;
    let word = |v: &Value| v.get("of").and_then(Value::as_str).unwrap_or_default().to_string();

    if let Some(patch) = field(Some(m), "material") {
        if word(&record_value) != "material" {
            return Err(bad(EDIT, "`material` settings are only editable on a copy whose source is a material"));
        }
        // The request's colours may be #rrggbb; the record stores [r, g, b].
        let mut patch = patch.clone();
        material_to_record(&mut patch).map_err(|e| bad(EDIT, e))?;
        let merged = merge_settings(record_value.get("material"), &patch, MATERIAL_KEYS).map_err(|e| bad(EDIT, e))?;
        if let Some(e) = material_checks(&merged) {
            return Err(bad(EDIT, e));
        }
        record_value["material"] = merged.clone();
        // The reply's value is respelled from the parsed record below.
        changed.push(("material".to_string(), merged));
    }
    if let Some(patch) = field(Some(m), "device") {
        if word(&record_value) != "device" {
            return Err(bad(EDIT, "`device` settings are only editable on a copy whose source is a device"));
        }
        let combo = file.source_item.as_deref().and_then(|id| id.strip_prefix("device:")).and_then(cadcraft_doc::arch::ElectricalKind::parse)
            == Some(cadcraft_doc::arch::ElectricalKind::Combo);
        let merged = merge_settings(record_value.get("device"), patch, DEVICE_KEYS).map_err(|e| bad(EDIT, e))?;
        let merged = whole_numbers(&merged, DEVICE_KEYS);
        if let Some(e) = device_checks(&merged, combo) {
            return Err(bad(EDIT, e));
        }
        record_value["device"] = merged.clone();
        changed.push(("device".to_string(), merged));
    }
    if let Some(patch) = field(Some(m), "hardware") {
        if word(&record_value) != "hardware" {
            return Err(bad(EDIT, "`hardware` settings are only editable on a copy whose source is hardware"));
        }
        let merged = merge_settings(record_value.get("hardware"), patch, HARDWARE_KEYS).map_err(|e| bad(EDIT, e))?;
        if let Some(e) = hardware_checks(&merged) {
            return Err(bad(EDIT, e));
        }
        record_value["hardware"] = merged.clone();
        changed.push(("hardware".to_string(), merged));
    }
    if let Some(patch) = field(Some(m), "light") {
        let symbol_type = record_value.get("symbolType").and_then(Value::as_str).unwrap_or_default();
        if word(&record_value) != "lightFixture" && symbol_type != "light" {
            return Err(bad(EDIT, "`light` settings are only editable on a copy whose source is a light fixture"));
        }
        let base = light_base(&record_value);
        let merged = merge_settings(Some(&base), patch, LIGHT_KEYS).map_err(|e| bad(EDIT, e))?;
        if let Some(e) = light_checks(&merged) {
            return Err(bad(EDIT, e));
        }
        record_value["light"] = merged.clone();
        changed.push(("light".to_string(), merged));
    }
    if !changed.is_empty() {
        file.record = serde_json::from_value(record_value).map_err(|e| bad(EDIT, e.to_string()))?;
    }
    write_user_file(&dir, &file).map_err(|e| bad(EDIT, e))?;
    s.library.reload();
    let mut reply = json!({ "item": file.record.id, "name": file.record.name, "keywords": file.record.keywords, "notes": file.record.notes });
    for (key, value) in changed {
        reply[key.as_str()] = match key.as_str() {
            "material" => file.record.material.as_ref().map_or(Value::Null, super::materials_inspect::spec_json),
            _ => value,
        };
    }
    if !is_wood(&before) && is_wood(&file.record) {
        let bare = super::garage_floors::item_is_wood(s, &file.record.id, "Edit Library Item");
        reply = super::garage_floors::told(reply, &bare);
    }
    Ok(reply)
}

/// Whether the item is a wooden material.
fn is_wood(r: &cadcraft_arch::library::ItemRecord) -> bool {
    r.kind == cadcraft_arch::library::ItemKind::Material
        && cadcraft_arch::garage::named_wood(r.material.as_ref().map_or("", |m| m.class.as_str()), &r.name)
}

/// The light settings an edit starts from: the record's own, or the defaults (point, 800 lm,
/// 2700 K) for a lamp model that has none yet.
fn light_base(record: &Value) -> Value {
    match record.get("light") {
        Some(v) if !v.is_null() => v.clone(),
        _ => serde_json::to_value(cadcraft_arch::library::LightSettings::default()).unwrap_or(Value::Null),
    }
}

fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(p)?;
    let item = text(DELETE, Some(m), "item")?;
    let Some(dir) = s.library.user_dir() else {
        return Err(bad(DELETE, "there is no library folder"));
    };
    // Only a user item (`user:<slug>`) is edited or deleted: read_user_file maps a bare stock id to the same slug, so
    // `sofa-futon` would reach the user's copy `user:sofa-futon` (11-05).
    if !item.starts_with("user:") {
        return Err(bad(DELETE, "a stock item is read-only: Copy to User Catalog first"));
    }
    let file = read_user_file(&dir, item).map_err(|e| bad(DELETE, e))?;
    if file.record.read_only || !file.record.id.starts_with("user:") {
        return Err(bad(DELETE, "a stock item is read-only: Copy to User Catalog first"));
    }
    move_to_trash(&dir, &file.record.id).map_err(|e| bad(DELETE, e))?;
    s.library.reload();
    Ok(json!({ "trashed": file.record.id }))
}

fn run_trash(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(p)?;
    let action = text(TRASH, Some(m), "action")?;
    let Some(dir) = s.library.user_dir() else {
        return Err(bad(TRASH, "there is no library folder"));
    };
    match action {
        "list" => Ok(json!({ "trash": list_trash(&dir) })),
        "restore" => {
            let item = text(TRASH, Some(m), "item")?;
            restore_from_trash(&dir, item).map_err(|e| bad(TRASH, e))?;
            s.library.reload();
            Ok(json!({ "restored": item }))
        }
        "empty" => {
            let n = empty_trash(&dir);
            s.library.reload();
            Ok(json!({ "emptied": n }))
        }
        _ => Err(bad(TRASH, "`action` must be \"list\", \"restore\" or \"empty\"")),
    }
}

#[cfg(test)]
mod tests {
    use crate::library::testing::session;
    use crate::temp_dir::TempDir;
    use cadcraft_doc::arch::{MAX_KELVIN, MAX_LUMENS, MAX_SPOT_ANGLE, MIN_KELVIN};
    use serde_json::{Value, json};

    use super::{parse_id, relative_value};

    /// A record as JSON, whatever the settings types look like.
    fn record_json(s: &crate::Session, id: &str) -> Value {
        serde_json::to_value(s.library.item(id)).unwrap()
    }

    /// A stored user copy's record as JSON.
    fn copy_json(s: &crate::Session, id: &str) -> Value {
        let dir = s.library.user_dir().unwrap();
        let file = crate::library::user::read_user_file(&dir, id).unwrap();
        serde_json::to_value(&file.record).unwrap()
    }

    /// A base catalog record for a test fixture. The settings object is inserted under `settings_key`,
    /// so these tests do not depend on built-in families landing in another segment.
    fn fixture_record(id: &str, category: &str, symbol_type: &str, settings_key: &str, settings: Value) -> Value {
        let mut v = json!({
            "id": id,
            "name": id,
            "category": category,
            "folder": "Fixtures",
            "kind": "symbol",
            "symbolType": symbol_type,
            "licence": "CC0-1.0",
            "source": "test fixture",
            "author": "CADCraft"
        });
        if let Some(obj) = v.as_object_mut() {
            obj.insert(settings_key.to_string(), settings);
        }
        v
    }

    fn add_fixture(s: &mut crate::Session, v: Value) -> String {
        let rec: cadcraft_arch::library::ItemRecord = serde_json::from_value(v).expect("fixture record");
        let id = rec.id.clone();
        s.library.add_user_item(rec);
        assert!(s.library.item(&id).is_some(), "fixture item {id} did not load");
        id
    }

    fn device_item() -> Value {
        fixture_record("device:test-switch", "Lighting and electrical", "device", "device", json!({"style": "decorator", "gangs": 2}))
    }

    /// A lamp model as the sample set stores it: a `light` record whose `kind` and `falloff` are
    /// inside the ranges `light_checks` admits (a spot's falloff is not below its cone), so an edit
    /// of one key is judged against a record the command would itself accept.
    fn light_item() -> Value {
        fixture_record(
            "light:test-pendant",
            "Lighting and electrical",
            "light",
            "light",
            json!({"kind": "spot", "lumens": 800.0, "kelvin": 3000.0, "cone": 60.0, "falloff": 60.0}),
        )
    }

    fn material_item() -> Value {
        fixture_record(
            "material:test-oak",
            "Materials",
            "material",
            "material",
            json!({
                "class": "tile",
                "colour": [204, 204, 204],
                "texture": null,
                "size": [0.6, 0.6],
                "roughness": 0.6,
                "metalness": 0.0,
                "transparency": 0.0,
                "pattern": null
            }),
        )
    }

    fn copy_of(s: &mut crate::Session, item: &str) -> String {
        s.execute("library.copy", &json!({"item": item})).unwrap()["item"].as_str().unwrap().to_string()
    }

    fn handle(s: &mut crate::Session, cmd: &str, p: Value) -> String {
        let r = s.execute(cmd, &p).unwrap();
        r["handle"].as_str().unwrap_or_default().to_string()
    }

    fn pline(s: &mut crate::Session, vertices: Value, closed: bool) -> String {
        handle(s, "pline", json!({"vertices": vertices, "closed": closed}))
    }

    #[test]
    fn copy_keeps_light_and_device_settings_and_says_what_it_copies() {
        let dir = TempDir::new("library-copy-settings");
        let mut s = session(&dir);
        let device_id = add_fixture(&mut s, device_item());
        let light_id = add_fixture(&mut s, light_item());
        let (source, word) = (record_json(&s, &device_id), "device");
        let copy = copy_of(&mut s, &device_id);
        let copied = copy_json(&s, &copy);
        assert_eq!(copied["of"], json!(word), "{copied}");
        assert_eq!(copied["device"], source["device"], "{copied}");
        assert_eq!(copied["kind"], json!("group"), "{copied}");
        assert_eq!(copied["readOnly"], json!(false), "{copied}");
        let copy = copy_of(&mut s, &light_id);
        let copied = copy_json(&s, &copy);
        assert_eq!(copied["of"], json!("lightFixture"), "{copied}");
        assert_eq!(copied["light"], record_json(&s, &light_id)["light"], "{copied}");
    }

    /// A lamp model with `symbolType` light and no `light` record, like the sample lamps.
    fn bare_lamp(s: &mut crate::Session) -> String {
        let mut v = light_item();
        if let Some(o) = v.as_object_mut() {
            o.remove("light");
            o.insert("id".into(), json!("lamp:test-bare"));
        }
        let id = add_fixture(s, v);
        copy_of(s, &id)
    }

    #[test]
    fn library_edit_gives_a_lamp_copy_its_first_light_settings() {
        let dir = TempDir::new("library-edit-first-light");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null));
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 1200, "kelvin": 3000}})).unwrap();
        assert_eq!(r["light"]["lumens"].as_f64(), Some(1200.0), "{r}");
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(light["kind"], json!("point"), "{light}");
        assert_eq!(light["lumens"].as_f64(), Some(1200.0), "{light}");
        assert_eq!(light["kelvin"].as_f64(), Some(3000.0), "{light}");
        s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 900}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(light["lumens"].as_f64(), Some(900.0), "{light}");
        assert_eq!(light["kelvin"].as_f64(), Some(3000.0), "{light}");
    }

    #[test]
    fn a_refused_first_light_edit_leaves_the_lamp_copy_without_light() {
        let dir = TempDir::new("library-edit-first-light-refused");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        assert!(s.execute("library.edit", &json!({"item": copy, "light": {"kelvin": 500}})).is_err());
        assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null));
    }

    #[test]
    fn edit_changes_only_the_named_keys() {
        let dir = TempDir::new("library-edit-keys");
        let mut s = session(&dir);
        let id = copy_of(&mut s, "sofa-futon");
        s.execute("library.edit", &json!({"item": id, "name": "Guest futon", "keywords": ["den"]})).unwrap();
        s.execute("library.edit", &json!({"item": id, "notes": "small room"})).unwrap();
        let rec = copy_json(&s, &id);
        assert_eq!(rec["name"], json!("Guest futon"), "{rec}");
        assert_eq!(rec["keywords"], json!(["den"]), "{rec}");
        assert_eq!(rec["notes"], json!("small room"), "{rec}");
        // A settings edit replaces only the keys it names, so a second edit leaves the first alone.
        let material_id = add_fixture(&mut s, material_item());
        let m = copy_of(&mut s, &material_id);
        let before = copy_json(&s, &m);
        let r = s.execute("library.edit", &json!({"item": m, "material": {"roughness": 0.4}})).unwrap();
        assert_eq!(r["material"]["roughness"], json!(0.4), "{r}");
        let after = copy_json(&s, &m);
        for key in ["class", "colour", "metalness", "transparency", "size"] {
            if !before["material"][key].is_null() {
                assert_eq!(after["material"][key], before["material"][key], "{key}");
            }
        }
    }

    #[test]
    fn edit_refuses_out_of_range_and_wrong_kind() {
        let dir = TempDir::new("library-edit-refusals");
        let mut s = session(&dir);
        let id = copy_of(&mut s, "sofa-futon");
        let before = copy_json(&s, &id);
        // The wrong kind: this copy is not a material or a light.
        assert!(s.execute("library.edit", &json!({"item": id, "material": {"roughness": 0.4}})).is_err());
        assert!(s.execute("library.edit", &json!({"item": id, "light": {"lumens": 800.0}})).is_err());
        // Out of range, and a key that is not one of the settings'.
        let material_id = add_fixture(&mut s, material_item());
        let m = copy_of(&mut s, &material_id);
        let m_before = copy_json(&s, &m);
        assert!(s.execute("library.edit", &json!({"item": m, "material": {"roughness": 2.0}})).is_err());
        assert!(s.execute("library.edit", &json!({"item": m, "material": {"color": "red"}})).is_err());
        assert!(s.execute("library.edit", &json!({"item": m, "material": {"nonsense": 1}})).is_err());
        assert_eq!(copy_json(&s, &m), m_before, "a refusal changes nothing");
        assert_eq!(copy_json(&s, &id), before, "a refusal changes nothing");
    }

    #[test]
    fn edit_material_colour_reads_back_hex() {
        let dir = TempDir::new("library-edit-hex");
        let mut s = session(&dir);
        let item =
            s.execute("material.new", &json!({"name": "Sea glass", "class": "glass", "color": "#3fa7a0", "transparency": 0.6})).unwrap()["item"]
                .as_str()
                .unwrap()
                .to_string();
        let r = s.execute("library.edit", &json!({"item": item, "material": {"roughness": 0.5, "color": "#336699"}})).unwrap();
        assert_eq!(r["material"]["color"], json!("#336699"), "{r}");
        let m = s.execute("library.item", &json!({"item": item})).unwrap()["item"]["material"].clone();
        assert_eq!((&m["color"], &m["roughness"], &m["transparency"]), (&json!("#336699"), &json!(0.5), &json!(0.6)), "{m}");
        assert_eq!(copy_json(&s, &item)["material"]["colour"], json!([51, 102, 153]));
        assert!(s.execute("library.edit", &json!({"item": item, "material": {"transparency": 0.99}})).is_err());
        // A pattern is taken in the spelling the replies use.
        let pattern = json!({"shape": "square", "layout": "grid", "tile": [0.1, 0.1], "colors": ["#336699", [1, 2, 3]],
            "grout": {"width": 0.01, "color": "#cccccc"}});
        let r = s.execute("library.edit", &json!({"item": item, "material": {"pattern": pattern}})).unwrap();
        assert_eq!(r["material"]["pattern"]["colors"], json!(["#336699", "#010203"]), "{r}");
        assert_eq!(r["material"]["pattern"]["grout"], json!({"width": 0.01, "color": "#cccccc"}), "{r}");
    }

    #[test]
    fn library_edit_refuses_a_light_kind_other_than_point_or_spot() {
        let dir = TempDir::new("library-edit-light-kind");
        let mut s = session(&dir);
        let copy = copy_of(&mut s, "lightfixture:Recessed pot light");
        let before = copy_json(&s, &copy)["light"].clone();
        assert_eq!(before["kind"], json!("spot"), "{before}");
        assert_eq!(before["lumens"].as_f64(), Some(800.0), "{before}");
        assert_eq!(before["kelvin"].as_f64(), Some(3000.0), "{before}");
        assert_eq!(before["cone"].as_f64(), Some(60.0), "{before}");
        assert!(s.execute("library.edit", &json!({"item": copy, "light": {"kind": "laser"}})).is_err());
        assert!(s.execute("library.edit", &json!({"item": copy, "light": {"falloff": 30}})).is_err());
        assert!(s.execute("library.edit", &json!({"item": copy, "light": {"cone": 175}})).is_err());
        assert_eq!(copy_json(&s, &copy)["light"], before, "a refusal changes nothing");
        s.execute("library.edit", &json!({"item": copy, "light": {"kind": "point"}})).unwrap();
        assert_eq!(copy_json(&s, &copy)["light"]["kind"], json!("point"));
    }

    /// An empty light patch writes the whole default set, so the copy can be edited from then on.
    #[test]
    fn library_edit_light_empty_patch_writes_the_default_settings() {
        let dir = TempDir::new("library-edit-light-empty");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        let r = s.execute("library.edit", &json!({"item": copy, "light": {}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(light["kind"], json!("point"), "{light}");
        assert_eq!(light["lumens"].as_f64(), Some(800.0), "{light}");
        assert_eq!(light["kelvin"].as_f64(), Some(2700.0), "{light}");
        assert_eq!(r["light"], light, "{r}");
        // And it is editable from there: a later patch keeps what the default wrote.
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 400}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(light["lumens"].as_f64(), Some(400.0), "{light}");
        assert_eq!(light["kind"], json!("point"), "{light}");
        assert_eq!(r["light"]["kelvin"].as_f64(), Some(2700.0), "{r}");
    }

    /// Out of range, wrong-typed and unknown-kind patches are refused and leave a fresh lamp copy
    /// without any light settings; none of them may read "no settings to edit" again.
    #[test]
    fn library_edit_light_refuses_out_of_range_and_leaves_the_copy_alone() {
        let dir = TempDir::new("library-edit-light-range");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        let patches = [
            json!({"lumens": -1.0}),
            json!({"lumens": MAX_LUMENS + 1.0}),
            json!({"kelvin": MIN_KELVIN - 1.0}),
            json!({"cone": -0.5}),
            json!({"cone": MAX_SPOT_ANGLE + 1.0}),
            json!({"falloff": -1.0}),
            json!({"falloff": MAX_SPOT_ANGLE + 1.0}),
            json!({"kind": "laser"}),
            json!({"kind": 5}),
            json!({"lumens": "eight hundred"}),
            json!({"lumens": 800.0, "cone": MAX_SPOT_ANGLE + 1.0}),
            json!({"lumens": 800.0, "nonsense": 1}),
        ];
        for patch in patches {
            let e = s.execute("library.edit", &json!({"item": copy, "light": patch})).unwrap_err().to_string();
            assert!(!e.contains("no settings to edit"), "{patch}: {e}");
            assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null), "{patch}");
        }
        // A value that is not finite never gets in, whatever the rest of the patch says.
        let nan = serde_json::from_str::<Value>(r#"{"lumens": 1e400}"#).unwrap_or_else(|_| json!({"lumens": f64::INFINITY}));
        assert!(s.execute("library.edit", &json!({"item": copy, "light": nan})).is_err());
        assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null));
        // The bounds themselves are admitted.
        for patch in [json!({"lumens": 0.0}), json!({"lumens": MAX_LUMENS}), json!({"kelvin": MIN_KELVIN}), json!({"kind": "spot", "cone": 30.0})] {
            let r = s.execute("library.edit", &json!({"item": copy, "light": patch})).unwrap();
            assert!(r["light"].is_object(), "{patch} {r}");
        }
    }

    /// A light patch that is not an object is refused; a `null` one is ignored, as everywhere else.
    #[test]
    fn library_edit_light_takes_only_an_object_patch() {
        let dir = TempDir::new("library-edit-light-shape");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        for patch in [json!(5), json!("pendant"), json!([]), json!(true)] {
            assert!(s.execute("library.edit", &json!({"item": copy, "light": patch})).is_err(), "{patch}");
            assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null), "{patch}");
        }
        s.execute("library.edit", &json!({"item": copy, "light": null, "name": "Renamed"})).unwrap();
        let rec = copy_json(&s, &copy);
        assert_eq!(rec["name"], json!("Renamed"), "{rec}");
        assert!(rec.get("light").is_none_or(Value::is_null), "{rec}");
    }

    /// On a copy that already has settings, a patch replaces only the keys it names, and the reply
    /// carries the whole merged light.
    #[test]
    fn library_edit_light_replaces_only_the_keys_it_names() {
        let dir = TempDir::new("library-edit-light-partial");
        let mut s = session(&dir);
        let id = add_fixture(&mut s, light_item());
        let copy = copy_of(&mut s, &id);
        let source = record_json(&s, &id)["light"].clone();
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"cone": 30.0}})).unwrap();
        assert_eq!(r["light"]["cone"].as_f64(), Some(30.0), "{r}");
        for key in ["kind", "lumens", "kelvin"] {
            assert_eq!(r["light"][key], source[key], "{key} {r}");
        }
        // Nothing else on the record moves.
        let rec = copy_json(&s, &copy);
        assert_eq!(rec["of"], json!("lightFixture"), "{rec}");
        assert_eq!(rec["name"], record_json(&s, &id)["name"], "{rec}");
    }

    /// A spot's `falloff` is not below its `cone`, and a zero cone is refused before that rule.
    #[test]
    fn library_edit_light_falloff_is_not_below_its_cone() {
        let dir = TempDir::new("library-edit-light-falloff");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        let e = s.execute("library.edit", &json!({"item": copy, "light": {"kind": "spot", "cone": 40.0, "falloff": 20.0}})).unwrap_err().to_string();
        assert!(e.contains("falloff"), "{e}");
        assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null));
        // A zero cone is refused on its own rule.
        let e = s.execute("library.edit", &json!({"item": copy, "light": {"kind": "spot", "cone": 0.0}})).unwrap_err().to_string();
        assert!(e.contains("cone"), "{e}");
        // Falloff equal to the cone is admitted, and both stay together.
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"kind": "spot", "cone": 30.0, "falloff": 30.0}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!((light["kind"].as_str(), light["cone"].as_f64(), light["falloff"].as_f64()), (Some("spot"), Some(30.0), Some(30.0)), "{light}");
        assert_eq!(r["light"]["falloff"].as_f64(), Some(30.0), "{r}");
    }

    #[test]
    fn edit_refuses_a_stock_item() {
        let dir = TempDir::new("library-edit-stock");
        let mut s = session(&dir);
        let before = record_json(&s, "sofa-futon");
        let e = s.execute("library.edit", &json!({"item": "sofa-futon", "name": "Renamed"})).unwrap_err().to_string();
        assert!(e.contains("read-only"), "{e}");
        assert_eq!(record_json(&s, "sofa-futon"), before);
    }

    #[test]
    fn copy_of_a_copy_keeps_its_edits() {
        let dir = TempDir::new("library-copy-of-copy");
        let mut s = session(&dir);
        let a = copy_of(&mut s, "sofa-futon");
        s.execute("library.edit", &json!({"item": a, "name": "Den futon", "size": [1.9, 0.95, 0.85], "notes": "for the den"})).unwrap();
        let b = copy_of(&mut s, &a);
        s.execute("library.delete", &json!({"item": a})).unwrap();
        let rec = copy_json(&s, &b);
        assert_eq!(rec["name"], json!("Den futon"), "{rec}");
        assert_eq!(rec["size"], json!([1.9, 0.95, 0.85]), "{rec}");
        assert_eq!(rec["notes"], json!("for the den"), "{rec}");
    }

    #[test]
    fn library_add_a_closed_polyline_makes_a_molding_item() {
        let dir = TempDir::new("library-add-molding");
        let mut s = session(&dir);
        let h = pline(&mut s, json!([[0, 0], [0.02, 0], [0.02, 0.05], [0, 0.07]]), true);
        let r = s.execute("library.add", &json!({"objects": [h], "name": "Wainscot cap", "kind": "molding"})).unwrap();
        assert_eq!(r, json!({"item": "user:wainscot-cap", "objects": 1}));
        let it = s.execute("library.item", &json!({"item": "user:wainscot-cap"})).unwrap();
        let it = &it["item"];
        assert_eq!((it["kind"].as_str(), it["folder"].as_str()), (Some("molding"), Some("Moldings")));
        assert!((it["size"][0].as_f64().unwrap() - 0.02).abs() < 1e-9 && (it["size"][2].as_f64().unwrap() - 0.07).abs() < 1e-9);
        let p = crate::library::molding::profile_of(&s.library, "user:wainscot-cap").unwrap();
        assert_eq!(p.points.len(), 4);
        // A clockwise polyline away from the origin is reversed and moved to it.
        let h = pline(&mut s, json!([[5, 5], [5, 5.07], [5.02, 5.05], [5.02, 5]]), true);
        let r = s.execute("library.add", &json!({"objects": [h], "name": "Flipped", "kind": "molding"})).unwrap();
        assert_eq!(r["item"], json!("user:flipped"));
        let p = crate::library::molding::profile_of(&s.library, "user:flipped").unwrap();
        assert!(cadcraft_arch::molding_profile::validate_profile(&p.points).is_ok());
        // Without `kind` library.add still makes a group (here refused: no such object).
        assert!(s.execute("library.add", &json!({"objects": ["f9"], "name": "G"})).is_err());
    }

    #[test]
    fn library_add_groups_a_cabinet_and_a_fixture() {
        let dir = TempDir::new("library-add-mixed-group");
        let mut s = session(&dir);
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        s.execute("wall", &json!({"points": ring, "thickness": 0.2, "exterior": true})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 1.0})).unwrap();
        s.execute("fixture", &json!({"kind": "toilet", "at": [2.0, 2.0]})).unwrap();
        s.execute("library.place", &json!({"item": "armchair", "at": [0.5, 0.5]})).unwrap();

        let r = s.execute("library.add", &json!({"objects": ["f0", "cb0", "fx0"], "name": "Mixed"})).unwrap();
        assert_eq!(r["objects"], json!(3), "{r}");

        let file = crate::library::user::read_user_file(&s.library.user_dir().unwrap(), "user:mixed").unwrap();
        let pos = file.objects.cabinets[0]["position"].as_object().unwrap();
        let doc = s.doc().unwrap();
        let furnishing = doc.arch.furnishings[0].clone();
        let cabinet = doc.arch.cabinets[0].clone();
        let fixture = doc.arch.fixtures[0].clone();
        let xs = [furnishing.at[0], cabinet.position.x, fixture.position.x];
        let ys = [furnishing.at[1], cabinet.position.y, fixture.position.y];
        let center = [
            (xs.iter().copied().fold(f64::INFINITY, f64::min) + xs.iter().copied().fold(f64::NEG_INFINITY, f64::max)) / 2.0,
            (ys.iter().copied().fold(f64::INFINITY, f64::min) + ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)) / 2.0,
        ];
        assert!((pos["x"].as_f64().unwrap() - (cabinet.position.x - center[0])).abs() < 1e-9, "{pos:?}");
        assert!((pos["y"].as_f64().unwrap() - (cabinet.position.y - center[1])).abs() < 1e-9, "{pos:?}");

        let placed = s.execute("library.place", &json!({"item": "user:mixed", "at": [6.0, 1.0]})).unwrap();
        assert_eq!(placed["cabinets"].as_array().map(Vec::len), Some(1), "{placed}");
        assert_eq!(placed["fixtures"].as_array().map(Vec::len), Some(1), "{placed}");
        let doc = s.doc().unwrap();
        let new_cab = &doc.arch.cabinets[1];
        let new_fix = &doc.arch.fixtures[1];
        assert!((new_cab.position.x - (pos["x"].as_f64().unwrap() + 6.0)).abs() < 1e-9, "{new_cab:?}");
        assert!((new_cab.position.y - (pos["y"].as_f64().unwrap() + 1.0)).abs() < 1e-9, "{new_cab:?}");
        assert!((new_fix.position.x - (file.objects.fixtures[0]["position"]["x"].as_f64().unwrap() + 6.0)).abs() < 1e-9, "{new_fix:?}");
        assert!((new_fix.position.y - (file.objects.fixtures[0]["position"]["y"].as_f64().unwrap() + 1.0)).abs() < 1e-9, "{new_fix:?}");

        let icon = s.execute("library.icon", &json!({"item": "user:mixed", "cache": false})).unwrap();
        assert_eq!(icon["drawn"], "mesh", "{icon}");
    }

    #[test]
    fn library_add_molding_refusals() {
        let dir = TempDir::new("library-add-molding-refusals");
        let mut s = session(&dir);
        let open = pline(&mut s, json!([[0, 0], [0.02, 0], [0.02, 0.05]]), false);
        let bow = pline(&mut s, json!([[0, 0], [0.02, 0.05], [0.02, 0], [0, 0.05]]), true);
        let ok = pline(&mut s, json!([[0, 0], [0.02, 0], [0.02, 0.05], [0, 0.07]]), true);
        let line = handle(&mut s, "line", json!({"points": [[0, 0], [1, 1]]}));
        let cases = [
            json!({"objects": [open], "name": "A", "kind": "molding"}),
            json!({"objects": [bow], "name": "B", "kind": "molding"}),
            json!({"objects": [line], "name": "C", "kind": "molding"}),
            json!({"objects": [ok.clone(), ok.clone()], "name": "D", "kind": "molding"}),
            json!({"objects": ["FFFFFF"], "name": "E", "kind": "molding"}),
            json!({"objects": ["cb0"], "name": "F", "kind": "molding"}),
            json!({"objects": [], "name": "G", "kind": "molding"}),
            json!({"objects": [ok.clone()], "name": "H", "kind": "bogus"}),
            json!({"objects": [ok], "kind": "molding"}),
        ];
        for c in cases {
            assert!(s.execute("library.add", &c).is_err(), "{c}");
        }
        let found = s.execute("library", &json!({"chips": [{"kind": "category", "value": "User catalog"}]})).unwrap();
        assert_eq!(found["total"], json!(0));
    }

    #[test]
    fn library_edit_sets_ports_on_a_combo_copy_only() {
        let dir = TempDir::new("library-edit-combo-ports");
        let mut s = session(&dir);
        // Copy the built-in combination-plate device and set its ports.
        let combo = copy_of(&mut s, "device:combo");
        let before = copy_json(&s, &combo);
        let r = s.execute("library.edit", &json!({"item": combo, "device": {"ports": ["data", "coax", "hdmi"], "gangs": 2}})).unwrap();
        assert_eq!(r["device"]["ports"], json!(["data", "coax", "hdmi"]), "{r}");
        assert_eq!(r["device"]["gangs"], json!(2), "{r}");
        let after = copy_json(&s, &combo);
        assert_eq!(after["device"]["ports"], json!(["data", "coax", "hdmi"]), "{after}");
        assert_eq!(after["device"]["gangs"], json!(2), "{after}");
        // The style is unchanged (the source device's style, not a combo marker).
        assert_eq!(after["device"]["style"], before["device"]["style"], "{after}");
        // Ports on a non-combo device are refused.
        let duplex = copy_of(&mut s, "device:duplex");
        let duplex_before = copy_json(&s, &duplex);
        let e = s.execute("library.edit", &json!({"item": duplex, "device": {"ports": ["data"]}})).unwrap_err().to_string();
        assert!(e.contains("only on a combination plate"), "{e}");
        assert_eq!(copy_json(&s, &duplex), duplex_before, "a refusal changes nothing");
        // Other device settings still work on the non-combo copy.
        s.execute("library.edit", &json!({"item": duplex, "device": {"style": "decorator", "gangs": 2}})).unwrap();
        let duplex_after = copy_json(&s, &duplex);
        assert_eq!(duplex_after["device"]["style"], json!("decorator"), "{duplex_after}");
        assert_eq!(duplex_after["device"]["gangs"], json!(2), "{duplex_after}");
    }

    /// The plate kind is read from the copy's source, and a copy of a copy carries that source
    /// forward, so ports are admitted two levels down and the reply is what the file holds.
    #[test]
    fn library_edit_device_ports_on_a_copy_of_a_copy_of_a_combination_plate() {
        let dir = TempDir::new("library-edit-combo-ports-of-copy");
        let mut s = session(&dir);
        let first = copy_of(&mut s, "device:combo");
        let second = copy_of(&mut s, &first);
        assert_eq!(copy_json(&s, &second)["of"], json!("device"), "{second}");
        let ports = json!(["data", "coax", "hdmi"]);
        let r = s.execute("library.edit", &json!({"item": second, "device": {"ports": ports, "gangs": 3}})).unwrap();
        assert_eq!(r["device"]["ports"], ports, "{r}");
        assert_eq!(r["device"]["gangs"], json!(3), "{r}");
        let after = copy_json(&s, &second);
        assert_eq!(after["device"]["ports"], ports, "{after}");
        assert_eq!(after["device"]["gangs"], json!(3), "{after}");
        // A second session on the same folder reads exactly what the reply said.
        let again = session(&dir);
        assert_eq!(copy_json(&again, &second)["device"], after["device"], "the file on disk is the reply");
    }

    /// A copy of a duplex plate stays a duplex copy whatever words `style` carries: the rule reads
    /// the device kind from the copy's source, never from the plate style (the shape of the fault
    /// `is_combo(style)` had).
    #[test]
    fn library_edit_device_ports_are_refused_despite_a_combo_style() {
        let dir = TempDir::new("library-edit-combo-ports-style-words");
        let mut s = session(&dir);
        let duplex = copy_of(&mut s, "device:duplex");
        let before = copy_json(&s, &duplex);
        let patches = [
            json!({"style": "combo", "ports": ["data"]}),
            json!({"style": "combination plate", "ports": ["data"]}),
            json!({"style": "decorator", "ports": ["data"]}),
            json!({"ports": ["data"], "style": "combo"}),
        ];
        for patch in patches {
            let e = s.execute("library.edit", &json!({"item": duplex, "device": patch.clone()})).unwrap_err().to_string();
            assert!(e.contains("only on a combination plate"), "{patch}: {e}");
            assert_eq!(copy_json(&s, &duplex), before, "{patch}");
        }
        // Without ports the same copy is editable, so the refusal is about the list, not the copy.
        let r = s.execute("library.edit", &json!({"item": duplex, "device": {"style": "combo"}})).unwrap();
        assert_eq!(r["device"]["style"], json!("combo"), "{r}");
    }

    /// `gangs` is a whole number from 1 to 4 and `style` is text: nothing else about them is
    /// admitted, and every refusal leaves the copy as it was.
    #[test]
    fn library_edit_device_refuses_gangs_and_styles_outside_their_ranges() {
        let dir = TempDir::new("library-edit-device-gangs-style");
        let mut s = session(&dir);
        let duplex = copy_of(&mut s, "device:duplex");
        let before = copy_json(&s, &duplex);
        let patches = [
            json!({"gangs": 0}),
            json!({"gangs": 5}),
            json!({"gangs": 2.5}),
            json!({"gangs": "two"}),
            json!({"style": ""}),
            json!({"style": 5}),
            json!({"style": "decorator", "gangs": 2.5}),
        ];
        for patch in patches {
            let e = s.execute("library.edit", &json!({"item": duplex, "device": patch.clone()})).unwrap_err().to_string();
            assert!(!e.contains("no settings to edit"), "{patch}: {e}");
            assert_eq!(copy_json(&s, &duplex), before, "{patch}");
        }
        // The bounds themselves are admitted.
        for gangs in [1.0, 4.0] {
            let r = s.execute("library.edit", &json!({"item": duplex, "device": {"gangs": gangs}})).unwrap();
            assert_eq!(r["device"]["gangs"].as_f64(), Some(gangs), "{r}");
        }
        s.execute("library.edit", &json!({"item": duplex, "device": {"style": "decorator"}})).unwrap();
        assert_eq!(copy_json(&s, &duplex)["device"]["style"], json!("decorator"));
    }

    /// `gangs` is an integer field on the record, so a whole number written as a float is stored
    /// as a whole number and a fresh session on the same folder reads the same value back.
    #[test]
    fn library_edit_device_gangs_written_as_a_whole_float_round_trips() {
        let dir = TempDir::new("library-edit-device-gangs-whole-float");
        let mut s = session(&dir);
        let duplex = copy_of(&mut s, "device:duplex");
        for gangs in [1.0, 4.0] {
            let r = s.execute("library.edit", &json!({"item": duplex, "device": {"gangs": gangs}})).unwrap();
            assert_eq!(r["device"]["gangs"].as_f64(), Some(gangs), "{r}");
            let stored = copy_json(&s, &duplex);
            assert_eq!(stored["device"]["gangs"].as_f64(), Some(gangs), "{stored}");
        }
        let again = session(&dir);
        assert_eq!(copy_json(&again, &duplex)["device"]["gangs"].as_f64(), Some(4.0));
    }

    /// A `gangs` that is not a whole number inside the range is refused however it is written, and
    /// the copy keeps the settings it had.
    #[test]
    fn library_edit_device_gangs_refuses_a_fraction_at_any_size() {
        let dir = TempDir::new("library-edit-device-gangs-fraction");
        let mut s = session(&dir);
        let duplex = copy_of(&mut s, "device:duplex");
        let before = copy_json(&s, &duplex);
        let patches = [json!({"gangs": 2.5}), json!({"gangs": 0.0}), json!({"gangs": -1.0}), json!({"gangs": 4.0000001})];
        for patch in patches {
            let e = s.execute("library.edit", &json!({"item": duplex, "device": patch.clone()})).unwrap_err().to_string();
            assert!(!e.contains("no settings to edit"), "{patch}: {e}");
            assert_eq!(copy_json(&s, &duplex), before, "{patch}");
        }
    }

    /// A whole-float `gangs` survives a copy of that copy, which still says what it copies.
    #[test]
    fn library_edit_device_gangs_whole_float_survives_a_copy_of_a_copy() {
        let dir = TempDir::new("library-edit-device-gangs-whole-float-copy");
        let mut s = session(&dir);
        let first = copy_of(&mut s, "device:duplex");
        s.execute("library.edit", &json!({"item": first, "device": {"gangs": 3.0}})).unwrap();
        let second = copy_of(&mut s, &first);
        let rec = copy_json(&s, &second);
        assert_eq!(rec["of"], json!("device"), "{rec}");
        assert_eq!(rec["device"]["gangs"].as_f64(), Some(3.0), "{rec}");
    }

    /// On a real combination plate the ports list itself is still bounded: at most six entries, each
    /// one of the five names, and never something that is not a list of names.
    #[test]
    fn library_edit_device_ports_on_a_combination_plate_are_bounded() {
        let dir = TempDir::new("library-edit-combo-ports-rules");
        let mut s = session(&dir);
        let combo = copy_of(&mut s, "device:combo");
        let before = copy_json(&s, &combo);
        let patches = [
            json!({"ports": ["data", "phone", "coax", "hdmi", "usb", "data", "hdmi"]}),
            json!({"ports": ["printer"]}),
            json!({"ports": "data"}),
            json!({"ports": ["data", 5]}),
            json!({"ports": [[]]}),
            json!({"ports": [null]}),
        ];
        for patch in patches {
            let e = s.execute("library.edit", &json!({"item": combo, "device": patch.clone()})).unwrap_err().to_string();
            assert!(e.contains("ports"), "{patch}: {e}");
            assert_eq!(copy_json(&s, &combo), before, "{patch}");
        }
        // The whole permitted set, then a subset of it, both admitted.
        let full = json!(["data", "phone", "coax", "hdmi", "usb"]);
        let r = s.execute("library.edit", &json!({"item": combo, "device": {"ports": full.clone()}})).unwrap();
        assert_eq!(r["device"]["ports"], full, "{r}");
        let one = json!(["usb"]);
        let r = s.execute("library.edit", &json!({"item": combo, "device": {"ports": one.clone()}})).unwrap();
        assert_eq!(r["device"]["ports"], one, "{r}");
        // An empty list is admitted on a combination plate too.
        let r = s.execute("library.edit", &json!({"item": combo, "device": {"ports": []}})).unwrap();
        assert_eq!(r["device"]["ports"], json!([]), "{r}");
    }

    /// Off a combination plate the empty list is the one ports value admitted, and every other
    /// request that carries a list is refused before anything is written.
    #[test]
    fn library_edit_device_admits_only_an_empty_ports_list_off_a_combination_plate() {
        let dir = TempDir::new("library-edit-device-empty-ports");
        let mut s = session(&dir);
        let duplex = copy_of(&mut s, "device:duplex");
        let before = copy_json(&s, &duplex);
        let patches = [json!({"ports": ["data"]}), json!({"ports": ["usb", "usb"]}), json!({"ports": ["data"], "gangs": 1})];
        for patch in patches {
            let e = s.execute("library.edit", &json!({"item": duplex, "device": patch.clone()})).unwrap_err().to_string();
            assert!(e.contains("only on a combination plate"), "{patch}: {e}");
            assert_eq!(copy_json(&s, &duplex), before, "{patch}");
        }
        let r = s.execute("library.edit", &json!({"item": duplex, "device": {"ports": [], "gangs": 2}})).unwrap();
        assert_eq!(r["device"]["ports"], json!([]), "{r}");
        assert_eq!(r["device"]["gangs"], json!(2), "{r}");
        assert_eq!(copy_json(&s, &duplex)["device"]["ports"], json!([]), "{r}");
    }

    /// A `device` patch is one object or nothing: a patch that is not an object is refused, a null
    /// one is ignored, and neither leaves the copy with settings it did not have.
    #[test]
    fn library_edit_device_takes_only_an_object_patch() {
        let dir = TempDir::new("library-edit-device-patch-shape");
        let mut s = session(&dir);
        let duplex = copy_of(&mut s, "device:duplex");
        let before = copy_json(&s, &duplex);
        for patch in [json!(5), json!("decorator"), json!([]), json!(true)] {
            assert!(s.execute("library.edit", &json!({"item": duplex, "device": patch.clone()})).is_err(), "{patch}");
            assert_eq!(copy_json(&s, &duplex), before, "{patch}");
        }
        s.execute("library.edit", &json!({"item": duplex, "device": null, "name": "Renamed"})).unwrap();
        let rec = copy_json(&s, &duplex);
        assert_eq!(rec["name"], json!("Renamed"), "{rec}");
        assert_eq!(rec["device"], before["device"], "{rec}");
    }

    #[test]
    fn library_add_molding_small_and_large_profiles() {
        let dir = TempDir::new("library-add-molding-size");
        let mut s = session(&dir);
        // Too small: width < 0.002 m
        let h = pline(&mut s, json!([[0, 0], [0.001, 0], [0.001, 0.05], [0, 0.05]]), true);
        let e = s.execute("library.add", &json!({"objects": [h], "name": "Too small", "kind": "molding"})).unwrap_err().to_string();
        assert!(e.contains("width") || e.contains("range") || e.contains("profile"), "{e}");
        // Too large: height > 0.5 m
        let h = pline(&mut s, json!([[0, 0], [0.02, 0], [0.02, 0.6], [0, 0.6]]), true);
        let e = s.execute("library.add", &json!({"objects": [h], "name": "Too large", "kind": "molding"})).unwrap_err().to_string();
        assert!(e.contains("height") || e.contains("range") || e.contains("profile"), "{e}");
        // Just right: 0.02 x 0.05 m
        let h = pline(&mut s, json!([[0, 0], [0.02, 0], [0.02, 0.05], [0, 0.05]]), true);
        let r = s.execute("library.add", &json!({"objects": [h], "name": "Just right", "kind": "molding"})).unwrap();
        assert_eq!(r["item"], json!("user:just-right"));
    }

    /// The first light settings a lamp copy is given travel on: a copy of that copy carries the whole
    /// light object, and the record still says what kind it copies.
    #[test]
    fn library_edit_light_defaults_survive_a_copy_of_the_copy() {
        let dir = TempDir::new("library-edit-light-copy-of-copy");
        let mut s = session(&dir);
        let lamp = bare_lamp(&mut s);
        s.execute("library.edit", &json!({"item": lamp, "light": {"lumens": 1000, "kelvin": 3000}})).unwrap();
        let written = copy_json(&s, &lamp)["light"].clone();
        // A second session on the same folder reads exactly what was written.
        let again = session(&dir);
        assert_eq!(copy_json(&again, &lamp)["light"], written, "the file on disk is the reply");
        let copy = copy_of(&mut s, &lamp);
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(light["kind"], json!("point"), "{light}");
        assert_eq!(light["lumens"].as_f64(), Some(1000.0), "{light}");
        assert_eq!(light["kelvin"].as_f64(), Some(3000.0), "{light}");
        // This fixture is a lamp model without a `light` record, so the copy says what it copies
        // from the record's own kind, not from a settings object.
        let copied = copy_json(&s, &copy);
        assert_eq!(copied["of"], json!("symbol"), "{copied}");
    }

    /// Values a light record cannot hold are refused, whatever key carries them, and none of them
    /// writes a half-set light.
    #[test]
    fn library_edit_light_refuses_values_a_light_record_cannot_store() {
        let dir = TempDir::new("library-edit-light-hostile");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        let patches = [
            json!({"lumens": f64::MAX}),
            json!({"kelvin": true}),
            json!({"cone": {}}),
            json!({"lumens": []}),
            json!({"lumens": [1000]}),
            json!({"cone": "sixty"}),
        ];
        for patch in patches {
            let e = s.execute("library.edit", &json!({"item": copy, "light": patch})).unwrap_err().to_string();
            assert!(!e.contains("no settings to edit"), "{patch}: {e}");
            assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null), "{patch}");
        }
    }

    /// A refusal inside a light patch leaves the whole edit alone: the name in the same request is
    /// not written either, and the copy stays without a `light` until the whole request is admitted.
    #[test]
    fn library_edit_light_refusal_leaves_the_whole_edit_unchanged() {
        let dir = TempDir::new("library-edit-light-atomic");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        let e = s.execute("library.edit", &json!({"item": copy, "name": "Renamed", "light": {"lumens": 500, "cone": -0.5}})).unwrap_err().to_string();
        assert!(e.contains("cone"), "{e}");
        let rec = copy_json(&s, &copy);
        assert_ne!(rec["name"], json!("Renamed"), "{rec}");
        assert!(rec.get("light").is_none_or(Value::is_null), "{rec}");
        // The same edit with an admitted value writes both.
        let r = s.execute("library.edit", &json!({"item": copy, "name": "Renamed", "light": {"lumens": 500}})).unwrap();
        assert_eq!(r["name"], json!("Renamed"), "{r}");
        assert_eq!(r["light"]["lumens"].as_f64(), Some(500.0), "{r}");
        let rec = copy_json(&s, &copy);
        assert_eq!((rec["name"].clone(), rec["light"]["lumens"].as_f64()), (json!("Renamed"), Some(500.0)), "{rec}");
    }

    /// Settings an edit wrote onto a lamp copy do not change what it copies, at any number of
    /// levels: every copy still says it copies the lamp model, and carries the light settings on.
    #[test]
    fn library_edit_light_a_lamp_copy_still_says_what_it_copies_at_every_level() {
        let dir = TempDir::new("library-edit-light-copy-word");
        let mut s = session(&dir);
        let lamp = bare_lamp(&mut s);
        s.execute("library.edit", &json!({"item": lamp, "light": {"lumens": 1200}})).unwrap();
        let first = copy_of(&mut s, &lamp);
        let first_rec = copy_json(&s, &first);
        assert_eq!(first_rec["of"], json!("symbol"), "{first_rec}");
        assert_eq!(first_rec["light"]["lumens"].as_f64(), Some(1200.0), "{first_rec}");
        let second = copy_of(&mut s, &first);
        let rec = copy_json(&s, &second);
        assert_eq!(rec["of"], json!("symbol"), "{rec}");
        assert_eq!(rec["light"]["kind"].as_str(), Some("point"), "{rec}");
        assert_eq!(rec["light"]["lumens"].as_f64(), Some(1200.0), "{rec}");
    }

    /// A spot's geometry, temperature and lumens travel through a reload and a later partial edit:
    /// only the keys the request names are replaced.
    #[test]
    fn library_edit_light_a_spot_round_trips_through_a_reload() {
        let dir = TempDir::new("library-edit-light-spot-round-trip");
        let mut s = session(&dir);
        let lamp = bare_lamp(&mut s);
        s.execute(
            "library.edit",
            &json!({"item": lamp, "light": {"kind": "spot", "cone": 30.0, "falloff": 45.0, "lumens": 900.0, "kelvin": 2700.0}}),
        )
        .unwrap();
        let mut again = session(&dir);
        let written = copy_json(&again, &lamp)["light"].clone();
        assert_eq!(written["kind"].as_str(), Some("spot"), "{written}");
        assert_eq!(written["cone"].as_f64(), Some(30.0), "{written}");
        assert_eq!(written["falloff"].as_f64(), Some(45.0), "{written}");
        let r = again.execute("library.edit", &json!({"item": lamp, "light": {"lumens": 400.0}})).unwrap();
        let light = copy_json(&again, &lamp)["light"].clone();
        assert_eq!(
            (light["kind"].as_str(), light["cone"].as_f64(), light["falloff"].as_f64(), light["lumens"].as_f64()),
            (Some("spot"), Some(30.0), Some(45.0), Some(400.0)),
            "{light}"
        );
        assert_eq!(r["light"]["falloff"].as_f64(), Some(45.0), "{r}");
    }

    /// A magnitude beyond the command's own range is refused like any other out-of-range value, so
    /// a lamp copy is never left with a half-written light; an in-range value is still admitted.
    #[test]
    fn library_edit_light_refuses_extreme_magnitudes() {
        let dir = TempDir::new("library-edit-light-extreme");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        for patch in
            [json!({"lumens": 1e308}), json!({"lumens": -1e308}), json!({"kelvin": 1e308}), json!({"cone": 1e308}), json!({"falloff": -1e308})]
        {
            let e = s.execute("library.edit", &json!({"item": copy, "light": patch})).unwrap_err().to_string();
            assert!(!e.contains("no settings to edit"), "{patch}: {e}");
            assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null), "{patch}");
        }
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 500.0}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(light["lumens"].as_f64(), Some(500.0), "{light}");
        assert_eq!(r["light"]["lumens"].as_f64(), Some(500.0), "{r}");
    }

    /// A device copy of a copy still says it copies a device, and its settings are editable there:
    /// carrying `of` forward does not demote a stock item's kind.
    #[test]
    fn library_edit_device_a_copy_of_a_copy_still_says_it_copies_a_device() {
        let dir = TempDir::new("library-edit-device-copy-word");
        let mut s = session(&dir);
        let device = copy_of(&mut s, "device:duplex");
        assert_eq!(copy_json(&s, &device)["of"], json!("device"), "{device}");
        let again = copy_of(&mut s, &device);
        let rec = copy_json(&s, &again);
        assert_eq!(rec["of"], json!("device"), "{rec}");
        let r = s.execute("library.edit", &json!({"item": again, "device": {"gangs": 3}})).unwrap();
        assert_eq!(r["device"]["gangs"], json!(3), "{r}");
        assert_eq!(copy_json(&s, &again)["device"]["gangs"], json!(3), "{r}");
    }

    /// `kind` is one of two keywords, not free text: every shape a request can carry is refused
    /// unless it is one of those names, whatever case or spacing it uses, and the copy keeps the
    /// light it had.
    #[test]
    fn library_edit_light_kind_takes_only_the_two_keywords() {
        let dir = TempDir::new("library-edit-light-kind-shapes");
        let mut s = session(&dir);
        let copy = copy_of(&mut s, "lightfixture:Recessed pot light");
        let before = copy_json(&s, &copy)["light"].clone();
        assert_eq!(before["kind"], json!("spot"), "{before}");
        for kind in
            [json!("laser"), json!("Point"), json!("SPOT"), json!(""), json!("  "), json!("spot light"), json!(5), json!(true), json!([]), json!({})]
        {
            let patch = json!({"kind": kind});
            let e = s.execute("library.edit", &json!({"item": copy, "light": patch.clone()})).unwrap_err().to_string();
            assert!(e.contains("kind"), "{patch}: {e}");
            assert_eq!(copy_json(&s, &copy)["light"], before, "{patch}");
        }
        // The two keywords are still admitted, unchanged by any of the refusals above.
        for kind in ["spot", "point"] {
            s.execute("library.edit", &json!({"item": copy, "light": {"kind": kind}})).unwrap();
            assert_eq!(copy_json(&s, &copy)["light"]["kind"], json!(kind), "{kind}");
        }
    }

    /// The ranges are the lightfixture command's own, and their edges are admitted: the last value
    /// inside each is written, the next one out is refused and changes nothing.
    #[test]
    fn library_edit_light_admits_the_bounds_and_refuses_past_them() {
        let dir = TempDir::new("library-edit-light-bounds");
        let mut s = session(&dir);
        let copy = copy_of(&mut s, "lightfixture:Recessed pot light");
        let r = s
            .execute(
                "library.edit",
                &json!({"item": copy, "light": {"lumens": MAX_LUMENS, "kelvin": MIN_KELVIN, "cone": MAX_SPOT_ANGLE, "falloff": MAX_SPOT_ANGLE}}),
            )
            .unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(
            (light["lumens"].as_f64(), light["kelvin"].as_f64(), light["cone"].as_f64(), light["falloff"].as_f64()),
            (Some(MAX_LUMENS), Some(MIN_KELVIN), Some(MAX_SPOT_ANGLE), Some(MAX_SPOT_ANGLE)),
            "{light}"
        );
        assert_eq!(r["light"], light, "{r}");
        for patch in [
            json!({"lumens": MAX_LUMENS + 1.0}),
            json!({"kelvin": MAX_KELVIN + 1.0}),
            json!({"lumens": -1.0}),
            json!({"kelvin": MIN_KELVIN - 1.0}),
            json!({"cone": MAX_SPOT_ANGLE + 1.0}),
            json!({"falloff": MAX_SPOT_ANGLE + 1.0}),
        ] {
            let before = copy_json(&s, &copy)["light"].clone();
            assert!(s.execute("library.edit", &json!({"item": copy, "light": patch.clone()})).is_err(), "{patch}");
            assert_eq!(copy_json(&s, &copy)["light"], before, "{patch}");
        }
    }

    /// The falloff rule is judged against the cone already stored in the copy, not against a cone the
    /// request happens to name: widening the cone re-raises the bar, and a narrower one still admits
    /// the falloff that is above it.
    #[test]
    fn library_edit_light_the_falloff_rule_follows_the_cone_already_stored() {
        let dir = TempDir::new("library-edit-light-falloff-follows-cone");
        let mut s = session(&dir);
        let copy = copy_of(&mut s, "lightfixture:Recessed pot light");
        s.execute("library.edit", &json!({"item": copy, "light": {"cone": 120.0, "falloff": 120.0}})).unwrap();
        let before = copy_json(&s, &copy)["light"].clone();
        assert_eq!(before["cone"].as_f64(), Some(120.0), "{before}");
        // A falloff below the stored cone is refused even though the request names no cone.
        let e = s.execute("library.edit", &json!({"item": copy, "light": {"falloff": 119.0}})).unwrap_err().to_string();
        assert!(e.contains("falloff"), "{e}");
        assert_eq!(copy_json(&s, &copy)["light"], before);
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"falloff": 130.0}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!((light["cone"].as_f64(), light["falloff"].as_f64()), (Some(120.0), Some(130.0)), "{light}");
        assert_eq!(r["light"]["falloff"].as_f64(), Some(130.0), "{r}");
        // A narrower cone under that falloff is admitted: falloff must not be *below* the cone.
        s.execute("library.edit", &json!({"item": copy, "light": {"cone": 45.0}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!((light["cone"].as_f64(), light["falloff"].as_f64()), (Some(45.0), Some(130.0)), "{light}");
    }

    /// A patch is judged as one object: an admitted key beside a refused one writes neither, at any
    /// position in the patch, and the copy keeps the light it had.
    #[test]
    fn library_edit_light_a_refusal_never_leaves_a_half_written_light() {
        let dir = TempDir::new("library-edit-light-atomic-patch");
        let mut s = session(&dir);
        let copy = copy_of(&mut s, "lightfixture:Recessed pot light");
        let before = copy_json(&s, &copy)["light"].clone();
        let patches = [
            json!({"lumens": 1500.0, "kind": "laser"}),
            json!({"kind": "laser", "lumens": 1500.0}),
            json!({"kind": "spot", "lumens": -1.0}),
            json!({"lumens": MAX_LUMENS + 1.0, "cone": 90.0}),
            json!({"cone": 0.0, "lumens": 1500.0}),
        ];
        for patch in patches {
            assert!(s.execute("library.edit", &json!({"item": copy, "light": patch.clone()})).is_err(), "{patch}");
            assert_eq!(copy_json(&s, &copy)["light"], before, "{patch}");
        }
        // The same patch without the refused key is admitted whole.
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 1500.0}})).unwrap();
        assert_eq!(r["light"]["lumens"].as_f64(), Some(1500.0), "{r}");
    }

    /// `ies` is a file name or nothing: a non-string, an empty one and a blank one are refused, and
    /// the copy keeps the light it had.
    #[test]
    fn library_edit_light_refuses_an_ies_setting_that_is_not_a_file_name() {
        let dir = TempDir::new("library-edit-light-ies");
        let mut s = session(&dir);
        let copy = copy_of(&mut s, "lightfixture:Recessed pot light");
        let before = copy_json(&s, &copy)["light"].clone();
        for ies in [json!(5), json!(true), json!([]), json!(["IES"]), json!(""), json!("   ")] {
            let e = s.execute("library.edit", &json!({"item": copy, "light": {"ies": ies.clone()}})).unwrap_err().to_string();
            assert!(e.contains("ies"), "{ies}: {e}");
            assert_eq!(copy_json(&s, &copy)["light"], before, "{ies}");
        }
        // A name is admitted and travels with the rest of the light.
        s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 1500.0}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(light["lumens"].as_f64(), Some(1500.0), "{light}");
    }

    /// A light edit writes the copy alone: the item it was copied from is untouched, and what the
    /// reply reports is what the file holds after a reload.
    #[test]
    fn library_edit_light_writes_the_copy_alone_and_reports_what_it_held() {
        let dir = TempDir::new("library-edit-light-copy-alone");
        let mut s = session(&dir);
        let source = record_json(&s, "lightfixture:Recessed pot light");
        let copy = copy_of(&mut s, "lightfixture:Recessed pot light");
        let r = s
            .execute(
                "library.edit",
                &json!({"item": copy, "light": {"kind": "spot", "lumens": 1600.0, "kelvin": 3500.0, "cone": 40.0, "falloff": 55.0}}),
            )
            .unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(r["light"], light, "{r}");
        assert_eq!(
            (light["kind"].as_str(), light["lumens"].as_f64(), light["kelvin"].as_f64(), light["cone"].as_f64(), light["falloff"].as_f64()),
            (Some("spot"), Some(1600.0), Some(3500.0), Some(40.0), Some(55.0)),
            "{light}"
        );
        let again = session(&dir);
        assert_eq!(copy_json(&again, &copy)["light"], light, "the file on disk is the reply");
        assert_eq!(record_json(&again, "lightfixture:Recessed pot light"), source, "the source is untouched");
    }

    /// Editing a material's colour with the [r, g, b] array form still replies in #rrggbb.
    #[test]
    fn edit_material_with_array_colour_replies_hex() {
        let dir = TempDir::new("library-edit-array-colour");
        let mut s = session(&dir);
        let item = s.execute("material.new", &json!({"name": "Array colour", "class": "plaster", "color": "#ffffff"})).unwrap()["item"]
            .as_str()
            .unwrap()
            .to_string();
        let r = s.execute("library.edit", &json!({"item": item, "material": {"color": [255, 128, 0]}})).unwrap();
        assert_eq!(r["material"]["color"], json!("#ff8000"), "{r}");
        let m = s.execute("library.item", &json!({"item": item})).unwrap()["item"]["material"].clone();
        assert_eq!(m["color"], json!("#ff8000"), "{m}");
        // The stored file still holds the array form.
        assert_eq!(copy_json(&s, &item)["material"]["colour"], json!([255, 128, 0]));
    }

    /// Transparency 0.95 is accepted, 0.96 is refused; the boundary is inclusive.
    #[test]
    fn edit_material_transparency_boundary() {
        let dir = TempDir::new("library-edit-transparency-boundary");
        let mut s = session(&dir);
        let item =
            s.execute("material.new", &json!({"name": "Boundary", "class": "glass", "color": "#ffffff", "transparency": 0.0})).unwrap()["item"]
                .as_str()
                .unwrap()
                .to_string();
        let r = s.execute("library.edit", &json!({"item": item, "material": {"transparency": 0.95}})).unwrap();
        assert_eq!(r["material"]["transparency"], json!(0.95), "{r}");
        let e = s.execute("library.edit", &json!({"item": item, "material": {"transparency": 0.96}})).unwrap_err().to_string();
        assert!(e.contains("transparency"), "{e}");
        // The refused edit leaves the previous value.
        let m = s.execute("library.item", &json!({"item": item})).unwrap()["item"]["material"].clone();
        assert_eq!(m["transparency"], json!(0.95), "{m}");
    }

    /// A pattern edited with hex colours survives a library reload with hex spelling intact.
    #[test]
    fn edit_material_pattern_hex_round_trip() {
        let dir = TempDir::new("library-edit-pattern-round-trip");
        let mut s = session(&dir);
        let item = s.execute("material.new", &json!({"name": "Pattern RT", "class": "tile"})).unwrap()["item"].as_str().unwrap().to_string();
        let pattern = json!({
            "shape": "square",
            "layout": "grid",
            "tile": [0.1, 0.1],
            "colors": ["#FF0000", "#00FF00"],
            "grout": {"width": 0.005, "color": "#0000FF"}
        });
        let r = s.execute("library.edit", &json!({"item": item, "material": {"pattern": pattern}})).unwrap();
        assert_eq!(r["material"]["pattern"]["colors"], json!(["#ff0000", "#00ff00"]), "{r}");
        assert_eq!(r["material"]["pattern"]["grout"]["color"], json!("#0000ff"), "{r}");
        // Reload the library and verify the hex spelling is preserved.
        let mut again = session(&dir);
        let m = again.execute("library.item", &json!({"item": item})).unwrap()["item"]["material"].clone();
        assert_eq!(m["pattern"]["colors"], json!(["#ff0000", "#00ff00"]), "{m}");
        assert_eq!(m["pattern"]["grout"]["color"], json!("#0000ff"), "{m}");
        // The stored file still holds the array form.
        let stored = copy_json(&again, &item)["material"]["pattern"].clone();
        assert_eq!(stored["colours"], json!([[255, 0, 0], [0, 255, 0]]), "{stored}");
        assert_eq!(stored["groutColour"], json!([0, 0, 255]), "{stored}");
    }

    /// A copy whose source is not a device carries no `device` settings, so a device patch is
    /// refused whatever it holds, and the copy keeps exactly what it had.
    #[test]
    fn library_edit_device_settings_are_refused_on_a_copy_that_is_not_a_device() {
        let dir = TempDir::new("library-edit-device-not-a-device");
        let mut s = session(&dir);
        let sofa = copy_of(&mut s, "sofa-futon");
        let before = copy_json(&s, &sofa);
        let light = copy_of(&mut s, "lightfixture:Recessed pot light");
        let light_before = copy_json(&s, &light);
        let patches = [json!({"style": "decorator"}), json!({"gangs": 2, "ports": ["data"]}), json!({"style": "combo", "gangs": 4})];
        for item in [sofa.clone(), light.clone()] {
            let held = if item == sofa { &before } else { &light_before };
            for patch in patches.clone() {
                let e = s.execute("library.edit", &json!({"item": item, "device": patch.clone()})).unwrap_err().to_string();
                assert!(e.contains("source is a device"), "{patch}: {e}");
                assert_eq!(copy_json(&s, &item), *held, "{item} {patch}");
            }
        }
    }

    /// Ports written on a combination-plate copy travel through a reload and a later edit of another
    /// key, and a ports edit never writes the plate style.
    #[test]
    fn library_edit_device_ports_travel_through_a_reload_and_a_later_edit() {
        let dir = TempDir::new("library-edit-combo-ports-reload");
        let mut s = session(&dir);
        let combo = copy_of(&mut s, "device:combo");
        let style = copy_json(&s, &combo)["device"]["style"].clone();
        let ports = json!(["data", "phone"]);
        s.execute("library.edit", &json!({"item": combo, "device": {"ports": ports.clone(), "gangs": 3}})).unwrap();
        let mut again = session(&dir);
        assert_eq!(copy_json(&again, &combo)["device"]["ports"], ports, "the file on disk is the reply");
        let r = again.execute("library.edit", &json!({"item": combo, "device": {"gangs": 4}})).unwrap();
        let after = copy_json(&again, &combo);
        assert_eq!(r["device"]["ports"], ports, "{r}");
        assert_eq!(r["device"]["gangs"], json!(4), "{r}");
        assert_eq!(after["device"]["ports"], ports, "{after}");
        assert_eq!(after["device"]["style"], style, "{after}");
    }

    /// A combination plate's ports list is bounded by count and by name in any order, and a refusal
    /// leaves the copy exactly as it was; five of the five names is inside the bound.
    #[test]
    fn library_edit_device_ports_refuse_a_seventh_name_and_an_unknown_one() {
        let dir = TempDir::new("library-edit-combo-ports-count");
        let mut s = session(&dir);
        let combo = copy_of(&mut s, "device:combo");
        let before = copy_json(&s, &combo);
        let cases = [
            json!({"ports": ["data", "phone", "coax", "hdmi", "usb", "phone", "data"]}),
            json!({"ports": ["usb", "hdmi", "coax", "phone", "data", "ethernet"]}),
            json!({"ports": ["data", "printer"], "gangs": 2}),
        ];
        for patch in cases {
            let e = s.execute("library.edit", &json!({"item": combo, "device": patch.clone()})).unwrap_err().to_string();
            assert!(e.contains("ports"), "{patch}: {e}");
            assert_eq!(copy_json(&s, &combo), before, "{patch}");
        }
        let five = json!(["data", "phone", "coax", "hdmi", "usb"]);
        let r = s.execute("library.edit", &json!({"item": combo, "device": {"ports": five.clone()}})).unwrap();
        assert_eq!(r["device"]["ports"], five, "{r}");
    }

    #[test]
    fn copy_keeps_hardware_settings_and_says_what_it_copies() {
        let dir = TempDir::new("library-copy-hardware");
        let mut s = session(&dir);
        let item =
            fixture_record("hardware:test-knob", "Cabinet parts", "hardware", "hardware", json!({"finish": "brass", "size": [0.05, 0.05, 0.05]}));
        let id = add_fixture(&mut s, item);
        let copy = copy_of(&mut s, &id);
        let copied = copy_json(&s, &copy);
        assert_eq!(copied["of"], json!("hardware"), "{copied}");
        assert_eq!(copied["hardware"], json!({"finish": "brass", "size": [0.05, 0.05, 0.05]}), "{copied}");
    }

    #[test]
    fn copy_of_a_plain_symbol_says_it_copies_a_symbol() {
        let dir = TempDir::new("library-copy-plain-symbol");
        let mut s = session(&dir);
        let copy = copy_of(&mut s, "armchair");
        let copied = copy_json(&s, &copy);
        assert_eq!(copied["of"], json!("symbol"), "{copied}");
    }

    #[test]
    fn edit_with_null_value_in_settings_object() {
        let dir = TempDir::new("library-edit-null-value");
        let mut s = session(&dir);
        let item = fixture_record(
            "material:test-null",
            "Materials",
            "material",
            "material",
            json!({"class": "tile", "colour": [204, 204, 204], "texture": "wood.png", "size": [0.6, 0.6], "roughness": 0.6, "metalness": 0.0, "transparency": 0.0, "pattern": null}),
        );
        let id = add_fixture(&mut s, item);
        let copy = copy_of(&mut s, &id);
        let r = s.execute("library.edit", &json!({"item": copy, "material": {"texture": null}})).unwrap();
        assert_eq!(r["material"]["texture"], json!(null), "{r}");
        let after = copy_json(&s, &copy);
        assert_eq!(after["material"]["texture"], json!(null), "{after}");
    }

    #[test]
    fn copy_edit_copy_round_trip_preserves_settings() {
        let dir = TempDir::new("library-copy-edit-copy-round-trip");
        let mut s = session(&dir);
        let item = fixture_record(
            "light:test-round",
            "Lighting and electrical",
            "light",
            "light",
            json!({"kind": "point", "lumens": 500.0, "kelvin": 2700.0, "cone": 0.0, "falloff": 0.0}),
        );
        let id = add_fixture(&mut s, item);
        let copy1 = copy_of(&mut s, &id);
        s.execute("library.edit", &json!({"item": copy1, "light": {"lumens": 1000.0, "kelvin": 3000.0}})).unwrap();
        let copy2 = copy_of(&mut s, &copy1);
        let copied = copy_json(&s, &copy2);
        assert_eq!(copied["of"], json!("lightFixture"), "{copied}");
        assert_eq!(copied["light"]["lumens"].as_f64(), Some(1000.0), "{copied}");
        assert_eq!(copied["light"]["kelvin"].as_f64(), Some(3000.0), "{copied}");
        assert_eq!(copied["light"]["kind"], json!("point"), "{copied}");
    }

    #[test]
    fn parse_id_distinguishes_prefixes() {
        assert_eq!(parse_id("f0"), Some(('f', 0)));
        assert_eq!(parse_id("f12"), Some(('f', 12)));
        assert_eq!(parse_id("cb0"), Some(('c', 0)));
        assert_eq!(parse_id("cb5"), Some(('c', 5)));
        assert_eq!(parse_id("fx0"), Some(('x', 0)));
        assert_eq!(parse_id("fx3"), Some(('x', 3)));
        assert_eq!(parse_id("f"), None);
        assert_eq!(parse_id("cb"), None);
        assert_eq!(parse_id("fx"), None);
        assert_eq!(parse_id(""), None);
        assert_eq!(parse_id("fabc"), None);
        assert_eq!(parse_id("cb12x"), None);
        assert_eq!(parse_id("fx3y"), None);
    }

    #[test]
    fn relative_value_handles_object_and_array_positions() {
        let point = [2.0, 3.0];
        let obj = json!({"position": {"x": 5.0, "y": 7.0}});
        let result = relative_value(&obj, point);
        assert_eq!(result["position"]["x"], json!(3.0));
        assert_eq!(result["position"]["y"], json!(4.0));
        let arr = json!({"position": [5.0, 7.0]});
        let result = relative_value(&arr, point);
        assert_eq!(result["position"][0], json!(3.0));
        assert_eq!(result["position"][1], json!(4.0));
        let at = json!({"at": [1.0, 1.0]});
        let result = relative_value(&at, point);
        assert_eq!(result["at"][0], json!(-1.0));
        assert_eq!(result["at"][1], json!(-2.0));
        let other = json!({"position": "here"});
        let result = relative_value(&other, point);
        assert_eq!(result["position"], json!("here"));
    }

    #[test]
    fn library_add_groups_fixtures_only() {
        let dir = TempDir::new("library-add-fixtures-only");
        let mut s = session(&dir);
        s.execute("fixture", &json!({"kind": "toilet", "at": [1.0, 1.0]})).unwrap();
        s.execute("fixture", &json!({"kind": "bathtub", "at": [3.0, 2.0]})).unwrap();
        let r = s.execute("library.add", &json!({"objects": ["fx0", "fx1"], "name": "Bath"})).unwrap();
        assert_eq!(r["objects"], json!(2), "{r}");
        let file = crate::library::user::read_user_file(&s.library.user_dir().unwrap(), "user:bath").unwrap();
        assert_eq!(file.objects.fixtures.len(), 2);
        let placed = s.execute("library.place", &json!({"item": "user:bath", "at": [10.0, 5.0]})).unwrap();
        assert_eq!(placed["fixtures"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn library_add_groups_cabinets_only() {
        let dir = TempDir::new("library-add-cabinets-only");
        let mut s = session(&dir);
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        s.execute("wall", &json!({"points": ring, "thickness": 0.2, "exterior": true})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 1.0})).unwrap();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 2.0})).unwrap();
        let r = s.execute("library.add", &json!({"objects": ["cb0", "cb1"], "name": "Counter"})).unwrap();
        assert_eq!(r["objects"], json!(2), "{r}");
        let file = crate::library::user::read_user_file(&s.library.user_dir().unwrap(), "user:counter").unwrap();
        assert_eq!(file.objects.cabinets.len(), 2);
    }

    #[test]
    fn library_add_group_with_huge_positions() {
        let dir = TempDir::new("library-add-huge");
        let mut s = session(&dir);
        s.execute("fixture", &json!({"kind": "toilet", "at": [500000.0, 500000.0]})).unwrap();
        s.execute("fixture", &json!({"kind": "toilet", "at": [500001.0, 500000.0]})).unwrap();
        let r = s.execute("library.add", &json!({"objects": ["fx0", "fx1"], "name": "Huge"})).unwrap();
        assert_eq!(r["objects"], json!(2), "{r}");
        let placed = s.execute("library.place", &json!({"item": "user:huge", "at": [0.0, 0.0]})).unwrap();
        assert_eq!(placed["fixtures"].as_array().unwrap().len(), 2);
    }
}
