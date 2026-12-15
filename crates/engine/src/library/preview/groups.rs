//! Previews of user items: a group shows its stored objects, a copy follows its source.

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_doc::arch::Level;
use cadcraft_geom::Vec2;

use super::{Preview, item_preview, scene_preview};
use crate::Session;
use crate::library::Library;
use crate::library::user::{place_group, read_user_file};

/// The stored objects of a user group placed at the origin in an empty one-level model, or the
/// preview of a copy's source. `None` for any other item, and for a material copy (the material
/// branch draws it).
pub fn preview(lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    if item.catalog != "user" || item.kind == ItemKind::Material || item.of.as_deref() == Some("material") {
        return Ok(None);
    }
    let Some(dir) = lib.user_dir() else { return Ok(None) };
    let Ok(file) = read_user_file(&dir, &item.id) else { return Ok(None) };
    let o = &file.objects;
    if !(o.furnishings.is_empty() && o.cabinets.is_empty() && o.fixtures.is_empty()) {
        return group_preview(lib, item);
    }
    let Some(source) = file.source_item.as_deref().filter(|s| *s != item.id) else { return Ok(None) };
    let Some(record) = lib.item(source).cloned() else { return Ok(None) };
    if record.of.as_deref() == Some("material") || record.kind == ItemKind::Material {
        return Ok(None);
    }
    if let Some(p) = item_preview(lib, &record)? {
        return Ok(Some(p));
    }
    // A furniture symbol has no preview scene of its own: place the copy as the furnishing it is.
    if record.kind == ItemKind::Symbol { scratch_preview(lib, item, false) } else { Ok(None) }
}

/// Place the group at the origin in a scratch session that borrows the library, and keep all meshes.
fn group_preview(lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    scratch_preview(lib, item, true)
}

/// Place `item` at the origin (as a group, or as `library.place` does) in an empty one-level model
/// of a scratch session that borrows the library, and keep every mesh.
fn scratch_preview(lib: &mut Library, item: &ItemRecord, group: bool) -> Result<Option<Preview>, String> {
    let mut s = Session::new();
    s.new_drawing(true);
    std::mem::swap(&mut s.library, lib);
    let placed = place_in(&mut s, item, group);
    std::mem::swap(&mut s.library, lib);
    let model = placed?;
    let preview = scene_preview(&model, &|_| true);
    Ok(Some(preview).filter(|p| !p.meshes.is_empty()))
}

fn place_in(s: &mut Session, item: &ItemRecord, group: bool) -> Result<cadcraft_doc::arch::ArchModel, String> {
    {
        let mut doc = s.doc_mut().map_err(|e| e.to_string())?;
        doc.arch.levels = vec![Level { index: 0, name: "Level 1".to_string(), ..Level::default() }];
    }
    if group {
        place_group(s, item, Vec2::ZERO, 0.0).map_err(|e| e.to_string())?;
    } else {
        s.execute("library.place", &serde_json::json!({"item": item.id, "at": [0.0, 0.0]})).map_err(|e| e.to_string())?;
    }
    s.doc().map(|d| d.arch.clone()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_arch::library::ItemKind;
    use serde_json::json;
    use std::path::PathBuf;

    fn temp_dir() -> PathBuf {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("cadcraft-gpreview-{}-{unique}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn session() -> Session {
        crate::library::testing::install_io();
        let mut s = Session::new();
        s.library = Library::with_user_dir(Some(temp_dir()));
        s.new_drawing(true);
        s
    }

    #[test]
    fn every_light_fixture_item_has_a_mesh_icon() {
        let mut s = session();
        let ids: Vec<String> = s.library.items().iter().filter(|i| i.kind == ItemKind::LightFixture).map(|i| i.id.clone()).collect();
        assert!(!ids.is_empty(), "sample set should have light fixture items");
        for id in ids {
            let resp = s.execute("library.icon", &json!({"item": id.clone()})).expect("library.icon should run for light fixture");
            assert_eq!(resp["drawn"], "mesh", "light fixture {id} should have a mesh icon");
        }
    }

    fn add_pair(s: &mut Session) -> String {
        s.execute("library.place", &json!({"item": "table-dining-150", "at": [2.0, 2.0]})).expect("place table");
        s.execute("library.place", &json!({"item": "chair-dining-wood", "at": [2.0, 1.4]})).expect("place chair");
        s.execute("library.add", &json!({"objects": ["f0", "f1"], "name": "Pair", "insertionPoint": [2.0, 2.0]})).expect("add group");
        "user:pair".to_string()
    }

    #[test]
    fn group_icon_shows_its_objects() {
        let mut s = session();
        let id = add_pair(&mut s);
        let resp = s.execute("library.icon", &json!({"item": id})).expect("library.icon should run for a group");
        assert_eq!(resp["drawn"], "mesh");
        let item = s.library.item("user:pair").cloned().expect("group item");
        let p = preview(&mut s.library, &item).expect("preview").expect("group has a preview");
        assert!(!p.meshes.is_empty());
    }

    #[test]
    fn copy_icon_follows_its_source() {
        let mut s = session();
        let id = s.execute("library.copy", &json!({"item": "sofa-futon"})).expect("copy")["item"].as_str().unwrap_or_default().to_string();
        let resp = s.execute("library.icon", &json!({"item": id})).expect("library.icon should run for a copy");
        assert_eq!(resp["drawn"], "mesh");
        // A copy of a group shows the group's objects.
        let g = add_pair(&mut s);
        let c = s.execute("library.copy", &json!({"item": g})).expect("copy group")["item"].as_str().unwrap_or_default().to_string();
        let resp = s.execute("library.icon", &json!({"item": c})).expect("library.icon should run for a group copy");
        assert_eq!(resp["drawn"], "mesh");
    }

    /// An item that is not in the user catalog is somebody else's preview, never ours.
    #[test]
    fn preview_of_a_non_user_item_is_left_to_other_files() {
        let mut s = session();
        let items: Vec<_> = s.library.items().iter().filter(|i| i.catalog != "user").cloned().collect();
        assert!(!items.is_empty(), "the library should have built-in items");
        for item in items {
            assert!(preview(&mut s.library, &item).expect("a preview should never fail").is_none(), "{} is not a user item", item.id);
        }
    }

    /// A material and a copy of one are drawn by the material branch, so both return `None` here.
    #[test]
    fn preview_of_a_material_copy_is_left_to_the_material_branch() {
        let mut s = session();
        let id =
            s.library.items().iter().find(|i| i.kind == ItemKind::Material).map(|i| i.id.clone()).expect("the library should have a material item");
        let source = s.library.item(&id).cloned().expect("the material item");
        assert!(preview(&mut s.library, &source).expect("preview").is_none(), "{id} is drawn by the material branch");
        let copy = s.execute("library.copy", &json!({"item": id})).expect("copy a material")["item"].as_str().unwrap_or_default().to_string();
        let record = s.library.item(&copy).cloned().expect("the copy");
        assert!(record.kind == ItemKind::Material || record.of.as_deref() == Some("material"), "{copy} is not a material copy");
        assert!(preview(&mut s.library, &record).expect("preview").is_none(), "{copy} is drawn by the material branch");
    }

    /// A copy of a symbol shows the meshes of its source, placed at the origin.
    #[test]
    fn preview_of_a_symbol_copy_shows_its_meshes() {
        let mut s = session();
        let id = "sofa-futon".to_string();
        let copy = s.execute("library.copy", &json!({"item": id})).expect("copy a symbol")["item"].as_str().unwrap_or_default().to_string();
        let record = s.library.item(&copy).cloned().expect("the copy");
        let p = preview(&mut s.library, &record).expect("preview").expect("a symbol copy has a picture");
        assert!(!p.meshes.is_empty(), "{copy} should show the meshes of its source");
    }

    #[test]
    fn lights_and_groups_icons_are_not_the_placeholder() {
        let mut s = session();
        let light = s.library.items().iter().find(|i| i.kind == ItemKind::LightFixture).map(|i| i.id.clone()).expect("a light fixture");
        let group = add_pair(&mut s);
        for id in [light, group] {
            let resp = s.execute("library.icon", &json!({"item": id.clone()})).expect("library.icon should run");
            assert_eq!(resp["drawn"], "mesh", "{id} should not use the placeholder disc");
        }
    }
}
