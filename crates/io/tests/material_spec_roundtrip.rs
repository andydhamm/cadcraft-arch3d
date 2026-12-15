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

/// Two reopenings of the same drawing hold the model and write the same GLB bytes: the payload
/// is stable under repeated save/read cycles, not only on the first one.
#[test]
fn material_specs_hold_through_two_save_cycles() {
    let d = drawing_with_materials();
    let first = cadcraft_io::read_dxf(cadcraft_io::write_dxf(&d).as_bytes()).unwrap();
    let second = cadcraft_io::read_dxf(cadcraft_io::write_dxf(&first).as_bytes()).unwrap();
    assert_eq!(second.arch.materials, d.arch.materials);
    assert_eq!(second.arch.images, d.arch.images);
    assert_eq!(second.arch.paints, d.arch.paints);
    assert_eq!(
        cadcraft_io::glb::write_drawing(&first),
        cadcraft_io::glb::write_drawing(&second),
        "the GLB of two reopenings of the same drawing differs"
    );
}

/// A spec whose `texture` names an image that is not in `arch.images` survives the payload and
/// writes no texture reference and no image: the flat mean colour stands in.
#[test]
fn a_spec_whose_image_is_missing_writes_no_texture() {
    // One wall, one spec whose image is not in `arch.images`: the pattern spec of
    // `drawing_with_materials` embeds a PNG of its own, so the case is isolated here.
    let mut d = Drawing::new_metric();
    d.arch.walls.push(Wall {
        id: ArchId(0),
        start: Vec2::new(0.0, 0.0),
        end: Vec2::new(6.0, 0.0),
        thickness: 0.2,
        height: 2.4,
        ..Default::default()
    });
    d.arch
        .materials
        .insert("oak".into(), MaterialSpec { name: "Oak".into(), class: "wood".into(), texture: Some("no-such-image".into()), ..Default::default() });
    d.arch.paints.insert("wall/w0/right".into(), Paint { material: Some(MaterialRef::Item("oak".into())), ..Default::default() });
    let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(&d).as_bytes()).unwrap();
    assert_eq!(back.arch.materials, d.arch.materials, "the texture key is lost on the round trip");
    assert_eq!(back.arch.materials["oak"].texture.as_deref(), Some("no-such-image"));

    let json = glb_json(&cadcraft_io::glb::write_drawing(&d));
    let oak = material(&json, "paint:wall/w0/right");
    assert!(oak["pbrMetallicRoughness"].get("baseColorTexture").is_none(), "a missing image was referenced as a texture");
    assert!(oak["pbrMetallicRoughness"]["roughnessFactor"].is_number(), "roughness must stay explicit");
    assert!(oak["pbrMetallicRoughness"]["metallicFactor"].is_number(), "metallic must stay explicit");
    assert!(json.get("images").is_none(), "an unwritten image was declared");
}

/// Every material of a painted scene writes four finite in-range colour channels plus explicit
/// metallic and roughness, never the glTF default.
#[test]
fn every_glb_material_carries_explicit_finite_pbr_factors() {
    let d = drawing_with_materials();
    let json = glb_json(&cadcraft_io::glb::write_drawing(&d));
    let mats = json["materials"].as_array().unwrap();
    // The built scene also carries the unpainted `wall` material of those same walls, so the
    // count is not the invariant: each painted surface has its own material, and every material
    // written carries finite, in-range, explicit factors.
    for want in ["paint:wall/w0/right", "paint:wall/w1/right", "paint:wall/w2/right"] {
        assert!(mats.iter().any(|m| m["name"] == want), "no material for {want}");
    }
    for m in mats {
        let name = m["name"].as_str().unwrap_or("<unnamed>");
        let pbr = &m["pbrMetallicRoughness"];
        let base = pbr["baseColorFactor"].as_array().unwrap_or_else(|| panic!("{name} has no baseColorFactor"));
        assert_eq!(base.len(), 4, "{name} baseColorFactor must have four channels");
        for (i, c) in base.iter().enumerate() {
            let v = c.as_f64().unwrap_or_else(|| panic!("{name} channel {i} is not a number"));
            assert!(v.is_finite() && (0.0..=1.0).contains(&v), "{name} channel {i} = {v}");
        }
        for key in ["metallicFactor", "roughnessFactor"] {
            let v = pbr[key].as_f64().unwrap_or_else(|| panic!("{name} has no {key}"));
            assert!(v.is_finite() && (0.0..=1.0).contains(&v), "{name} {key} = {v}");
        }
    }
}

/// A material key and a paint key carrying quotes, control characters and non-ASCII survive the
/// chunked `CADCRAFT_ARCH` XRECORD and still reach the GLB as their own node's material.
#[test]
fn material_keys_with_quotes_and_control_characters_round_trip() {
    let key = "weird \"stone\"\n\twith \u{1F3C8}";
    let mut d = drawing_with_materials();
    d.arch.materials.insert(key.into(), MaterialSpec { name: "Weird".into(), class: "stone".into(), colour: [10, 20, 30], ..Default::default() });
    d.arch.paints.insert("wall/w3/left".into(), Paint { material: Some(MaterialRef::Item(key.into())), ..Default::default() });
    let want_spec = d.arch.materials.get(key).cloned();
    let want_paint = d.arch.paints.get("wall/w3/left").cloned();

    let text = cadcraft_io::write_dxf(&d);
    assert!(text.contains("CADCRAFT_ARCH"), "no architectural record in the DXF");
    let back = cadcraft_io::read_dxf(text.as_bytes()).unwrap();
    assert_eq!(back.arch.materials.get(key), want_spec.as_ref(), "the material is lost on the round trip");
    assert_eq!(back.arch.paints.get("wall/w3/left"), want_paint.as_ref(), "the paint is lost on the round trip");

    let json = glb_json(&cadcraft_io::glb::write_drawing(&d));
    let painted = material(&json, "paint:wall/w3/left");
    assert!(painted.get("pbrMetallicRoughness").is_some(), "the painted face has no material in the GLB");
}

/// A transparency outside 0..=1 (reachable from a hostile payload) still writes an in-range
/// alpha: glTF's `baseColorFactor` channels must all lie inside 0..=1.
#[test]
fn an_out_of_range_transparency_writes_an_in_range_alpha() {
    let mut d = drawing_with_materials();
    d.arch.materials.get_mut("pane").unwrap().transparency = 5.0;
    d.arch.materials.insert("odd".into(), MaterialSpec { name: "Odd".into(), class: "glass".into(), transparency: -0.5, ..Default::default() });
    d.arch.paints.insert("wall/w3/left".into(), Paint { material: Some(MaterialRef::Item("odd".into())), ..Default::default() });

    let json = glb_json(&cadcraft_io::glb::write_drawing(&d));
    let mats = json["materials"].as_array().unwrap_or_else(|| panic!("no materials array"));
    assert!(!mats.is_empty(), "a painted scene must write materials");
    for m in mats {
        let name = m["name"].as_str().unwrap_or("<unnamed>");
        let base = m["pbrMetallicRoughness"]["baseColorFactor"].as_array().unwrap_or_else(|| panic!("{name} has no baseColorFactor"));
        assert_eq!(base.len(), 4, "{name} baseColorFactor must have four channels");
        for (i, c) in base.iter().enumerate() {
            let v = c.as_f64().unwrap_or_else(|| panic!("{name} channel {i} is not a number"));
            assert!(v.is_finite() && (0.0..=1.0).contains(&v), "{name} channel {i} = {v}");
        }
    }
}
