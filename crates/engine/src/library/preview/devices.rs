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
        style: if settings.style == "decorator" { PlateStyle::Decorator } else { PlateStyle::Toggle },
        gangs: settings.gangs.clamp(1, 4),
        ports,
        ..Default::default()
    };
    let place = cadcraft_arch::electrical::DevicePlace { at: Vec2::ZERO, normal: Vec2::new(0.0, -1.0), ..Default::default() };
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

    /// A user copy of a device with the given gang count.
    fn device_copy(s: &Session, id: &str, gangs: u8) -> ItemRecord {
        let mut copy = s.library.item("device:single-pole").unwrap().clone();
        copy.id = id.to_string();
        copy.catalog = "user".to_string();
        copy.read_only = false;
        copy.of = Some("device:single-pole".to_string());
        copy.device = Some(cadcraft_arch::library::settings::DeviceSettings { gangs, ..Default::default() });
        copy
    }

    /// Whether every vertex of `mesh` is finite.
    fn finite(mesh: &Mesh) -> bool {
        mesh.positions.iter().all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite())
    }

    /// A number that changes with what a preview drew.
    fn picture_of(p: &Preview) -> f64 {
        p.meshes.iter().map(|m| m.positions.iter().map(|v| v[0] as f64 + v[1] as f64 + v[2] as f64).sum::<f64>()).sum()
    }

    #[test]
    fn preview_is_none_for_an_item_with_no_device_or_hardware_source() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let mut plain = s.library.item("device:single-pole").unwrap().clone();
        plain.id = "user:plain-thing".to_string();
        plain.catalog = "user".to_string();
        plain.read_only = false;
        plain.of = None;
        plain.device = None;
        plain.hardware = None;
        let got = super::preview(&mut s.library, &plain).unwrap();
        assert!(got.is_none(), "an item with no source is not a device or hardware icon");
    }

    #[test]
    fn device_preview_refuses_a_kind_it_cannot_read() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let mut bad = s.library.item("device:single-pole").unwrap().clone();
        bad.id = "device:not-a-device-kind".to_string();
        bad.of = None;
        let e = super::preview(&mut s.library, &bad).expect_err("an unsupported device kind is an error");
        assert!(e.contains("not-a-device-kind"), "{e}");
    }

    #[test]
    fn device_preview_bounds_its_gangs_and_stays_finite() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let zero = device_copy(&s, "user:zero-gangs", 0);
        let huge = device_copy(&s, "user:huge-gangs", 100);
        let one = device_copy(&s, "user:one-gang", 1);
        let built = |s: &mut Session, r: &ItemRecord| {
            let p = super::preview(&mut s.library, r).unwrap().unwrap_or_else(|| panic!("{} drew no plate", r.id));
            assert!(!p.meshes.is_empty(), "{}", r.id);
            assert!(p.meshes.iter().all(finite), "{}: a vertex is not finite", r.id);
            p
        };
        let (a, b, c) = (built(&mut s, &zero), built(&mut s, &huge), built(&mut s, &one));
        // 0 gangs is bounded up to one gang, so it draws the one-gang plate; 100 down to four.
        assert_ne!(picture_of(&a), picture_of(&b), "0 gangs (one plate) must not draw the four-gang plate");
        assert_ne!(picture_of(&b), picture_of(&c), "100 gangs (four plates) must not draw the one-gang plate");
        assert_ne!(picture_of(&a), picture_of(&b), "the bounded gang count must reach the picture");
    }

    #[test]
    fn hardware_preview_reports_a_source_it_cannot_find() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let mut item = s.library.item("hardware:pull-bar-128").unwrap().clone();
        item.id = "hardware:no-such-part".to_string();
        item.of = None;
        let e = super::preview(&mut s.library, &item).expect_err("an unknown hardware source is an error");
        assert!(e.contains("hardware:no-such-part"), "{e}");
    }

    #[test]
    fn hardware_meshes_stay_inside_their_own_vertices() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let ids: Vec<String> = s.library.items().iter().filter(|r| r.kind == ItemKind::Hardware).map(|r| r.id.clone()).collect();
        assert!(!ids.is_empty(), "the built-in set should hold hardware");
        for id in ids {
            let item = s.library.item(&id).unwrap().clone();
            let p = super::preview(&mut s.library, &item).unwrap().unwrap_or_else(|| panic!("{id} drew no mesh"));
            assert!(!p.meshes.is_empty(), "{id}");
            assert!(p.meshes.iter().all(finite), "{id}: a vertex is not finite");
            for m in &p.meshes {
                assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()), "{id}: {} indexes past its vertices", m.material);
                assert!(!m.positions.is_empty(), "{id}: {} is empty", m.material);
            }
        }
    }

    #[test]
    fn device_icons_hold_at_least_eight_different_pictures() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let ids: Vec<String> = s.library.items().iter().filter(|r| r.kind == ItemKind::Device).map(|r| r.id.clone()).collect();
        assert!(ids.len() >= 8, "expected at least eight device items, got {ids:?}");
        let mut pictures: Vec<String> = Vec::new();
        for id in &ids {
            assert_eq!(drawn(&mut s, id)["drawn"], "mesh", "{id}");
            let png = drawn(&mut s, id)["png"].as_str().unwrap().to_string();
            if !pictures.contains(&png) {
                pictures.push(png);
            }
        }
        assert!(pictures.len() >= 8, "the device icons hold {} distinct pictures: {ids:?}", pictures.len());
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
        copy.device = Some(cadcraft_arch::library::settings::DeviceSettings { style: "decorator".into(), gangs: 2, ..Default::default() });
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

    /// The same device record must draw the same picture every time: an icon that moved between
    /// two calls would make the library grid unreliable.
    #[test]
    fn device_preview_is_the_same_picture_every_time() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let item = s.library.item("device:single-pole").unwrap().clone();
        let a = super::preview(&mut s.library, &item).unwrap().expect("a device draws a plate");
        let b = super::preview(&mut s.library, &item).unwrap().expect("a device draws a plate");
        assert_eq!(a.meshes.len(), b.meshes.len(), "the mesh count changed between two calls");
        assert_eq!(picture_of(&a), picture_of(&b), "the same item must draw the same picture twice");
    }

    /// A user copy with a gang count inside the bounds draws a finite, non-empty plate.
    #[test]
    fn device_copy_with_three_gangs_draws_a_finite_plate() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let copy = device_copy(&s, "user:three-gangs", 3);
        let p = super::preview(&mut s.library, &copy).unwrap().unwrap_or_else(|| panic!("{} drew no plate", copy.id));
        assert!(!p.meshes.is_empty(), "{}", copy.id);
        assert!(p.meshes.iter().all(finite), "{}: a vertex is not finite", copy.id);
        let again = device_copy(&s, "user:three-gangs", 3);
        let q = super::preview(&mut s.library, &again).unwrap().expect("a copy draws a plate");
        assert_eq!(picture_of(&p), picture_of(&q), "the same copy must draw the same picture");
    }

    /// Every mesh a hardware preview draws carries one opaque, finite material of its own.
    #[test]
    fn hardware_preview_materials_are_one_per_part() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let ids: Vec<String> = s.library.items().iter().filter(|r| r.kind == ItemKind::Hardware).map(|r| r.id.clone()).collect();
        assert!(!ids.is_empty(), "the built-in set should hold hardware");
        for id in ids {
            let item = s.library.item(&id).unwrap().clone();
            let p = super::preview(&mut s.library, &item).unwrap().unwrap_or_else(|| panic!("{id} drew no mesh"));
            assert_eq!(p.materials.len(), p.meshes.len(), "{id}: a part has no material of its own");
            for (key, mat) in &p.materials {
                assert!(key.starts_with("preview:"), "{id}: {key} is not a preview material");
                assert_eq!(mat.base_color[3], 1.0, "{id}: {key} is not opaque");
                assert!(mat.base_color.iter().all(|c| c.is_finite()), "{id}: {key} is not finite");
            }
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
        copy.hardware = Some(HardwareSettings { finish: "black".into(), size: Some([0.18, 0.03, 0.015]), ..Default::default() });
        s.library.add_user_item(copy);

        let base_png = drawn(&mut s, base)["png"].as_str().unwrap().to_string();
        let copy_png = drawn(&mut s, "user:black-pull")["png"].as_str().unwrap().to_string();
        assert_eq!(drawn(&mut s, "user:black-pull")["drawn"], "mesh");
        assert_ne!(base_png, copy_png, "hardware copy should show a black finish");
    }
}
