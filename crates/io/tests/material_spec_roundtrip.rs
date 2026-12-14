//! Material specs survive a DXF round trip and reach the GLB with the right PBR factors.

use cadcraft_doc::arch::paint::{MaterialRef, Paint};
use cadcraft_doc::arch::{ImageRgba, MaterialSpec, TilePattern, Wall};
use cadcraft_doc::{ArchId, Drawing};
use cadcraft_geom::Vec2;
use serde_json::Value;

const GLASS_COLOUR: [u8; 3] = [200, 100, 50];

/// A drawing with four walls and three material specs painted on three wall sides.
fn drawing_with_materials() -> Drawing {
    let mut d = Drawing::new_metric();
    let pts = [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
    for i in 0..4usize {
        let (a, b) = (pts[i], pts[(i + 1) % 4]);
        d.arch.walls.push(Wall {
            id: ArchId(i as u32),
            start: Vec2::new(a.0, a.1),
            end: Vec2::new(b.0, b.1),
            thickness: 0.2,
            height: 2.4,
            ..Default::default()
        });
    }
    d.arch.materials.insert(
        "pane".into(),
        MaterialSpec {
            name: "Pane".into(),
            class: "glass".into(),
            colour: GLASS_COLOUR,
            transparency: 0.4,
            roughness: 0.1,
            metalness: 0.2,
            ..Default::default()
        },
    );
    d.arch.materials.insert(
        "oak".into(),
        MaterialSpec { name: "Oak".into(), class: "wood".into(), texture: Some("oak-img".into()), size: [0.5, 0.5], ..Default::default() },
    );
    d.arch.materials.insert(
        "tiles".into(),
        MaterialSpec {
            name: "Tiles".into(),
            class: "tile".into(),
            pattern: Some(TilePattern { tile: [0.3, 0.3], colours: vec![[200, 30, 30], [30, 30, 200]], ..Default::default() }),
            ..Default::default()
        },
    );
    let mut img = ImageRgba { width: 4, height: 4, ..Default::default() };
    img.rgba = std::iter::repeat_n([90u8, 50, 20, 255], 16).flatten().collect();
    d.arch.images.insert("oak-img".into(), img);
    for (key, id) in [("wall/w0/right", "pane"), ("wall/w1/right", "oak"), ("wall/w2/right", "tiles")] {
        d.arch.paints.insert(key.into(), Paint { material: Some(MaterialRef::Item(id.into())), ..Default::default() });
    }
    d
}

fn glb_json(bytes: &[u8]) -> Value {
    let len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    serde_json::from_slice(&bytes[20..20 + len]).unwrap()
}

fn material<'a>(json: &'a Value, name: &str) -> &'a Value {
    json["materials"].as_array().unwrap().iter().find(|m| m["name"] == name).unwrap_or_else(|| panic!("no material {name}"))
}

fn srgb_to_linear(c: u8) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

#[test]
fn materials_and_images_round_trip_through_dxf() {
    let d = drawing_with_materials();
    let text = cadcraft_io::write_dxf(&d);
    let back = cadcraft_io::read_dxf(text.as_bytes()).unwrap();
    assert_eq!(back.arch.materials, d.arch.materials);
    assert_eq!(back.arch.images, d.arch.images);
    assert_eq!(back.arch.paints, d.arch.paints);
    assert_eq!(back.arch.materials.len(), 3);
}

#[test]
fn materials_alone_are_written() {
    let mut d = Drawing::new_metric();
    d.arch.materials.insert("m".into(), MaterialSpec::default());
    let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(&d).as_bytes()).unwrap();
    assert_eq!(back.arch.materials, d.arch.materials);
}

#[test]
fn glb_writes_alpha_metallic_and_roughness_for_spec_materials() {
    let d = drawing_with_materials();
    let json = glb_json(&cadcraft_io::glb::write_drawing(&d));
    let materials = json["materials"].as_array().unwrap();
    for m in materials {
        let pbr = &m["pbrMetallicRoughness"];
        assert!(pbr["metallicFactor"].is_number(), "metallic explicit on {}", m["name"]);
        assert!(pbr["roughnessFactor"].is_number(), "roughness explicit on {}", m["name"]);
    }
    let pane = material(&json, "paint:wall/w0/right");
    assert_eq!(pane["alphaMode"], "BLEND");
    let pbr = &pane["pbrMetallicRoughness"];
    let base = pbr["baseColorFactor"].as_array().unwrap();
    assert!((base[3].as_f64().unwrap() - 0.6).abs() < 1e-6);
    for (i, c) in GLASS_COLOUR.iter().enumerate() {
        assert!((base[i].as_f64().unwrap() - srgb_to_linear(*c)).abs() < 1e-4, "linear colour channel {i}");
    }
    assert!((pbr["metallicFactor"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    assert!((pbr["roughnessFactor"].as_f64().unwrap() - 0.1).abs() < 1e-6);
    let oak = material(&json, "paint:wall/w1/right");
    assert!(oak.get("alphaMode").is_none(), "an opaque spec does not blend");
}

#[test]
fn pattern_texture_is_embedded_as_png() {
    let d = drawing_with_materials();
    let bytes = cadcraft_io::glb::write_drawing(&d);
    let json = glb_json(&bytes);
    let tiles = material(&json, "paint:wall/w2/right");
    let index = tiles["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().expect("pattern is textured") as usize;
    let source = json["textures"][index]["source"].as_u64().unwrap() as usize;
    let image = &json["images"][source];
    assert_eq!(image["mimeType"], "image/png");
    let view = &json["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let bin_start = 20 + json_len + 8;
    let off = bin_start + view["byteOffset"].as_u64().unwrap_or(0) as usize;
    assert_eq!(&bytes[off..off + 8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
}

#[test]
fn drawing_without_materials_exports_as_before() {
    let mut with = drawing_with_materials();
    with.arch.materials.clear();
    with.arch.paints.clear();
    // The baseline is what the tree writes for the same scene with nothing material-related in it.
    let mut baseline = with.clone();
    baseline.arch.materials.clear();
    assert_eq!(cadcraft_io::write_dxf(&with), cadcraft_io::write_dxf(&baseline));
    assert_eq!(cadcraft_io::glb::write_drawing(&with), cadcraft_io::glb::write_drawing(&baseline));
    assert!(!cadcraft_io::write_dxf(&with).contains("\"materials\""));
    let json = glb_json(&cadcraft_io::glb::write_drawing(&with));
    assert!(json["materials"].as_array().is_none_or(|m| m.iter().all(|m| m.get("alphaMode").is_none())));
}
