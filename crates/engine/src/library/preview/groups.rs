//! Previews of grouped items (a later segment fills this in).

use cadcraft_arch::library::ItemRecord;

use super::Preview;
use crate::library::Library;

/// No preview scene yet.
pub fn preview(_lib: &mut Library, _item: &ItemRecord) -> Result<Option<Preview>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_arch::library::ItemKind;
    use serde_json::json;

    #[test]
    fn every_light_fixture_item_has_a_mesh_icon() {
        let mut s = Session::new();
        let ids: Vec<String> = s.library.items().iter().filter(|i| i.kind == ItemKind::LightFixture).map(|i| i.id.clone()).collect();
        let mut found = 0;
        for id in ids {
            found += 1;
            let resp = s.execute("library.icon", &json!({"item": id.clone()})).expect("library.icon should run for light fixture");
            assert_eq!(resp["drawn"], "mesh", "light fixture {} should have a mesh icon", id);
        }
        assert!(found > 0, "sample set should have at least one light fixture item");
    }

    #[test]
    fn group_icon_shows_its_objects() {
        let mut s = Session::new();
        // Find or create a group item to test with.
        let group = s.library.items().iter().find(|i| i.kind == ItemKind::Group);
        let group_id = match group {
            Some(g) => g.id.clone(),
            None => {
                // Create a simple group with one furnishing.
                let furn = s.library.items().iter().find(|i| i.kind == ItemKind::Furnishing).expect("sample set should have a furnishing item");
                let furn_id = furn.id.clone();
                let resp = s
                    .execute(
                        "library.add",
                        &json!({
                            "name": "test group",
                            "kind": "group",
                            "objects": [{"item": furn_id, "at": [0.0, 0.0]}]
                        }),
                    )
                    .expect("library.add group should work");
                resp["id"].as_str().expect("group should have an id").to_string()
            }
        };
        let resp = s.execute("library.icon", &json!({"item": group_id})).expect("library.icon should run for group");
        assert_eq!(resp["drawn"], "mesh", "group should have a mesh icon showing its objects");
    }

    #[test]
    fn copy_icon_follows_its_source() {
        let mut s = Session::new();
        // Find or create a copy item to test with.
        let copy = s.library.items().iter().find(|i| i.of.is_some());
        let copy_id = match copy {
            Some(c) => c.id.clone(),
            None => {
                // Create a copy of a furniture item.
                let furn = s.library.items().iter().find(|i| i.kind == ItemKind::Furnishing).expect("sample set should have a furnishing item");
                let furn_id = furn.id.clone();
                let resp = s.execute("library.copy", &json!({"item": furn_id, "name": "test copy"})).expect("library.copy should work");
                resp["id"].as_str().expect("copy should have an id").to_string()
            }
        };
        let resp = s.execute("library.icon", &json!({"item": copy_id})).expect("library.icon should run for copy");
        assert_eq!(resp["drawn"], "mesh", "copy should have a mesh icon following its source");
    }

    #[test]
    fn lights_and_groups_icons_are_not_the_placeholder() {
        let mut s = Session::new();
        let ids: Vec<(String, ItemKind)> = s
            .library
            .items()
            .iter()
            .filter(|i| i.kind == ItemKind::LightFixture || i.kind == ItemKind::Group)
            .map(|i| (i.id.clone(), i.kind))
            .collect();
        let mut checked = 0;
        for (id, kind) in &ids {
            checked += 1;
            let resp = s.execute("library.icon", &json!({"item": id.clone()})).expect("library.icon should run");
            assert_eq!(resp["drawn"], "mesh", "{:?} should not use the placeholder disc", kind);
        }
        // Light fixtures must exist; groups are optional in the sample set.
        let light_count = ids.iter().filter(|(_, k)| *k == ItemKind::LightFixture).count();
        assert!(light_count > 0, "sample set should have at least one light fixture");
    }
}
