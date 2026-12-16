//! Commands that add, copy, edit and delete user-catalog items, and manage the trash.

use std::path::Path;

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_doc::arch::{ArchId, Cabinet, Fixture, Furnishing};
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
    if let Some(n) = s.strip_prefix('f') {
        return n.parse::<u32>().ok().map(|v| ('f', v));
    }
    if let Some(n) = s.strip_prefix("cb") {
        return n.parse::<u32>().ok().map(|v| ('c', v));
    }
    if let Some(n) = s.strip_prefix("fx") {
        return n.parse::<u32>().ok().map(|v| ('x', v));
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

/// The JSON spelling of the kind a copy copies (decision 148): read from the record's own
/// settings, so no per-variant match has to be kept in step with the enum.
fn source_kind_word(rec: &ItemRecord) -> &'static str {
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

const MATERIAL_KEYS: &[&str] = &["class", "colour", "texture", "size", "roughness", "metalness", "transparency", "pattern"];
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

/// A request's `colour` may be `#rrggbb` or the record's `[r, g, b]`; the record form is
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
                return Err("`colour` must be #rrggbb or [r, g, b]".to_string());
            }
            Ok(colour.clone())
        }
        _ => Err("`colour` must be #rrggbb".to_string()),
    }
}

fn material_checks(v: &Value) -> Option<String> {
    for (key, lo, hi, integer) in [("roughness", 0.0, 1.0, false), ("metalness", 0.0, 1.0, false), ("transparency", 0.0, 1.0, false)] {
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
            return Some("`colour` must be #rrggbb or [r, g, b]".to_string());
        }
    }
    None
}

fn is_combo(style: Option<&str>) -> bool {
    style.is_some_and(|s| s.contains("combination") || s.contains("combo"))
}

fn device_checks(v: &Value) -> Option<String> {
    let style = v.get("style").and_then(Value::as_str);
    let res = (|| -> std::result::Result<(), String> {
        text_key(v, "style")?;
        number_in(v, "gangs", 1.0, 4.0, true)?;
        // A saved device always carries `ports` (empty off a combination plate), so only ports that are set count.
        if v.get("ports").is_some_and(|p| !p.is_null() && p.as_array().is_none_or(|a| !a.is_empty())) && !is_combo(style) {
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
        text_key(v, "kind")?;
        text_key(v, "ies")?;
        number_in(v, "lumens", 0.0, 1.0e6, false)?;
        number_in(v, "kelvin", 1000.0, 12000.0, false)?;
        number_in(v, "cone", 0.0, 180.0, false)?;
        number_in(v, "falloff", 0.0, 4.0, false)?;
        Ok(())
    })();
    res.err()
}

fn relative_value<T: serde::Serialize>(value: &T, point: [f64; 2]) -> Value {
    let mut out = serde_json::to_value(value).unwrap_or(Value::Null);
    if let Some(obj) = out.as_object_mut() {
        if let Some(at) = obj.get_mut("at") {
            let arr = at.as_array_mut().unwrap();
            arr[0] = json!(arr[0].as_f64().unwrap_or_default() - point[0]);
            arr[1] = json!(arr[1].as_f64().unwrap_or_default() - point[1]);
        }
        if let Some(pos) = obj.get_mut("position") {
            let arr = pos.as_array_mut().unwrap();
            arr[0] = json!(arr[0].as_f64().unwrap_or_default() - point[0]);
            arr[1] = json!(arr[1].as_f64().unwrap_or_default() - point[1]);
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
    if record.kind != ItemKind::Molding {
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
            .noundo()
            .params("{objects: [\"f0\", \"cb1\"], name, insertionPoint?: [x, y]}"),
        CommandSpec::new(COPY, "Copy to User Catalog", run_copy)
            .menu(&["Architecture", "Library", "User Catalog", "Copy to User Catalog"])
            .enabled(always)
            .noundo()
            .params("{item: \"armchair\"}"),
        CommandSpec::new(EDIT, "Edit Library Item", run_edit)
            .menu(&["Architecture", "Library", "User Catalog", "Edit Library Item"])
            .enabled(always)
            .noundo()
            .params("{item, name?, keywords?: [..], notes?, size?, material?, device?, hardware?, light?}"),
        CommandSpec::new(DELETE, "Delete Library Item", run_delete)
            .menu(&["Architecture", "Library", "User Catalog", "Delete Library Item"])
            .enabled(always)
            .noundo()
            .params("{item}"),
        CommandSpec::new(TRASH, "Library Trash", run_trash)
            .menu(&["Architecture", "Library", "User Catalog", "Library Trash"])
            .enabled(always)
            .noundo()
            .params("{action: \"list\" | \"restore\" | \"empty\", item?}"),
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

fn run_add(s: &mut Session, p: &Value) -> Result<Value> {
    let m = object(p)?;
    match field(Some(m), "kind") {
        None => {}
        Some(Value::String(k)) if k == "molding" => return add_molding(s, m),
        Some(_) => return Err(bad(ADD, "`kind` must be \"molding\" (or omitted for a group)")),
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
    copy.kind = ItemKind::Group;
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
    if rec.kind == ItemKind::Material
        && let Some(name) = rec.file.as_deref().filter(|f| crate::library::catalog::safe_relative(f))
        && let Ok(bytes) = s.library.file_bytes(item)
    {
        let target = crate::library::catalog::join_relative(&dir.join("user"), name);
        crate::atomic_write::write_atomic_making_folders(&target, &bytes).map_err(|e| bad(COPY, format!("cannot save {}: {e}", target.display())))?;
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
        // The request's colour may be #rrggbb; the record stores [r, g, b].
        let mut patch = patch.clone();
        if let Some(colour) = patch.as_object_mut().and_then(|o| o.get_mut("colour")) {
            if !colour.is_null() {
                *colour = colour_to_record(colour).map_err(|e| bad(EDIT, e))?;
            }
        }
        let merged = merge_settings(record_value.get("material"), &patch, MATERIAL_KEYS).map_err(|e| bad(EDIT, e))?;
        if let Some(e) = material_checks(&merged) {
            return Err(bad(EDIT, e));
        }
        record_value["material"] = merged.clone();
        changed.push(("material".to_string(), merged));
    }
    if let Some(patch) = field(Some(m), "device") {
        if word(&record_value) != "device" {
            return Err(bad(EDIT, "`device` settings are only editable on a copy whose source is a device"));
        }
        let merged = merge_settings(record_value.get("device"), patch, DEVICE_KEYS).map_err(|e| bad(EDIT, e))?;
        if let Some(e) = device_checks(&merged) {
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
        reply[key] = value;
    }
    Ok(reply)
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
    use serde_json::{Value, json};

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

    fn light_item() -> Value {
        fixture_record(
            "light:test-pendant",
            "Lighting and electrical",
            "light",
            "light",
            json!({"kind": "pendant", "lumens": 800.0, "kelvin": 3000.0, "cone": 60.0, "falloff": 1.0}),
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
        assert!(s.execute("library.edit", &json!({"item": m, "material": {"colour": "red"}})).is_err());
        assert!(s.execute("library.edit", &json!({"item": m, "material": {"nonsense": 1}})).is_err());
        assert_eq!(copy_json(&s, &m), m_before, "a refusal changes nothing");
        assert_eq!(copy_json(&s, &id), before, "a refusal changes nothing");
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
        let it = s.execute("library.item", &json!({"id": "user:wainscot-cap"})).unwrap();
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

    /// Out of range and wrong-typed patches are refused and leave a fresh lamp copy without light.
    #[test]
    fn library_edit_light_refuses_out_of_range_and_leaves_the_copy_alone() {
        let dir = TempDir::new("library-edit-light-range");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        for patch in [
            json!({"lumens": -1.0}),
            json!({"lumens": 1.0e308}),
            json!({"kelvin": 999.0}),
            json!({"kelvin": 12001.0}),
            json!({"cone": -0.5}),
            json!({"cone": 181.0}),
            json!({"lumens": "eight hundred"}),
            json!({"kelvin": null, "lumens": null}),
            json!({"kind": 5}),
            json!({"kind": "   "}),
            json!({"lumens": 800.0, "cone": 181.0}),
        ] {
            let e = s.execute("library.edit", &json!({"item": copy, "light": patch})).unwrap_err().to_string();
            assert!(!e.contains("no settings to edit"), "{patch}: {e}");
            assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null), "{patch}");
        }
        // The bounds themselves are admitted.
        for patch in [
            json!({"lumens": 0.0}),
            json!({"lumens": 1.0e6}),
            json!({"kelvin": 1000.0}),
            json!({"kelvin": 12000.0}),
            json!({"cone": 0.0}),
            json!({"cone": 180.0}),
        ] {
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

    /// On a copy that already has settings, a patch replaces only the keys it names.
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

    /// The first light settings a lamp copy is given travel with it through a further copy: the
    /// source of that copy now carries `light`, so it says it copies a light fixture, and its own
    /// settings stay editable.
    #[test]
    fn library_edit_light_first_settings_survive_a_copy_of_the_copy() {
        let dir = TempDir::new("library-edit-light-copy-of-copy");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        // A lamp model with no `light` record copies as a symbol: the first edit is what gives it one.
        let first = copy_json(&s, &copy);
        assert_eq!(first["of"], json!("symbol"), "{first}");
        assert!(first.get("light").is_none_or(Value::is_null), "{first}");
        s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 1200, "kelvin": 3000}})).unwrap();
        assert_eq!(copy_json(&s, &copy)["of"], json!("symbol"), "an edit does not change what a copy copies");
        let again = copy_of(&mut s, &copy);
        let copied = copy_json(&s, &again);
        assert_eq!(copied["of"], json!("lightFixture"), "{copied}");
        let light = copied["light"].clone();
        assert_eq!(light["kind"], json!("point"), "{light}");
        assert_eq!(light["lumens"].as_f64(), Some(1200.0), "{light}");
        assert_eq!(light["kelvin"].as_f64(), Some(3000.0), "{light}");
        // And the copy of the copy is editable from there, keeping the key the first edit wrote.
        s.execute("library.edit", &json!({"item": again, "light": {"lumens": 400}})).unwrap();
        let light = copy_json(&s, &again)["light"].clone();
        assert_eq!(light["lumens"].as_f64(), Some(400.0), "{light}");
        assert_eq!(light["kelvin"].as_f64(), Some(3000.0), "{light}");
    }

    /// Deleting a lamp copy and restoring it leaves the light settings the first edit wrote in place.
    #[test]
    fn library_edit_light_first_settings_survive_a_trash_round_trip() {
        let dir = TempDir::new("library-edit-light-trash");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 1200, "kelvin": 3000}})).unwrap();
        let before = copy_json(&s, &copy);
        s.execute("library.delete", &json!({"item": copy})).unwrap();
        s.execute("library.trash", &json!({"action": "list"})).unwrap();
        let r = s.execute("library.trash", &json!({"action": "restore", "item": copy})).unwrap();
        assert_eq!(r["restored"], json!(copy), "{r}");
        assert_eq!(copy_json(&s, &copy), before, "the light settings survive the round trip");
    }

    /// A patch value that is neither a number nor a text is refused, and a refusal on a fresh lamp
    /// copy leaves it without a `light`. The bounds themselves are admitted.
    #[test]
    fn library_edit_light_refuses_a_value_that_is_not_a_number_or_text() {
        let dir = TempDir::new("library-edit-light-hostile");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        for patch in [
            json!({"lumens": {"lm": 800}}),
            json!({"lumens": [800]}),
            json!({"lumens": true}),
            json!({"cone": {"degrees": 60}}),
            json!({"kelvin": "three thousand"}),
            json!({"ies": ""}),
            json!({"ies": "   "}),
            json!({"lumens": -0.5}),
            json!({"cone": 1.0e9}),
            json!({"lumens": 1.0e308}),
        ] {
            assert!(s.execute("library.edit", &json!({"item": copy, "light": patch})).is_err(), "{patch}");
            assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null), "{patch}");
        }
        // The extremes inside the ranges go through, so it was the type, not the range, that refused.
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 800.0, "cone": 180.0}})).unwrap();
        assert_eq!(r["light"]["lumens"].as_f64(), Some(800.0), "{r}");
        assert_eq!(r["light"]["cone"].as_f64(), Some(180.0), "{r}");
    }

    /// Giving a lamp copy its first light settings moves nothing else on its record, and the reply
    /// carries the whole merged set, so the caller sees the defaults the edit started from.
    #[test]
    fn library_edit_light_first_settings_move_nothing_else_on_the_record() {
        let dir = TempDir::new("library-edit-light-rest-of-record");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        s.execute("library.edit", &json!({"item": copy, "name": "Hall lamp", "keywords": ["hall"]})).unwrap();
        let before = copy_json(&s, &copy);
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"lumens": 600}})).unwrap();
        assert_eq!(r["light"]["kind"], json!("point"), "{r}");
        assert_eq!(r["light"]["lumens"].as_f64(), Some(600.0), "{r}");
        assert_eq!(r["light"]["kelvin"].as_f64(), Some(2700.0), "{r}");
        let rec = copy_json(&s, &copy);
        for key in ["id", "name", "keywords", "of", "symbolType", "category", "kind"] {
            assert_eq!(rec[key], before[key], "{key}");
        }
    }

    /// A `light` patch that names a key outside the settings is refused, as is a light patch on a copy
    /// whose source is neither a light fixture nor a lamp model, and each refusal leaves the record alone.
    #[test]
    fn library_edit_light_refuses_an_unknown_key_and_a_copy_of_another_kind() {
        let dir = TempDir::new("library-edit-light-unknown-key");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        let before = copy_json(&s, &copy);
        for patch in [json!({"colour": "#3fa7a0"}), json!({"lumens": 800, "cone": 30, "roughness": 0.2})] {
            let e = s.execute("library.edit", &json!({"item": copy, "light": patch})).unwrap_err().to_string();
            assert!(e.contains("not a key"), "{patch}: {e}");
            assert_eq!(copy_json(&s, &copy), before, "{patch}");
        }
        // A material copy is not a lamp: its `light` patch is refused and it keeps no `light`.
        let material = add_fixture(&mut s, material_item());
        let m = copy_of(&mut s, &material);
        let m_before = copy_json(&s, &m);
        let e = s.execute("library.edit", &json!({"item": m, "light": {"lumens": 800}})).unwrap_err().to_string();
        assert!(e.contains("light fixture"), "{e}");
        assert_eq!(copy_json(&s, &m), m_before);
    }

    /// A `falloff` outside `[0, 4]`, of the wrong type or so large it is not finite, is refused, and
    /// a refusal on a fresh lamp copy leaves it without a `light`.
    #[test]
    fn library_edit_light_falloff_refuses_out_of_range() {
        let dir = TempDir::new("library-edit-light-falloff-range");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        for patch in [
            json!({"falloff": -0.5}),
            json!({"falloff": 4.5}),
            json!({"falloff": 1.0e308}),
            json!({"falloff": "two"}),
            json!({"falloff": true}),
            json!({"falloff": [2.0]}),
            json!({"falloff": {"d": 2.0}}),
        ] {
            let e = s.execute("library.edit", &json!({"item": copy, "light": patch})).unwrap_err().to_string();
            assert!(!e.contains("no settings to edit"), "{patch}: {e}");
            assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null), "{patch}");
        }
    }

    /// The two ends of the `falloff` range are admitted, and the reply carries the whole set the
    /// record then holds.
    #[test]
    fn library_edit_light_falloff_admits_its_bounds() {
        let dir = TempDir::new("library-edit-light-falloff-bounds");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        for patch in [json!({"falloff": 0.0}), json!({"falloff": 4.0})] {
            let r = s.execute("library.edit", &json!({"item": copy, "light": patch})).unwrap();
            let light = copy_json(&s, &copy)["light"].clone();
            assert!(light.is_object(), "{patch} {r}");
            assert_eq!(r["light"], light, "{patch} {r}");
            assert_eq!(r["light"]["lumens"].as_f64(), Some(800.0), "{patch} {r}");
        }
    }

    /// On a copy that already carries `light`, a `falloff` patch replaces that key and no other, and
    /// the reply agrees with the record.
    #[test]
    fn library_edit_light_falloff_replaces_only_that_key() {
        let dir = TempDir::new("library-edit-light-falloff-partial");
        let mut s = session(&dir);
        let id = add_fixture(&mut s, light_item());
        let copy = copy_of(&mut s, &id);
        let source = record_json(&s, &id)["light"].clone();
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"falloff": 2.0}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(light["falloff"].as_f64(), Some(2.0), "{light} {r}");
        assert_eq!(r["light"], light, "{light} {r}");
        for key in ["kind", "lumens", "kelvin"] {
            assert_eq!(light[key], source[key], "{key} {light}");
        }
    }

    /// A refused `falloff` after a good edit leaves the settings that edit wrote exactly as they were.
    #[test]
    fn library_edit_light_a_refused_falloff_leaves_the_written_settings_alone() {
        let dir = TempDir::new("library-edit-light-falloff-refused-again");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        s.execute("library.edit", &json!({"item": copy, "light": {"falloff": 2.0, "lumens": 600}})).unwrap();
        let before = copy_json(&s, &copy);
        for patch in [json!({"falloff": 4.5}), json!({"falloff": -1.0}), json!({"falloff": "two"}), json!({"lumens": 1.0e308})] {
            assert!(s.execute("library.edit", &json!({"item": copy, "light": patch})).is_err(), "{patch}");
            assert_eq!(copy_json(&s, &copy), before, "{patch}");
        }
    }

    /// `falloff` sits inside the settings' ranges, and the reply carries exactly what the record holds.
    #[test]
    fn library_edit_light_bounds_and_the_reply_agree_with_the_record() {
        let dir = TempDir::new("library-edit-light-bounds-reply");
        let mut s = session(&dir);
        let copy = bare_lamp(&mut s);
        assert!(s.execute("library.edit", &json!({"item": copy, "light": {"falloff": 5.0}})).is_err());
        assert!(copy_json(&s, &copy).get("light").is_none_or(Value::is_null));
        let r = s.execute("library.edit", &json!({"item": copy, "light": {"falloff": 4.0, "lumens": 0.0}})).unwrap();
        let light = copy_json(&s, &copy)["light"].clone();
        assert_eq!(r["light"], light, "{r} {light}");
        assert_eq!(light["falloff"].as_f64(), Some(4.0), "{light}");
        assert_eq!(light["lumens"].as_f64(), Some(0.0), "{light}");
    }

    /// A stock lamp model is read-only, so its first light settings cannot be written into it;
    /// Copy to User Catalog is the way in.
    #[test]
    fn library_edit_light_refuses_a_stock_lamp_model() {
        let dir = TempDir::new("library-edit-light-stock-lamp");
        let mut s = session(&dir);
        let mut v = light_item();
        if let Some(o) = v.as_object_mut() {
            o.remove("light");
            o.insert("id".into(), json!("lamp:test-stock"));
        }
        let id = add_fixture(&mut s, v);
        let before = record_json(&s, &id);
        assert!(before.get("light").is_none_or(Value::is_null), "{before}");
        let e = s.execute("library.edit", &json!({"item": id, "light": {"lumens": 1200}})).unwrap_err().to_string();
        assert!(e.contains("read-only"), "{e}");
        let after = record_json(&s, &id);
        assert!(after.get("light").is_none_or(Value::is_null), "{after}");
        assert_eq!(after["name"], before["name"], "{after}");
    }

    /// Two copies of one lamp keep their own light settings: an edit to one never reaches the other.
    #[test]
    fn library_edit_light_on_one_copy_does_not_reach_the_other() {
        let dir = TempDir::new("library-edit-light-independent");
        let mut s = session(&dir);
        let a = bare_lamp(&mut s);
        let b = copy_of(&mut s, &a);
        s.execute("library.edit", &json!({"item": a, "light": {"lumens": 1500}})).unwrap();
        let a_light = copy_json(&s, &a)["light"].clone();
        assert_eq!(a_light["lumens"].as_f64(), Some(1500.0), "{a_light}");
        let b_rec = copy_json(&s, &b);
        assert!(b_rec.get("light").is_none_or(Value::is_null), "{b_rec}");
        s.execute("library.edit", &json!({"item": b, "light": {"lumens": 300}})).unwrap();
        assert_eq!(copy_json(&s, &b)["light"]["lumens"].as_f64(), Some(300.0));
        assert_eq!(copy_json(&s, &a)["light"]["lumens"].as_f64(), Some(1500.0));
    }
}
