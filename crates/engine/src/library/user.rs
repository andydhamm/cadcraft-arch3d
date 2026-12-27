//! User-catalog items stored on disk and placed as a group of copied drawing objects.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_doc::arch::{
    ArchId, Cabinet, Fixture, Furnishing, FurnishingHost, cabinet_handle, cabinet_label, fixture_handle, fixture_label, furnishing_handle,
    furnishing_label, handle_json,
};
use cadcraft_geom::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{EngineError, Result, Session};

const USER_DIR_NAME: &str = "user";
const TRASH_DIR_NAME: &str = "trash";

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredObjects {
    #[serde(default)]
    pub furnishings: Vec<Value>,
    #[serde(default)]
    pub cabinets: Vec<Value>,
    #[serde(default)]
    pub fixtures: Vec<Value>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserItemFile {
    pub record: ItemRecord,
    #[serde(default)]
    pub objects: StoredObjects,
    #[serde(default)]
    pub symbols: BTreeMap<String, String>,
    #[serde(default)]
    pub source_item: Option<String>,
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    let slug = if out.is_empty() { "item" } else { out };
    let mut s = String::new();
    for (i, ch) in slug.chars().enumerate() {
        if i >= 48 {
            break;
        }
        s.push(ch);
    }
    s.trim_end_matches('-').to_string()
}

/// Make a unique slug for `name`, checking the existing names in `dir`.
#[cfg(not(target_arch = "wasm32"))]
pub fn unique_slug(name: &str, dir: &Path) -> std::result::Result<String, String> {
    let base = slugify(name);
    let mut candidate = base.clone();
    let mut n = 2u32;
    while dir.join(USER_DIR_NAME).join(format!("{candidate}.json")).exists() || dir.join(TRASH_DIR_NAME).join(format!("{candidate}.json")).exists() {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    Ok(candidate)
}

#[cfg(target_arch = "wasm32")]
pub fn unique_slug(name: &str, _dir: &Path) -> std::result::Result<String, String> {
    Ok(slugify(name))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn user_dir_file(user_dir: &Path, slug: &str) -> PathBuf {
    user_dir.join(USER_DIR_NAME).join(format!("{slug}.json"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn trash_dir_file(user_dir: &Path, slug: &str) -> PathBuf {
    user_dir.join(TRASH_DIR_NAME).join(format!("{slug}.json"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_user_file(user_dir: &Path, id: &str) -> std::result::Result<UserItemFile, String> {
    let slug = id.strip_prefix("user:").unwrap_or(id);
    let path = user_dir_file(user_dir, slug);
    let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let value: UserItemFile = serde_json::from_slice(&bytes).map_err(|e| format!("{} is not a valid user item: {e}", path.display()))?;
    Ok(value)
}

#[cfg(target_arch = "wasm32")]
pub fn read_user_file(_user_dir: &Path, _id: &str) -> std::result::Result<UserItemFile, String> {
    Err("user items are not stored on disk in the web build".into())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write_user_file(user_dir: &Path, item: &UserItemFile) -> std::result::Result<(), String> {
    let slug = item.record.id.strip_prefix("user:").ok_or_else(|| format!("not a user item id: {}", item.record.id))?;
    let path = user_dir_file(user_dir, slug);
    std::fs::create_dir_all(path.parent().unwrap_or(user_dir))
        .map_err(|e| format!("cannot create {}: {e}", path.parent().unwrap_or(user_dir).display()))?;
    let bytes = serde_json::to_vec_pretty(item).map_err(|e| e.to_string())?;
    crate::atomic_write::write_atomic_making_folders(&path, &bytes).map_err(|e| format!("cannot save {}: {e}", path.display()))?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn write_user_file(_user_dir: &Path, _item: &UserItemFile) -> std::result::Result<(), String> {
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn move_to_trash(user_dir: &Path, id: &str) -> std::result::Result<(), String> {
    let slug = id.strip_prefix("user:").unwrap_or(id);
    let from = user_dir_file(user_dir, slug);
    let to = trash_dir_file(user_dir, slug);
    if !from.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(from.parent().unwrap_or(user_dir)).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(to.parent().unwrap_or(user_dir)).map_err(|e| e.to_string())?;
    std::fs::rename(&from, &to).map_err(|e| format!("cannot move {} to {}: {e}", from.display(), to.display()))?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn move_to_trash(_user_dir: &Path, _id: &str) -> std::result::Result<(), String> {
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn restore_from_trash(user_dir: &Path, id: &str) -> std::result::Result<(), String> {
    let slug = id.strip_prefix("user:").unwrap_or(id);
    let to = user_dir_file(user_dir, slug);
    let from = trash_dir_file(user_dir, slug);
    if !from.exists() {
        return Err(format!("no item `{id}` in the trash"));
    }
    std::fs::create_dir_all(to.parent().unwrap_or(user_dir)).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(from.parent().unwrap_or(user_dir)).map_err(|e| e.to_string())?;
    std::fs::rename(&from, &to).map_err(|e| format!("cannot restore {}: {e}", from.display()))?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn restore_from_trash(_user_dir: &Path, _id: &str) -> std::result::Result<(), String> {
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn list_trash(user_dir: &Path) -> Vec<String> {
    let root = user_dir.join(TRASH_DIR_NAME);
    let Ok(entries) = std::fs::read_dir(&root) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("json") {
            let name = p.file_stem().and_then(|n| n.to_str()).unwrap_or_default();
            if !name.is_empty() {
                out.push(format!("user:{name}"));
            }
        }
    }
    out.sort();
    out
}

#[cfg(target_arch = "wasm32")]
pub fn list_trash(_user_dir: &Path) -> Vec<String> {
    Vec::new()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn empty_trash(user_dir: &Path) -> usize {
    let root = user_dir.join(TRASH_DIR_NAME);
    let Ok(entries) = std::fs::read_dir(&root) else { return 0 };
    let mut n = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if std::fs::remove_file(&path).is_ok() {
                n += 1;
            }
        }
    }
    n
}

#[cfg(target_arch = "wasm32")]
pub fn empty_trash(_user_dir: &Path) -> usize {
    0
}

fn make_item_id(slug: &str) -> String {
    format!("user:{slug}")
}

/// Build a user item from `objects` relative to `insertion` and write it to the user's folder.
pub fn save_group_item(
    user_dir: &Path,
    name: &str,
    mut obj: StoredObjects,
    source_item: Option<String>,
) -> std::result::Result<UserItemFile, String> {
    std::fs::create_dir_all(user_dir.join(USER_DIR_NAME)).map_err(|e| format!("cannot create {}: {e}", user_dir.join(USER_DIR_NAME).display()))?;
    let center = group_anchor(&obj);
    normalize_group_objects(&mut obj, center);
    let slug = unique_slug(name, user_dir)?;
    let mut rec = ItemRecord {
        id: make_item_id(&slug),
        name: name.trim().to_string(),
        category: "User catalog".into(),
        folder: "User catalog".into(),
        kind: ItemKind::Group,
        symbol_type: "group".into(),
        catalog: "user".into(),
        read_only: false,
        source: source_item.clone().unwrap_or_else(|| "user".to_string()),
        author: "CADCraft".into(),
        attribution: String::new(),
        licence: "CC0-1.0".into(),
        redistributable: true,
        ..Default::default()
    };
    rec.file = None;
    rec.tags.clear();
    let item = UserItemFile { record: rec, objects: obj, symbols: BTreeMap::new(), source_item };
    write_user_file(user_dir, &item)?;
    Ok(item)
}

fn rotation_matrix(rotation: f64) -> (f64, f64, f64, f64) {
    let rad = rotation.to_radians();
    let (sin, cos) = rad.sin_cos();
    (cos, -sin, sin, cos)
}

fn apply_rotation(point: [f64; 2], rotation: f64) -> [f64; 2] {
    let (c, negs, s, _) = rotation_matrix(rotation);
    [point[0] * c + point[1] * negs, point[0] * s + point[1] * c]
}

fn rel_offset(a: [f64; 2], b: [f64; 2], rotation: f64) -> [f64; 2] {
    let x = a[0] - b[0];
    let y = a[1] - b[1];
    let (c, negs, s, _) = rotation_matrix(rotation);
    [x * c + y * negs, x * s + y * c]
}

fn normalize_group_objects(obj: &mut StoredObjects, anchor: [f64; 2]) {
    for each in &mut obj.furnishings {
        if let Some(at) = each.get_mut("at") {
            if let Some(arr) = at.as_array_mut() {
                arr[0] = json!(arr[0].as_f64().unwrap_or_default() - anchor[0]);
                arr[1] = json!(arr[1].as_f64().unwrap_or_default() - anchor[1]);
            }
        }
    }
    for each in &mut obj.cabinets {
        if let Some(pos) = each.get_mut("position") {
            match pos {
                Value::Array(arr) => {
                    if arr.len() >= 2 {
                        arr[0] = json!(arr[0].as_f64().unwrap_or_default() - anchor[0]);
                        arr[1] = json!(arr[1].as_f64().unwrap_or_default() - anchor[1]);
                    }
                }
                Value::Object(map) => {
                    if let Some(x) = map.get_mut("x") {
                        *x = json!(x.as_f64().unwrap_or_default() - anchor[0]);
                    }
                    if let Some(y) = map.get_mut("y") {
                        *y = json!(y.as_f64().unwrap_or_default() - anchor[1]);
                    }
                }
                _ => {}
            }
        }
    }
    for each in &mut obj.fixtures {
        if let Some(pos) = each.get_mut("position") {
            match pos {
                Value::Array(arr) => {
                    if arr.len() >= 2 {
                        arr[0] = json!(arr[0].as_f64().unwrap_or_default() - anchor[0]);
                        arr[1] = json!(arr[1].as_f64().unwrap_or_default() - anchor[1]);
                    }
                }
                Value::Object(map) => {
                    if let Some(x) = map.get_mut("x") {
                        *x = json!(x.as_f64().unwrap_or_default() - anchor[0]);
                    }
                    if let Some(y) = map.get_mut("y") {
                        *y = json!(y.as_f64().unwrap_or_default() - anchor[1]);
                    }
                }
                _ => {}
            }
        }
    }
}

fn group_anchor(obj: &StoredObjects) -> [f64; 2] {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut seen = false;
    for each in &obj.furnishings {
        if let Some(at) = each.get("at").and_then(Value::as_array) {
            let x = at.get(0).and_then(Value::as_f64).unwrap_or_default();
            let y = at.get(1).and_then(Value::as_f64).unwrap_or_default();
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            seen = true;
        }
    }
    for each in &obj.cabinets {
        let x = match each.get("position") {
            Some(Value::Array(pos)) => pos.get(0).and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            Some(Value::Object(map)) => map.get("x").and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        let y = match each.get("position") {
            Some(Value::Array(pos)) => pos.get(1).and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            Some(Value::Object(map)) => map.get("y").and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        if x.is_finite() && y.is_finite() {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            seen = true;
        }
    }
    for each in &obj.fixtures {
        let x = match each.get("position") {
            Some(Value::Array(pos)) => pos.get(0).and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            Some(Value::Object(map)) => map.get("x").and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        let y = match each.get("position") {
            Some(Value::Array(pos)) => pos.get(1).and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            Some(Value::Object(map)) => map.get("y").and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        if x.is_finite() && y.is_finite() {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            seen = true;
        }
    }
    if !seen {
        return [0.0, 0.0];
    }
    [(min_x + max_x) / 2.0, (min_y + max_y) / 2.0]
}

fn set_furnishing_host(f: &mut Furnishing, map: &BTreeMap<u32, u32>) {
    let host = match &f.host {
        FurnishingHost::None => FurnishingHost::None,
        FurnishingHost::Wall { wall } => FurnishingHost::Wall { wall: *wall },
        FurnishingHost::Cabinet { cabinet } => FurnishingHost::Cabinet { cabinet: *cabinet },
        FurnishingHost::Sink { furnishing } => FurnishingHost::Sink { furnishing: ArchId(map.get(&furnishing.0).copied().unwrap_or(furnishing.0)) },
        FurnishingHost::Gap { left, right } => FurnishingHost::Gap {
            left: ArchId(map.get(&left.0).copied().unwrap_or(left.0)),
            right: ArchId(map.get(&right.0).copied().unwrap_or(right.0)),
        },
    };
    f.host = host;
}

/// Place the group described by `item` at plan `at`, rotated by `rotation` degrees."""
pub(crate) fn place_group(s: &mut Session, item: &ItemRecord, at: Vec2, rotation: f64) -> Result<Value> {
    let Some(user_dir) = s.library.user_dir() else {
        return Err(EngineError::Other("user items are placed by p14-cmd-user-catalog".into()));
    };
    let file = match read_user_file(&user_dir, &item.id) {
        Ok(file) => file,
        Err(_) => return Err(EngineError::Other("user items are placed by p14-cmd-user-catalog".into())),
    };
    let mut symbol_meshes: BTreeMap<String, cadcraft_doc::arch::SymbolMesh> = BTreeMap::new();

    for v in &file.objects.furnishings {
        let f: Furnishing = serde_json::from_value(v.clone()).map_err(|e| EngineError::Other(format!("bad stored furnishing: {e}")))?;
        let symbol_item = file.symbols.get(&f.symbol).cloned().unwrap_or_else(|| f.item.clone());
        let mesh = s.library.symbol(&symbol_item).map_err(|e| EngineError::Other(format!("{symbol_item}: {e}")))?;
        symbol_meshes.insert(f.symbol.clone(), mesh);
    }
    for v in &file.objects.cabinets {
        let c: Cabinet = serde_json::from_value(v.clone()).map_err(|e| EngineError::Other(format!("bad stored cabinet: {e}")))?;
        if let Some(pull) = &c.pull {
            let key = c.pull_symbol.clone().unwrap_or_else(|| pull.clone());
            if let Some(item_id) = file.symbols.get(&key) {
                let mesh = s.library.symbol(item_id).map_err(|e| EngineError::Other(format!("{item_id}: {e}")))?;
                symbol_meshes.insert(key, mesh);
            }
        }
    }

    let mut doc = s.doc_mut().map_err(|e| EngineError::Other(e.to_string()))?;
    let mut map: BTreeMap<u32, u32> = BTreeMap::new();
    // Labels per kind for the reply, and the object handles every command takes (as library.place, cabinet and fixture
    // return them): 11-04 the reply's `handles` were the labels, so `move` on a placed group moved nothing.
    let (mut furnishings, mut cabinets, mut fixtures, mut handles) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut placed = 0usize;

    for v in file.objects.furnishings {
        let mut f: Furnishing = serde_json::from_value(v).map_err(|e| EngineError::Other(format!("bad stored furnishing: {e}")))?;
        let old = f.id.0;
        if !doc.arch.symbols.contains_key(&f.symbol) {
            if let Some(mesh) = symbol_meshes.get(&f.symbol).cloned() {
                doc.arch.symbols.insert(f.symbol.clone(), mesh);
            }
        }
        let dx = f.at[0];
        let dy = f.at[1];
        let rotated = apply_rotation([dx, dy], rotation);
        f.at = [at.x + rotated[0], at.y + rotated[1]];
        f.rotation += rotation;
        let new_id = doc.arch.push_furnishing(f.clone());
        map.insert(old, new_id.0);
        let last_idx = doc.arch.furnishings.len() - 1;
        let mut last = doc.arch.furnishings[last_idx].clone();
        set_furnishing_host(&mut last, &map);
        doc.arch.furnishings[last_idx] = last;
        furnishings.push(furnishing_label(new_id));
        handles.push(furnishing_handle(new_id).hex());
        placed += 1;
    }

    for v in file.objects.cabinets {
        let mut c: Cabinet = serde_json::from_value(v).map_err(|e| EngineError::Other(format!("bad stored cabinet: {e}")))?;
        let old = c.id.0;
        if let Some(pull) = &c.pull {
            let key = c.pull_symbol.clone().unwrap_or_else(|| pull.clone());
            if !doc.arch.symbols.contains_key(&key) {
                if let Some(mesh) = symbol_meshes.get(&key).cloned() {
                    doc.arch.symbols.insert(key.clone(), mesh);
                }
            }
            if file.symbols.get(&key).is_none() && !c.pull_symbol.clone().unwrap_or_default().is_empty() {
                return Err(EngineError::Other(format!("missing symbol for pull {}", c.pull.clone().unwrap_or_default())));
            }
        }
        let p = c.position;
        let rotated = apply_rotation([p.x, p.y], rotation);
        c.position = Vec2::new(at.x + rotated[0], at.y + rotated[1]);
        c.rotation += rotation;
        let new_id = doc.arch.push_cabinet(c.clone());
        map.insert(old, new_id.0);
        cabinets.push(cabinet_label(new_id));
        handles.push(handle_json(cabinet_handle(new_id)));
        placed += 1;
    }

    for v in file.objects.fixtures {
        let mut x: Fixture = serde_json::from_value(v).map_err(|e| EngineError::Other(format!("bad stored fixture: {e}")))?;
        let old = x.id.0;
        let p = x.position;
        let rotated = apply_rotation([p.x, p.y], rotation);
        x.position = Vec2::new(at.x + rotated[0], at.y + rotated[1]);
        x.rotation += rotation;
        let new_id = doc.arch.push_fixture(x.clone());
        map.insert(old, new_id.0);
        fixtures.push(fixture_label(new_id));
        handles.push(handle_json(fixture_handle(new_id)));
        placed += 1;
    }

    if placed == 0 {
        return Err(EngineError::Other(format!("user item `{}` has no objects", item.id)));
    }

    let mut out = json!({ "furnishings": furnishings, "cabinets": cabinets, "fixtures": fixtures, "handles": handles });
    if let Some(note) = doc.arch.fit_images(cadcraft_doc::arch::MAX_IMAGE_FILES_BYTES) {
        out["note"] = json!(note);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use cadcraft_arch::library::ItemKind;
    use cadcraft_doc::arch::{ArchId, Cabinet, Fixture, Furnishing, Placement};

    use super::*;

    /// The shared test readers (library::testing): a `OnceLock` keeps the first installation for the whole test binary,
    /// so a stub here (no sample set) left every later test without the sample items, depending on test order.
    fn install_test_io() {
        crate::library::testing::install_io();
    }

    fn temp_dir() -> PathBuf {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("cadcraft-user-{}-{unique}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn add_stores_three_objects_relative_to_the_insertion_point() {
        let dir = temp_dir();
        let mut a = Furnishing {
            id: ArchId(0),
            item: "armchair".into(),
            symbol: "armchair".into(),
            name: "A".into(),
            category: "Furniture".into(),
            symbol_type: "chair".into(),
            placement: Placement::Floor,
            level: 0,
            at: [2.0, 2.0],
            rotation: 0.0,
            elevation: 0.0,
            size: [0.6, 0.6, 0.9],
            ..Default::default()
        };
        let mut b = a.clone();
        b.id = ArchId(1);
        b.at = [3.0, 2.0];
        let mut c = a.clone();
        c.id = ArchId(2);
        c.at = [2.0, 3.0];
        let mut group = StoredObjects::default();
        group.furnishings = vec![serde_json::to_value(&a).unwrap(), serde_json::to_value(&b).unwrap(), serde_json::to_value(&c).unwrap()];
        let item = save_group_item(&dir, "Dining set", group, None).unwrap();
        let path = user_dir_file(&dir, "dining-set");
        assert!(path.exists());
        let file: UserItemFile = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(file.objects.furnishings.len(), 3);
        for object in &file.objects.furnishings {
            let at = object["at"].as_array().unwrap();
            assert!(at[0].as_f64().unwrap().abs() <= 2.0);
            assert!(at[1].as_f64().unwrap().abs() <= 2.0);
        }
    }

    #[test]
    fn a_user_item_survives_a_new_session() {
        let dir = temp_dir();
        let rec = ItemRecord {
            id: "user:stool".into(),
            name: "Stool".into(),
            category: "User catalog".into(),
            catalog: "user".into(),
            kind: ItemKind::Group,
            ..Default::default()
        };
        let mut group = StoredObjects::default();
        let mut f = Furnishing {
            id: ArchId(0),
            item: "armchair".into(),
            symbol: "armchair".into(),
            name: "A".into(),
            category: "Furniture".into(),
            symbol_type: "chair".into(),
            placement: Placement::Floor,
            level: 0,
            at: [1.0, 1.0],
            rotation: 0.0,
            elevation: 0.0,
            size: [0.6, 0.6, 0.9],
            ..Default::default()
        };
        f.id = ArchId(0);
        group.furnishings.push(serde_json::to_value(&f).unwrap());
        let item = UserItemFile {
            record: rec,
            objects: group,
            symbols: BTreeMap::from([("armchair".to_string(), "armchair".to_string())]),
            source_item: None,
        };
        write_user_file(&dir, &item).unwrap();
        let reread = read_user_file(&dir, "user:stool").unwrap();
        assert_eq!(reread.record.id, "user:stool");
        assert_eq!(reread.objects.furnishings.len(), 1);
    }

    #[test]
    fn place_group_moves_the_same_meshes() {
        install_test_io();
        let dir = temp_dir();
        let rec = ItemRecord {
            id: "user:table".into(),
            name: "Table".into(),
            category: "User catalog".into(),
            catalog: "user".into(),
            kind: ItemKind::Group,
            ..Default::default()
        };
        let mut group = StoredObjects::default();
        let mut f = Furnishing {
            id: ArchId(0),
            item: "armchair".into(),
            symbol: "armchair".into(),
            name: "A".into(),
            category: "Furniture".into(),
            symbol_type: "chair".into(),
            placement: Placement::Floor,
            level: 0,
            at: [0.0, 0.0],
            rotation: 0.0,
            elevation: 0.0,
            size: [0.6, 0.6, 0.9],
            ..Default::default()
        };
        group.furnishings.push(serde_json::to_value(&f).unwrap());
        let item = UserItemFile {
            record: rec.clone(),
            objects: group,
            symbols: BTreeMap::from([("armchair".to_string(), "armchair".to_string())]),
            source_item: None,
        };
        write_user_file(&dir, &item).unwrap();

        let symbol_file = dir.join("user").join("armchair.glb");
        fs::create_dir_all(symbol_file.parent().unwrap()).unwrap();
        fs::write(&symbol_file, b"glTF").unwrap();
        let mut lib = crate::library::Library::with_user_dir(Some(dir.clone()));
        lib.add_user_item(ItemRecord {
            id: "armchair".to_string(),
            name: "Armchair".to_string(),
            category: "Furniture".to_string(),
            folder: "Chairs and stools".to_string(),
            kind: ItemKind::Symbol,
            symbol_type: "chair".to_string(),
            catalog: "user".to_string(),
            file: Some("armchair.glb".to_string()),
            source: "user".to_string(),
            licence: "CC0-1.0".to_string(),
            author: "CADCraft".to_string(),
            ..Default::default()
        });

        let mut s = crate::Session::new();
        s.library = lib;
        let r = place_group(&mut s, &rec, Vec2::new(5.0, 0.0), 0.0).unwrap();
        assert_eq!(r["furnishings"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn place_group_reads_its_symbols() {
        install_test_io();
        let dir = temp_dir();
        let rec = ItemRecord {
            id: "user:table".into(),
            name: "Table".into(),
            category: "User catalog".into(),
            catalog: "user".into(),
            kind: ItemKind::Group,
            ..Default::default()
        };
        let mut group = StoredObjects::default();
        let mut f = Furnishing {
            id: ArchId(0),
            item: "armchair".into(),
            symbol: "armchair".into(),
            name: "A".into(),
            category: "Furniture".into(),
            symbol_type: "chair".into(),
            placement: Placement::Floor,
            level: 0,
            at: [0.0, 0.0],
            rotation: 0.0,
            elevation: 0.0,
            size: [0.6, 0.6, 0.9],
            ..Default::default()
        };
        group.furnishings.push(serde_json::to_value(&f).unwrap());
        let item = UserItemFile {
            record: rec.clone(),
            objects: group,
            symbols: BTreeMap::from([("armchair".to_string(), "armchair".to_string())]),
            source_item: None,
        };
        write_user_file(&dir, &item).unwrap();

        let symbol_file = dir.join("user").join("armchair.glb");
        fs::create_dir_all(symbol_file.parent().unwrap()).unwrap();
        fs::write(&symbol_file, b"glTF").unwrap();
        let mut lib = crate::library::Library::with_user_dir(Some(dir.clone()));
        lib.add_user_item(ItemRecord {
            id: "armchair".to_string(),
            name: "Armchair".to_string(),
            category: "Furniture".to_string(),
            folder: "Chairs and stools".to_string(),
            kind: ItemKind::Symbol,
            symbol_type: "chair".to_string(),
            catalog: "user".to_string(),
            file: Some("armchair.glb".to_string()),
            source: "user".to_string(),
            licence: "CC0-1.0".to_string(),
            author: "CADCraft".to_string(),
            ..Default::default()
        });

        let mut s = crate::Session::new();
        s.library = lib;
        let _ = s.library.symbol("armchair");
        let r = place_group(&mut s, &rec, Vec2::ZERO, 0.0);
        assert!(r.is_ok(), "{r:?}");
    }

    #[test]
    fn copy_makes_an_editable_copy() {
        let dir = temp_dir();
        let item = ItemRecord {
            id: "armchair".into(),
            name: "Armchair".into(),
            category: "Furniture".into(),
            catalog: "builtin".into(),
            kind: ItemKind::Symbol,
            ..Default::default()
        };
        let new = save_group_item(&dir, &item.name, StoredObjects::default(), Some(item.id.clone())).unwrap();
        assert_eq!(new.record.catalog, "user");
        assert!(!new.record.read_only);
        assert_eq!(new.source_item.as_deref(), Some(item.id.as_str()));
    }

    #[test]
    fn stock_items_stay_read_only() {
        let dir = temp_dir();
        let item = ItemRecord {
            id: "sofa-futon".into(),
            name: "Sofa".into(),
            category: "Furniture".into(),
            catalog: "sample".into(),
            read_only: true,
            ..Default::default()
        };
        let file = read_user_file(&dir, &item.id);
        assert!(file.is_err());
        assert!(item.read_only);
    }

    #[test]
    fn delete_moves_to_the_trash() {
        let dir = temp_dir();
        let user = UserItemFile {
            record: ItemRecord {
                id: "user:alpha".into(),
                name: "Alpha".into(),
                category: "User catalog".into(),
                catalog: "user".into(),
                kind: ItemKind::Group,
                ..Default::default()
            },
            objects: StoredObjects::default(),
            symbols: BTreeMap::new(),
            source_item: None,
        };
        write_user_file(&dir, &user).unwrap();
        move_to_trash(&dir, "user:alpha").unwrap();
        assert!(user_dir_file(&dir, "alpha").exists() == false);
        assert!(trash_dir_file(&dir, "alpha").exists());
    }

    #[test]
    fn restore_and_empty_the_trash() {
        let dir = temp_dir();
        let user = UserItemFile {
            record: ItemRecord {
                id: "user:alpha".into(),
                name: "Alpha".into(),
                category: "User catalog".into(),
                catalog: "user".into(),
                kind: ItemKind::Group,
                ..Default::default()
            },
            objects: StoredObjects::default(),
            symbols: BTreeMap::new(),
            source_item: None,
        };
        write_user_file(&dir, &user).unwrap();
        move_to_trash(&dir, "user:alpha").unwrap();
        restore_from_trash(&dir, "user:alpha").unwrap();
        assert!(user_dir_file(&dir, "alpha").exists());
        move_to_trash(&dir, "user:alpha").unwrap();
        assert_eq!(empty_trash(&dir), 1);
        assert!(trash_dir_file(&dir, "alpha").exists() == false);
    }

    #[test]
    fn slugs_are_unique() {
        let dir = temp_dir();
        let a = save_group_item(&dir, "Kitchen Table", StoredObjects::default(), None).unwrap();
        let b = save_group_item(&dir, "Kitchen Table", StoredObjects::default(), None).unwrap();
        assert_ne!(a.record.id, b.record.id);
        assert!(a.record.id.ends_with("-2") == false || b.record.id.ends_with("-2") == false);
    }

    #[test]
    fn slugify_handles_special_characters() {
        assert_eq!(slugify("Hello World"), "hello-world");
        assert_eq!(slugify("Café au lait"), "caf-au-lait");
        assert_eq!(slugify("  spaced  "), "spaced");
        assert_eq!(slugify("a---b"), "a-b");
        assert_eq!(slugify("123"), "123");
        assert_eq!(slugify("$$$"), "item");
    }

    #[test]
    fn slugify_truncates_long_names() {
        let long = "a".repeat(100);
        let s = slugify(&long);
        assert_eq!(s.len(), 48);
        let long_hyphen = "a-".repeat(60);
        let s2 = slugify(&long_hyphen);
        assert!(s2.len() <= 48);
        assert!(!s2.ends_with('-'));
    }

    #[test]
    fn place_group_empty_objects_errors() {
        install_test_io();
        let dir = temp_dir();
        let rec = ItemRecord {
            id: "user:empty".into(),
            name: "Empty".into(),
            category: "User catalog".into(),
            catalog: "user".into(),
            kind: ItemKind::Group,
            ..Default::default()
        };
        let item = UserItemFile { record: rec.clone(), objects: StoredObjects::default(), symbols: BTreeMap::new(), source_item: None };
        write_user_file(&dir, &item).unwrap();

        let lib = crate::library::Library::with_user_dir(Some(dir.clone()));
        let mut s = crate::Session::new();
        s.library = lib;
        let r = place_group(&mut s, &rec, Vec2::ZERO, 0.0);
        assert!(r.is_err(), "empty group should error");
    }

    #[test]
    fn a_placed_group_returns_handles_that_move_takes() {
        // 11-04: phase-14 check 08 moved a placed dining set back by the `handles` its placement returned and nothing
        // moved: they were the labels (`f3`, ...), which no command takes.
        install_test_io();
        let dir = temp_dir();
        let mut s = crate::Session::new();
        s.library = crate::library::Library::with_user_dir(Some(dir.clone()));
        s.new_drawing(true);
        s.execute("library.place", &json!({"item": "table-dining-150", "at": [2.0, 2.0]})).unwrap();
        s.execute("library.place", &json!({"item": "chair-dining-wood", "at": [2.0, 1.4]})).unwrap();
        s.execute("library.add", &json!({"objects": ["f0", "f1"], "name": "Pair", "insertionPoint": [2.0, 2.0]})).unwrap();
        let r = s.execute("library.place", &json!({"item": "user:pair", "at": [7.0, 2.0]})).unwrap();
        assert_eq!(r["furnishings"], json!(["f2", "f3"]), "{r}");
        let moved = s.execute("move", &json!({"handles": r["handles"].clone(), "delta": [-5.0, 0.0]})).unwrap();
        assert_eq!(moved["moved"], json!(2), "placed {r}, moved {moved}");
        let doc = s.doc().unwrap();
        for (a, b) in [(0, 2), (1, 3)] {
            let (fa, fb) = (&doc.arch.furnishings[a], &doc.arch.furnishings[b]);
            assert!((fa.at[0] - fb.at[0]).abs() < 1e-9 && (fa.at[1] - fb.at[1]).abs() < 1e-9, "{:?} / {:?}", fa.at, fb.at);
        }
    }

    #[test]
    fn copy_to_user_catalog_takes_a_stock_item_and_keeps_its_id() {
        // 11-04: phase-14 check 08's `library.copy {"item": "sofa-futon"}` was refused ("a stock item is read-only: Copy
        // to User Catalog first"), and a copy took its id from the name ("Futon couch"), not the item.
        install_test_io();
        let dir = temp_dir();
        let mut s = crate::Session::new();
        s.library = crate::library::Library::with_user_dir(Some(dir.clone()));
        s.new_drawing(true);
        let r = s.execute("library.copy", &json!({"item": "sofa-futon"})).unwrap();
        assert_eq!(r["item"], json!("user:sofa-futon"), "{r}");
        s.execute("library.edit", &json!({"item": "user:sofa-futon", "name": "Guest futon", "notes": "for the den"})).unwrap();
        let copy = s.execute("library.item", &json!({"item": "user:sofa-futon"})).unwrap();
        assert_eq!(copy["item"]["name"], json!("Guest futon"), "{copy}");
        assert_eq!(copy["item"]["readOnly"], json!(false), "{copy}");
        assert_eq!(copy["item"]["category"], json!("User catalog"), "the copy is in the User catalog: {copy}");
        let stock = s.execute("library.item", &json!({"item": "sofa-futon"})).unwrap();
        assert_eq!(stock["item"]["name"], json!("Futon couch"), "{stock}");
        assert_eq!(stock["item"]["readOnly"], json!(true), "{stock}");
        let again = s.execute("library.copy", &json!({"item": "sofa-futon"})).unwrap();
        assert_eq!(again["item"], json!("user:sofa-futon-2"), "{again}");
    }

    #[test]
    fn editing_or_deleting_a_stock_id_never_touches_its_copy() {
        // 11-05: with the copy stored as user/sofa-futon.json, `library.delete {"item": "sofa-futon"}` read that file (the
        // stock id with no `user:` prefix maps to the same slug) and trashed the user's copy instead of refusing.
        install_test_io();
        let dir = temp_dir();
        let mut s = crate::Session::new();
        s.library = crate::library::Library::with_user_dir(Some(dir.clone()));
        s.new_drawing(true);
        s.execute("library.copy", &json!({"item": "sofa-futon"})).unwrap();
        assert!(s.execute("library.edit", &json!({"item": "sofa-futon", "name": "Renamed"})).is_err(), "editing a stock item is refused");
        assert!(s.execute("library.delete", &json!({"item": "sofa-futon"})).is_err(), "deleting a stock item is refused");
        let copy = s.execute("library.item", &json!({"item": "user:sofa-futon"})).unwrap();
        assert_eq!(copy["item"]["name"], json!("Futon couch"), "the copy is untouched: {copy}");
        let trash = s.execute("library.trash", &json!({"action": "list"})).unwrap();
        assert_eq!(trash["trash"], json!([]), "{trash}");
    }

    fn session_with_library() -> crate::Session {
        install_test_io();
        let mut s = crate::Session::new();
        s.library = crate::library::Library::with_user_dir(Some(temp_dir()));
        s.new_drawing(true);
        s
    }

    #[test]
    fn a_copied_stock_item_places_as_its_source_under_the_copys_name() {
        let mut s = session_with_library();
        let copy = s.execute("library.copy", &json!({"item": "sofa-futon"})).unwrap();
        let id = copy["item"].as_str().unwrap().to_string();
        s.execute("library.edit", &json!({"item": id, "name": "Guest futon"})).unwrap();
        let r = s.execute("library.place", &json!({"item": id, "at": [2.0, 2.0]})).unwrap();
        assert_eq!(r["furnishing"], json!("f0"), "{r}");
        let stock = s.execute("library.place", &json!({"item": "sofa-futon", "at": [5.0, 2.0]})).unwrap();
        let doc = s.doc().unwrap();
        let (f, g) = (&doc.arch.furnishings[0], &doc.arch.furnishings[1]);
        assert_eq!((f.item.as_str(), f.name.as_str()), ("sofa-futon", "Guest futon"), "{r} {stock}");
        assert_eq!(f.size, g.size);
        assert_eq!((&f.symbol_type, &f.category, &f.symbol), (&g.symbol_type, &g.category, &g.symbol));
        assert_eq!(f.placement, g.placement);
    }

    #[test]
    fn an_edited_copys_size_is_the_placed_size() {
        let mut s = session_with_library();
        let id = s.execute("library.copy", &json!({"item": "sofa-futon"})).unwrap()["item"].as_str().unwrap().to_string();
        s.execute("library.edit", &json!({"item": id, "size": [1.1, 0.9, 0.8]})).unwrap();
        s.execute("library.place", &json!({"item": id, "at": [2.0, 2.0]})).unwrap();
        assert_eq!(s.doc().unwrap().arch.furnishings[0].size, [1.1, 0.9, 0.8]);
    }

    #[test]
    fn a_copied_sink_drops_into_the_counter_like_the_stock_sink() {
        let mut s = session_with_library();
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        s.execute("wall", &json!({"points": ring, "thickness": 0.2, "exterior": true})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 1.0, "width": 0.9, "fronts": "drawerOverDoor"})).unwrap();
        let id = s.execute("library.copy", &json!({"item": "own:sink-kitchen"})).unwrap()["item"].as_str().unwrap().to_string();
        let r = s.execute("library.place", &json!({"item": id, "at": [0.95, 0.35]})).unwrap();
        assert_eq!(r["host"], json!({"kind": "cabinet", "cabinet": "cb0"}), "{r}");
        let f = s.doc().unwrap().arch.furnishings[0].clone();
        assert_eq!(f.placement, cadcraft_doc::arch::Placement::Counter);
        assert_eq!(f.item, "own:sink-kitchen");
        assert!(f.cutout.is_some());
        assert!((f.at[0] - 0.9).abs() < 1e-9 && (f.at[1] - 0.3).abs() < 1e-9, "{:?}", f.at);
    }

    #[test]
    fn a_copy_of_a_copy_places_as_the_same_source() {
        let mut s = session_with_library();
        let a = s.execute("library.copy", &json!({"item": "sofa-futon"})).unwrap()["item"].as_str().unwrap().to_string();
        s.execute("library.edit", &json!({"item": a, "name": "Den futon", "size": [1.9, 0.95, 0.85]})).unwrap();
        let b = s.execute("library.copy", &json!({"item": a})).unwrap()["item"].as_str().unwrap().to_string();
        assert_ne!(a, b);
        s.execute("library.delete", &json!({"item": a})).unwrap();
        s.execute("library.place", &json!({"item": b, "at": [2.0, 2.0]})).unwrap();
        let f = s.doc().unwrap().arch.furnishings[0].clone();
        assert_eq!((f.item.as_str(), f.name.as_str(), f.size), ("sofa-futon", "Den futon", [1.9, 0.95, 0.85]));
    }

    #[test]
    fn a_copy_of_a_group_keeps_its_objects() {
        let mut s = session_with_library();
        s.execute("library.place", &json!({"item": "table-dining-150", "at": [2.0, 2.0]})).unwrap();
        s.execute("library.place", &json!({"item": "chair-dining-wood", "at": [2.0, 1.4]})).unwrap();
        s.execute("library.add", &json!({"objects": ["f0", "f1"], "name": "Pair", "insertionPoint": [2.0, 2.0]})).unwrap();
        let c = s.execute("library.copy", &json!({"item": "user:pair"})).unwrap()["item"].as_str().unwrap().to_string();
        s.execute("library.delete", &json!({"item": "user:pair"})).unwrap();
        let r = s.execute("library.place", &json!({"item": c, "at": [7.0, 2.0]})).unwrap();
        assert_eq!(r["furnishings"], json!(["f2", "f3"]), "{r}");
    }

    #[test]
    fn a_copy_whose_source_is_gone_is_refused() {
        let mut s = session_with_library();
        let dir = s.library.user_dir().unwrap();
        let rec = ItemRecord { id: "user:orphan".into(), name: "Orphan".into(), catalog: "user".into(), kind: ItemKind::Group, ..Default::default() };
        write_user_file(&dir, &UserItemFile { record: rec, source_item: Some("no-such-item".into()), ..Default::default() }).unwrap();
        s.library.reload();
        let e = s.execute("library.place", &json!({"item": "user:orphan", "at": [1.0, 1.0]})).unwrap_err().to_string();
        assert!(e.contains("user:orphan") && e.contains("no-such-item"), "{e}");
        assert!(s.doc().unwrap().arch.furnishings.is_empty());
    }

    #[test]
    fn place_group_rotates_cabinets_correctly() {
        install_test_io();
        let dir = temp_dir();
        let rec = ItemRecord {
            id: "user:rot".into(),
            name: "Rot".into(),
            category: "User catalog".into(),
            catalog: "user".into(),
            kind: ItemKind::Group,
            ..Default::default()
        };
        let mut group = StoredObjects::default();
        let c = Cabinet { id: ArchId(0), position: Vec2::new(1.0, 0.0), rotation: 0.0, ..Default::default() };
        group.cabinets.push(serde_json::to_value(&c).unwrap());
        let item = UserItemFile { record: rec.clone(), objects: group, symbols: BTreeMap::new(), source_item: None };
        write_user_file(&dir, &item).unwrap();

        let lib = crate::library::Library::with_user_dir(Some(dir.clone()));
        let mut s = crate::Session::new();
        s.library = lib;
        let r = place_group(&mut s, &rec, Vec2::new(5.0, 0.0), 90.0).unwrap();
        let doc = s.doc().unwrap();
        let cab = doc.arch.cabinets.first().unwrap();
        // (1,0) rotated 90 CCW = (0,1), translated to (5,1)
        assert!((cab.position.x - 5.0).abs() < 1e-9, "cabinet x: {}", cab.position.x);
        assert!((cab.position.y - 1.0).abs() < 1e-9, "cabinet y: {}", cab.position.y);
    }

    #[test]
    fn a_copied_wall_item_hosts_on_its_wall() {
        let mut s = session_with_library();
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        s.execute("wall", &json!({"points": ring, "thickness": 0.2, "exterior": true})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let copy = s.execute("library.copy", &json!({"item": "towel-rack"})).unwrap();
        let id = copy["item"].as_str().unwrap().to_string();
        // Clicked 0.2 m off w0's inner face (y = 0): its back on the face, at its catalog elevation.
        let r = s.execute("library.place", &json!({"item": id, "at": [2.0, 0.2]})).unwrap();
        assert_eq!(r["host"], json!({"kind": "wall", "wall": "w0"}), "{r}");
        let f = s.doc().unwrap().arch.furnishings[0].clone();
        assert_eq!(f.host, cadcraft_doc::arch::FurnishingHost::Wall { wall: cadcraft_doc::arch::ArchId(0) });
        assert_eq!(f.item, "towel-rack", "the placed furnishing's item is the source id");
    }

    #[test]
    fn a_copied_door_item_runs_the_door_command() {
        let mut s = session_with_library();
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        s.execute("wall", &json!({"points": ring, "thickness": 0.2, "exterior": true})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let copy = s.execute("library.copy", &json!({"item": "door:hinged"})).unwrap();
        let id = copy["item"].as_str().unwrap().to_string();
        // 0.2 m from w0's centre line (y = -0.1), 1.1 m along it from its start (-0.1, -0.1).
        let r = s.execute("library.place", &json!({"item": id, "at": [1.0, 0.1]})).unwrap();
        assert_eq!(r["via"], "door", "{r}");
        assert_eq!(r["openings"][0]["wall"], "w0", "{r}");
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_eq!(o.style, "hinged");
    }

    #[test]
    fn a_chain_of_copies_places_as_the_original_source() {
        let mut s = session_with_library();
        let a = s.execute("library.copy", &json!({"item": "sofa-futon"})).unwrap()["item"].as_str().unwrap().to_string();
        let b = s.execute("library.copy", &json!({"item": a.clone()})).unwrap()["item"].as_str().unwrap().to_string();
        let c = s.execute("library.copy", &json!({"item": b.clone()})).unwrap()["item"].as_str().unwrap().to_string();
        assert_ne!(a, b);
        assert_ne!(b, c);
        s.execute("library.delete", &json!({"item": a.clone()})).unwrap();
        s.execute("library.delete", &json!({"item": b.clone()})).unwrap();
        let r = s.execute("library.place", &json!({"item": c, "at": [2.0, 2.0]})).unwrap();
        assert_eq!(r["furnishing"], json!("f0"), "{r}");
        let f = s.doc().unwrap().arch.furnishings[0].clone();
        assert_eq!(f.item, "sofa-futon", "the chain resolves to the original source");
    }

    #[test]
    fn a_copied_item_places_with_rotation() {
        let mut s = session_with_library();
        let copy = s.execute("library.copy", &json!({"item": "armchair"})).unwrap();
        let id = copy["item"].as_str().unwrap().to_string();
        let r = s.execute("library.place", &json!({"item": id, "at": [2.0, 2.0], "rotation": 45})).unwrap();
        assert_eq!(r["furnishing"], json!("f0"), "{r}");
        let f = s.doc().unwrap().arch.furnishings[0].clone();
        assert_eq!(f.rotation, 45.0, "rotation applies to copied items");
        assert_eq!(f.item, "armchair");
    }

    #[test]
    fn place_group_rotates_fixtures_correctly() {
        install_test_io();
        let dir = temp_dir();
        let rec = ItemRecord {
            id: "user:rotx".into(),
            name: "RotX".into(),
            category: "User catalog".into(),
            catalog: "user".into(),
            kind: ItemKind::Group,
            ..Default::default()
        };
        let mut group = StoredObjects::default();
        let f = Fixture { id: ArchId(0), position: Vec2::new(0.0, 2.0), rotation: 0.0, ..Default::default() };
        group.fixtures.push(serde_json::to_value(&f).unwrap());
        let item = UserItemFile { record: rec.clone(), objects: group, symbols: BTreeMap::new(), source_item: None };
        write_user_file(&dir, &item).unwrap();

        let lib = crate::library::Library::with_user_dir(Some(dir.clone()));
        let mut s = crate::Session::new();
        s.library = lib;
        let r = place_group(&mut s, &rec, Vec2::new(0.0, 0.0), 180.0).unwrap();
        let doc = s.doc().unwrap();
        let fix = doc.arch.fixtures.first().unwrap();
        // (0,2) rotated 180 = (0,-2)
        assert!((fix.position.x - 0.0).abs() < 1e-9, "fixture x: {}", fix.position.x);
        assert!((fix.position.y - (-2.0)).abs() < 1e-9, "fixture y: {}", fix.position.y);
    }

    #[test]
    fn group_anchor_with_only_cabinets_and_fixtures() {
        let mut obj = StoredObjects::default();
        let c = Cabinet { id: ArchId(0), position: Vec2::new(2.0, 0.0), ..Default::default() };
        obj.cabinets.push(serde_json::to_value(&c).unwrap());
        let f = Fixture { id: ArchId(0), position: Vec2::new(0.0, 4.0), ..Default::default() };
        obj.fixtures.push(serde_json::to_value(&f).unwrap());
        let anchor = group_anchor(&obj);
        assert!((anchor[0] - 1.0).abs() < 1e-9, "x: {}", anchor[0]);
        assert!((anchor[1] - 2.0).abs() < 1e-9, "y: {}", anchor[1]);
    }

    #[test]
    fn normalize_group_objects_for_cabinets_and_fixtures() {
        let mut obj = StoredObjects::default();
        let c = Cabinet { id: ArchId(0), position: Vec2::new(3.0, 1.0), ..Default::default() };
        obj.cabinets.push(serde_json::to_value(&c).unwrap());
        let f = Fixture { id: ArchId(0), position: Vec2::new(1.0, 5.0), ..Default::default() };
        obj.fixtures.push(serde_json::to_value(&f).unwrap());
        normalize_group_objects(&mut obj, [2.0, 2.0]);
        let cab_pos = obj.cabinets[0]["position"].as_object().unwrap();
        assert!((cab_pos["x"].as_f64().unwrap() - 1.0).abs() < 1e-9);
        assert!((cab_pos["y"].as_f64().unwrap() - (-1.0)).abs() < 1e-9);
        let fix_pos = obj.fixtures[0]["position"].as_object().unwrap();
        assert!((fix_pos["x"].as_f64().unwrap() - (-1.0)).abs() < 1e-9);
        assert!((fix_pos["y"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn group_anchor_ignores_nan_positions() {
        let mut obj = StoredObjects::default();
        let c = Cabinet { id: ArchId(0), position: Vec2::new(f64::NAN, 0.0), ..Default::default() };
        obj.cabinets.push(serde_json::to_value(&c).unwrap());
        let f = Fixture { id: ArchId(0), position: Vec2::new(4.0, 0.0), ..Default::default() };
        obj.fixtures.push(serde_json::to_value(&f).unwrap());
        let anchor = group_anchor(&obj);
        assert!((anchor[0] - 4.0).abs() < 1e-9, "x: {}", anchor[0]);
        assert!((anchor[1] - 0.0).abs() < 1e-9, "y: {}", anchor[1]);
    }
}
