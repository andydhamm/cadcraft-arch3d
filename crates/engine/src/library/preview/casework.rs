//! Previews of cabinets, fixtures, front styles and face appliances.

use cadcraft_arch::{
    casework::{cabinet_defaults, fixture_defaults},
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
    let Some((part, style_name)) = rest.split_once('-') else {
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
    cabinet.level = 0;
    cabinet.elevation = 0.0;
    cabinet.counter = false;
    cabinet.fronts = if part == "door" { cadcraft_doc::arch::Fronts::Doors } else { cadcraft_doc::arch::Fronts::Drawers };
    cabinet.doors = if part == "door" { 1 } else { 0 };
    cabinet.drawers = if part == "drawer" { 1 } else { 0 };
    match part {
        "door" => cabinet.door_style = style,
        "drawer" => cabinet.drawer_style = style,
        _ => return Ok(None),
    }
    let id = model.push_cabinet(cabinet);
    let preview = scene_preview(&model, &|m| m.object == id && m.material == "cabinet-front");
    if preview.meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(preview))
}

fn appliance_preview(item: &ItemRecord) -> Result<Option<Preview>, String> {
    let mut model = base_model();
    let size = item.size.unwrap_or([0.762, 0.6, 0.737]);
    let face = FaceLayout {
        rows: vec![FaceRow { kind: FaceKind::Appliance, height: Some(size[2]), across: 1, appliance: Some(item.id.clone()), ..FaceRow::default() }],
    };
    let mut cabinet = cabinet_defaults(CabinetKind::Tall);
    cabinet.id = ArchId(0);
    cabinet.position = Vec2::ZERO;
    cabinet.rotation = 0.0;
    cabinet.width = size[0].clamp(0.45, 1.5);
    cabinet.depth = size[1].clamp(0.2, 0.9);
    cabinet.height = (size[2] + 0.7).max(0.9);
    cabinet.level = 0;
    cabinet.elevation = 0.0;
    cabinet.face = Some(face);
    let id = model.push_cabinet(cabinet);
    let preview = scene_preview(&model, &|m| m.object == id && (m.material == "cabinet-front" || m.material == "cabinet-appliance"));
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
