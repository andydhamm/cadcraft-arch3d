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
            let resp = s.execute("library.icon", &json!({"id": id.clone()})).expect("library.icon should run for light fixture");
            assert_eq!(resp["drawn"], "mesh", "light fixture {} should have a mesh icon", id);
        }
        assert!(found > 0, "sample set should have at least one light fixture item");
    }

    #[test]
    fn group_icon_shows_its_objects() {
        let mut s = Session::new();
        let group = s.library.items().iter().find(|i| i.kind == ItemKind::Group).expect("sample set should have a group item");
        let group_id = group.id.clone();
        let resp = s.execute("library.icon", &json!({"id": group_id})).expect("library.icon should run for group");
        assert_eq!(resp["drawn"], "mesh", "group should have a mesh icon showing its objects");
    }

    #[test]
    fn copy_icon_follows_its_source() {
        let mut s = Session::new();
        let copy = s.library.items().iter().find(|i| i.of.is_some()).expect("sample set should have a copy item");
        let copy_id = copy.id.clone();
        let resp = s.execute("library.icon", &json!({"id": copy_id})).expect("library.icon should run for copy");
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
        for (id, kind) in ids {
            checked += 1;
            let resp = s.execute("library.icon", &json!({"id": id.clone()})).expect("library.icon should run");
            assert_eq!(resp["drawn"], "mesh", "{:?} should not use the placeholder disc", kind);
        }
        assert!(checked > 0, "sample set should have light fixtures or groups");
    }
}
