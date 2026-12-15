//! Previews of electrical devices and cabinet hardware.

use std::collections::BTreeMap;

use cadcraft_arch::cabinet_hardware as hw;
use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch3d::{MaterialDef, Mesh};
use cadcraft_doc::arch::{ArchId, ElectricalDevice, ElectricalKind, PlateStyle, Port, WallSide};
use cadcraft_geom::Vec2;

use super::Preview;
use crate::library::Library;

fn device_source_id(item: &ItemRecord) -> Option<String> {
    if item.id.starts_with("device:") {
        return Some(item.id.clone());
    }
    item.of.as_deref().filter(|s| s.starts_with("device:")).map(str::to_string)
}

fn hardware_source_id(item: &ItemRecord) -> Option<String> {
    if item.id.starts_with("hardware:") {
        return Some(item.id.clone());
    }
    item.of.as_deref().filter(|s| s.starts_with("hardware:")).map(str::to_string)
}

fn material_key(kind: &str, index: usize) -> String {
    format!("preview:{kind}:{index}")
}

fn preview_device_meshes(item: &ItemRecord) -> Result<Option<Preview>, String> {
    let Some(source) = device_source_id(item) else {
        return Ok(None);
    };
    let kind = source.strip_prefix("device:").unwrap_or(&source);
    let kind = ElectricalKind::parse(kind).ok_or_else(|| format!("`{source}` is not a supported device kind"))?;
    let settings = item.device.clone().unwrap_or_default();
    let ports: Vec<Port> = settings.ports.iter().filter_map(|p| Port::parse(p)).collect();
    let device = ElectricalDevice {
        id: ArchId(0),
        kind,
        wall: ArchId(0),
        side: WallSide::Left,
        offset: 0.0,
        height: 0.3,
        counter: false,
        level: 0,
        style: if settings.style == "decorator" { PlateStyle::Decorator } else { PlateStyle::Toggle },
        gangs: settings.gangs.clamp(1, 4),
        ports,
    };
    let place = cadcraft_arch::electrical::DevicePlace { at: Vec2::ZERO, normal: Vec2::new(0.0, -1.0), z: 0.0, along: Vec2::new(1.0, 0.0) };
    let mut scene = cadcraft_arch3d::Scene3d::default();
    let mut model = cadcraft_doc::ArchModel::default();
    model.electrical.push(device.clone());
    cadcraft_arch3d::electrical::plate_materials(&model, &mut scene);
    let mut preview =
        Preview { meshes: cadcraft_arch3d::electrical::plate_meshes(&device, Some(&place)), materials: scene.materials, textures: scene.textures };
    if preview.meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(preview))
}

fn preview_hardware_meshes(lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    let Some(source) = hardware_source_id(item) else {
        return Ok(None);
    };
    let symbol = lib.symbol(&item.id).map_err(|e| format!("`{}` has no hardware mesh: {e}", item.id))?;

    let mut meshes = Vec::new();
    let mut materials = BTreeMap::new();
    for (part_index, part) in symbol.parts.iter().enumerate() {
        let key = material_key(&item.id, part_index);
        let colour = [part.base_color[0], part.base_color[1], part.base_color[2]];
        materials.insert(
            key.clone(),
            MaterialDef {
                base_color: [colour[0], colour[1], colour[2], 1.0],
                metallic: part.metallic,
                roughness: part.roughness,
                ..Default::default()
            },
        );
        let mut mesh = Mesh::new(&key, ArchId(0));
        mesh.positions = part.positions.clone();
        mesh.normals = part.normals.clone();
        mesh.uvs = part.uvs.clone();
        mesh.indices = part.indices.clone();
        mesh.level_elevation = f64::NAN;
        meshes.push(mesh);
    }
    if meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(Preview { meshes, materials, textures: BTreeMap::new() }))
}

/// No preview scene yet.
pub fn preview(lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    if device_source_id(item).is_some() {
        return preview_device_meshes(item);
    }
    if hardware_source_id(item).is_some() {
        return preview_hardware_meshes(lib, item);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_arch::library::{HardwareSettings, ItemKind};
    use serde_json::{Value, json};

    fn drawn(s: &mut Session, item: &str) -> Value {
        crate::cmd::arch::library_icon::run_library_icon(s, &json!({"item": item, "cache": false})).unwrap()
    }

    #[test]
    fn every_device_item_has_a_mesh_icon() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let ids: Vec<String> = s.library.items().iter().filter(|r| r.kind == ItemKind::Device).map(|r| r.id.clone()).collect();
        for id in ids {
            let r = drawn(&mut s, &id);
            assert_eq!(r["drawn"], "mesh", "{id}");
            let item = s.library.item(&id).cloned().unwrap();
            let preview = super::preview(&mut s.library, &item).unwrap().expect(&format!("preview for {id}"));
            assert!(!preview.meshes.is_empty(), "{id}");
        }
    }

    #[test]
    fn device_copy_icon_shows_its_style() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let base = "device:single-pole";
        let mut copy = s.library.item(base).unwrap().clone();
        copy.id = "user:decorator-device".to_string();
        copy.catalog = "user".to_string();
        copy.read_only = false;
        copy.of = Some(base.to_string());
        copy.device = Some(cadcraft_arch::library::settings::DeviceSettings { style: "decorator".into(), gangs: 2, ports: Vec::new() });
        s.library.add_user_item(copy);

        let base_png = drawn(&mut s, base)["png"].as_str().unwrap().to_string();
        let copy_png = drawn(&mut s, "user:decorator-device")["png"].as_str().unwrap().to_string();
        assert_eq!(drawn(&mut s, "user:decorator-device")["drawn"], "mesh");
        assert_ne!(base_png, copy_png, "device copy should show a decorator plate");
    }

    #[test]
    fn every_hardware_item_has_a_mesh_icon() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let ids: Vec<String> = s.library.items().iter().filter(|r| r.kind == ItemKind::Hardware).map(|r| r.id.clone()).collect();
        assert!(!ids.is_empty());
        for id in ids {
            let r = drawn(&mut s, &id);
            assert_eq!(r["drawn"], "mesh", "{id}");
            let item = s.library.item(&id).cloned().unwrap();
            let preview = super::preview(&mut s.library, &item).unwrap().expect(&format!("preview for {id}"));
            assert!(!preview.meshes.is_empty(), "{id}");
        }
    }

    #[test]
    fn hardware_copy_icon_shows_its_finish() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let base = "hardware:pull-bar-128";
        let mut copy = s.library.item(base).unwrap().clone();
        copy.id = "user:black-pull".to_string();
        copy.catalog = "user".to_string();
        copy.read_only = false;
        copy.of = Some(base.to_string());
        copy.hardware = Some(HardwareSettings { finish: "black".into(), size: Some([0.18, 0.03, 0.015]) });
        s.library.add_user_item(copy);

        let base_png = drawn(&mut s, base)["png"].as_str().unwrap().to_string();
        let copy_png = drawn(&mut s, "user:black-pull")["png"].as_str().unwrap().to_string();
        assert_eq!(drawn(&mut s, "user:black-pull")["drawn"], "mesh");
        assert_ne!(base_png, copy_png, "hardware copy should show a black finish");
    }
}
