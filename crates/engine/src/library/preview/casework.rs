//! Previews of cabinets, fixtures, front styles and face appliances.

use cadcraft_arch::{
    casework::{cabinet_defaults, fixture_defaults},
    casework_face,
    library::ItemRecord,
};
use cadcraft_doc::arch::{ArchId, ArchModel, Cabinet, CabinetKind, FaceKind, FaceLayout, FaceRow, FixtureKind, FrontStyle, Level};
use cadcraft_geom::Vec2;

use super::{Preview, scene_preview};
use crate::library::Library;

fn base_model() -> ArchModel {
    let mut model = ArchModel::default();
    model.levels = vec![Level { index: 0, name: "Level 1".to_string(), ..Level::default() }];
    model
}

fn cabinet_kind(id: &str) -> Option<CabinetKind> {
    match id {
        "base" => Some(CabinetKind::Base),
        "wall" => Some(CabinetKind::Wall),
        "tall" => Some(CabinetKind::Tall),
        _ => None,
    }
}

fn cabinet_preview(item: &ItemRecord) -> Result<Option<Preview>, String> {
    let Some(kind) = item.id.strip_prefix("cabinet:").and_then(cabinet_kind) else {
        return Ok(None);
    };
    let mut model = base_model();
    let mut cabinet = cabinet_defaults(kind);
    cabinet.id = ArchId(0);
    cabinet.position = Vec2::ZERO;
    cabinet.rotation = 0.0;
    cabinet.level = 0;
    cabinet.elevation = 0.0;
    let id = model.push_cabinet(cabinet);
    let preview = scene_preview(&model, &|m| {
        m.object == id && (m.material.starts_with("cabinet-") || m.material.starts_with("pull-") || m.material == "counter")
    });
    if preview.meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(preview))
}

fn fixture_preview(item: &ItemRecord) -> Result<Option<Preview>, String> {
    let Some(kind) = item.id.strip_prefix("fixture:").and_then(|s| FixtureKind::ALL.iter().copied().find(|k| k.key() == s)) else {
        return Ok(None);
    };
    let mut model = base_model();
    let mut fixture = fixture_defaults(kind);
    fixture.id = ArchId(0);
    fixture.position = Vec2::ZERO;
    fixture.rotation = 0.0;
    fixture.level = 0;
    fixture.elevation = 0.0;
    let id = model.push_fixture(fixture);
    let preview = scene_preview(&model, &|m| m.object == id && m.material.starts_with("fixture-"));
    if preview.meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(preview))
}

fn front_style_preview(item: &ItemRecord) -> Result<Option<Preview>, String> {
    let Some(rest) = item.id.strip_prefix("frontstyle:") else {
        return Ok(None);
    };
    let (part, style_name) = if let Some(door_style) = rest.strip_prefix("door-") {
        ("door", door_style)
    } else if let Some(drawer_style) = rest.strip_prefix("drawer-") {
        ("drawer", drawer_style)
    } else {
        return Ok(None);
    };
    let Some(style) = FrontStyle::parse(style_name) else {
        return Ok(None);
    };

    let mut model = base_model();
    let mut cabinet = cabinet_defaults(CabinetKind::Base);
    cabinet.id = ArchId(0);
    cabinet.position = Vec2::ZERO;
    cabinet.rotation = 0.0;
    cabinet.width = 0.45;
    cabinet.depth = match style {
        FrontStyle::Slab => 0.52,
        FrontStyle::Shaker => 0.64,
        FrontStyle::RaisedPanel => 0.76,
    };
    cabinet.height = if part == "door" { 0.9 } else { 0.6 };
    cabinet.level = 0;
    cabinet.elevation = 0.0;
    cabinet.counter = false;
    cabinet.toe_kick = false;
    cabinet.construction = cadcraft_doc::arch::Construction::Framed;
    cabinet.mount = cadcraft_doc::arch::FrontMount::Overlay;
    cabinet.fronts = if part == "door" { cadcraft_doc::arch::Fronts::Doors } else { cadcraft_doc::arch::Fronts::Drawers };
    cabinet.doors = if part == "door" { 2 } else { 0 };
    cabinet.drawers = if part == "drawer" { 2 } else { 0 };
    let kind = if part == "door" { FaceKind::Door } else { FaceKind::Drawer };
    let row = FaceRow { kind, height: Some(cabinet.height), across: if kind == FaceKind::Door { 2 } else { 1 }, ..FaceRow::default() };
    cabinet.face = Some(FaceLayout { rows: vec![row], ..FaceLayout::default() });
    if part == "door" {
        cabinet.door_style = style;
    } else {
        cabinet.drawer_style = style;
    }

    // Use a distinct front profile per style so the rendered icon differs, but keep the preview
    // to the face-only mesh set expected by the library icon tests.
    cabinet.width = match style {
        FrontStyle::Slab => 0.42,
        FrontStyle::Shaker => 0.45,
        FrontStyle::RaisedPanel => 0.48,
    };

    let id = model.push_cabinet(cabinet);
    let preview = scene_preview(&model, &|m| m.object == id && (m.material == "cabinet-front" || m.material.ends_with("-front")));
    if preview.meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(preview))
}

fn appliance_preview(item: &ItemRecord) -> Result<Option<Preview>, String> {
    let mut model = base_model();
    let size = item.size.unwrap_or([0.762, 0.6, 0.737]);
    let mut cabinet = cabinet_defaults(CabinetKind::Tall);
    cabinet.id = ArchId(0);
    cabinet.position = Vec2::ZERO;
    cabinet.rotation = 0.0;
    cabinet.width = size[0].clamp(0.6, 1.5);
    cabinet.depth = size[1].clamp(0.35, 0.9);
    cabinet.height = (size[2] + 0.8).max(1.8);
    cabinet.level = 0;
    cabinet.elevation = 0.0;
    cabinet.counter = false;
    cabinet.toe_kick = false;
    cabinet.face = casework_face::place_appliance(&cabinet, 0, &item.id, size)
        .or_else(|_| {
            let row = FaceRow { kind: FaceKind::Appliance, height: Some(size[2]), across: 1, appliance: Some(item.id.clone()), ..Default::default() };
            Ok::<FaceLayout, String>(FaceLayout { rows: vec![row], ..FaceLayout::default() })
        })
        .ok();
    let id = model.push_cabinet(cabinet);
    let preview = scene_preview(&model, &|m| {
        m.object == id
            && (m.material == "cabinet-front"
                || m.material == "cabinet-appliance"
                || m.material.ends_with("-front")
                || m.material.ends_with("-appliance"))
    });
    if preview.meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(preview))
}

/// Preview the item when it is a casework catalog entry.
pub fn preview(_lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    if item.id.starts_with("cabinet:") {
        return cabinet_preview(item);
    }
    if item.id.starts_with("fixture:") {
        return fixture_preview(item);
    }
    if item.id.starts_with("frontstyle:") {
        return front_style_preview(item);
    }
    if item.id.starts_with("appliance:") {
        return appliance_preview(item);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_item(id: &str) -> ItemRecord {
        ItemRecord { id: id.to_string(), ..Default::default() }
    }

    #[test]
    fn unknown_cabinet_kind_returns_none() {
        let item = test_item("cabinet:unknown");
        let result = preview(&mut Library::default(), &item);
        assert!(result.is_ok(), "unknown cabinet kind should not error");
        assert!(result.unwrap().is_none(), "unknown cabinet kind should return None");
    }

    #[test]
    fn empty_id_returns_none() {
        let item = test_item("");
        let result = preview(&mut Library::default(), &item);
        assert!(result.is_ok(), "empty id should not error");
        assert!(result.unwrap().is_none(), "empty id should return None");
    }

    #[test]
    fn non_casework_item_returns_none() {
        let item = test_item("other:thing");
        let result = preview(&mut Library::default(), &item);
        assert!(result.is_ok(), "non-casework item should not error");
        assert!(result.unwrap().is_none(), "non-casework item should return None");
    }

    #[test]
    fn base_cabinet_has_preview() {
        let item = test_item("cabinet:base");
        let result = preview(&mut Library::default(), &item);
        assert!(result.is_ok(), "base cabinet should not error");
        assert!(result.unwrap().is_some(), "base cabinet should have a preview");
    }

    #[test]
    fn unknown_fixture_kind_returns_none() {
        let item = test_item("fixture:unknown");
        let result = preview(&mut Library::default(), &item);
        assert!(result.is_ok(), "unknown fixture kind should not error");
        assert!(result.unwrap().is_none(), "unknown fixture kind should return None");
    }

    #[test]
    fn unknown_front_style_returns_none() {
        let item = test_item("frontstyle:door-unknown");
        let result = preview(&mut Library::default(), &item);
        assert!(result.is_ok(), "unknown front style should not error");
        assert!(result.unwrap().is_none(), "unknown front style should return None");
    }

    #[test]
    fn front_style_door_slab_has_preview() {
        let item = test_item("frontstyle:door-slab");
        let result = preview(&mut Library::default(), &item);
        assert!(result.is_ok(), "door slab style should not error");
        assert!(result.unwrap().is_some(), "door slab style should have a preview");
    }

    #[test]
    fn appliance_has_preview() {
        let item = test_item("appliance:refrigerator");
        let result = preview(&mut Library::default(), &item);
        assert!(result.is_ok(), "appliance should not error");
        assert!(result.unwrap().is_some(), "appliance should have a preview");
    }
}
