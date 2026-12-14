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
    use crate::session::Session;
    use cadcraft_arch::library::ItemKind;
    use serde_json::json;

    #[test]
    fn every_light_fixture_item_has_a_mesh_icon() {
        let mut s = Session::new();
        let lib = s.library();
        let mut found = 0;
        for item in lib.items() {
            if item.kind == ItemKind::LightFixture {
                found += 1;
                let resp = s.execute("library.icon", json!({"id": item.id.clone()})).expect("library.icon should run for light fixture");
                assert_eq!(resp["drawn"], "mesh", "light fixture {} should have a mesh icon", item.id);
            }
        }
        assert!(found > 0, "sample set should have at least one light fixture item");
    }

    #[test]
    fn group_icon_shows_its_objects() {
        let mut s = Session::new();
        let lib = s.library();
        let group = lib.items().iter().find(|i| i.kind == ItemKind::Group).expect("sample set should have a group item");
        let resp = s.execute("library.icon", json!({"id": group.id.clone()})).expect("library.icon should run for group");
        assert_eq!(resp["drawn"], "mesh", "group {} should have a mesh icon showing its objects", group.id);
    }

    #[test]
    fn copy_icon_follows_its_source() {
        let mut s = Session::new();
        let lib = s.library();
        let copy = lib.items().iter().find(|i| i.of.is_some()).expect("sample set should have a copy item");
        let resp = s.execute("library.icon", json!({"id": copy.id.clone()})).expect("library.icon should run for copy");
        assert_eq!(resp["drawn"], "mesh", "copy {} should have a mesh icon following its source", copy.id);
    }

    #[test]
    fn lights_and_groups_icons_are_not_the_placeholder() {
        let mut s = Session::new();
        let lib = s.library();
        let mut checked = 0;
        for item in lib.items() {
            if item.kind == ItemKind::LightFixture || item.kind == ItemKind::Group {
                checked += 1;
                let resp = s.execute("library.icon", json!({"id": item.id.clone()})).expect("library.icon should run");
                assert_eq!(resp["drawn"], "mesh", "{} {} should not use the placeholder disc", item.kind, item.id);
            }
        }
        assert!(checked > 0, "sample set should have light fixtures or groups");
    }
}
