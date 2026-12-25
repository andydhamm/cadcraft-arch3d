//! A scanned material's images through glTF: what the GLB writer writes, our reader gives back.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{MaterialDef, Mesh, Scene3d};
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::{ImageFile, ImageRgba};
use serde_json::Value;

/// A picture of one colour, `n` pixels a side; its last pixel is transparent when `hole`.
fn picture(n: u32, c: [u8; 3], hole: bool) -> ImageFile {
    let mut rgba: Vec<u8> = (0..n * n).flat_map(|_| [c[0], c[1], c[2], 255]).collect();
    if hole {
        rgba.iter_mut().rev().take(4 * n as usize).for_each(|v| *v = 0);
    }
    ImageFile::of(&ImageRgba::new(n, n, rgba)).unwrap()
}

fn scene(def: MaterialDef, files: &[(&str, ImageFile)]) -> Scene3d {
    let mut m = Mesh::new("scan", ArchId(1));
    m.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]];
    m.normals = vec![[0.0, -1.0, 0.0]; 3];
    m.uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
    m.indices = vec![0, 1, 2];
    let mut s = Scene3d { meshes: vec![m], ..Default::default() };
    s.materials.insert("scan".into(), def);
    s.image_files.extend(files.iter().map(|(k, f)| ((*k).to_string(), f.clone())));
    s
}

fn json(glb: &[u8]) -> Value {
    let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&glb[20..20 + len]).unwrap()
}

fn def() -> MaterialDef {
    MaterialDef {
        texture: Some("item:x".into()),
        normal_texture: Some("x:normal".into()),
        normal_up: true,
        roughness_texture: Some("x:roughness".into()),
        metallic_texture: Some("x:metalness".into()),
        occlusion_texture: Some("x:occlusion".into()),
        cutout: true,
        metallic: 1.0,
        roughness: 1.0,
        ..Default::default()
    }
}

fn files() -> Vec<(&'static str, ImageFile)> {
    vec![
        ("item:x", picture(512, [200, 100, 50], true)),
        ("x:normal", picture(64, [128, 200, 230], false)),
        ("x:roughness", picture(32, [80; 3], false)),
        ("x:metalness", picture(64, [220; 3], false)),
        ("x:occlusion", picture(16, [150; 3], false)),
    ]
}

#[test]
fn every_map_is_written_and_read_back() {
    let glb = cadcraft_io::glb::write(&scene(def(), &files()));
    let j = json(&glb);
    let mat = &j["materials"][0];
    assert_eq!(mat["alphaMode"], "MASK");
    for path in ["/pbrMetallicRoughness/baseColorTexture", "/pbrMetallicRoughness/metallicRoughnessTexture", "/normalTexture", "/occlusionTexture"] {
        assert!(mat.pointer(path).is_some(), "{path} in {mat}");
    }
    let symbol = cadcraft_io::gltf_read::read_glb(&glb).unwrap();
    let images = symbol.parts[0].images;
    let file = |i: Option<u32>| symbol.image_files[i.unwrap() as usize].clone();
    // The colour in full (the small copy beside it is 256 pixels), with its hole.
    assert_eq!((file(images.colour).size, file(images.colour).holes, images.holes), ([512, 512], true, true));
    assert_eq!(symbol.textures[0].width, 256);
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3);
    assert!(near(file(images.normal).mean, [128, 200, 230]), "a map with its green up is written as it is");
    // Roughness in green, metalness in blue of one image as large as the larger.
    let surface = file(images.surface);
    assert!(surface.size == [64, 64] && surface.mean[1].abs_diff(80) <= 3 && surface.mean[2].abs_diff(220) <= 3, "{:?}", surface.mean);
    assert!(near(file(images.occlusion).mean, [150; 3]));
}

#[test]
fn a_normal_map_with_its_green_down_is_turned() {
    let glb = cadcraft_io::glb::write(&scene(MaterialDef { normal_up: false, ..def() }, &files()));
    let symbol = cadcraft_io::gltf_read::read_glb(&glb).unwrap();
    let normal = &symbol.image_files[symbol.parts[0].images.normal.unwrap() as usize];
    assert!(normal.mean[1].abs_diff(255 - 200) <= 3 && normal.mean[0].abs_diff(128) <= 3, "{:?}", normal.mean);
}

#[test]
fn a_furnishing_shows_the_images_of_its_file() {
    use cadcraft_doc::arch::{ArchModel, Furnishing};
    let symbol = cadcraft_io::gltf_read::read_glb(&cadcraft_io::glb::write(&scene(def(), &files()))).unwrap();
    let mut model = ArchModel::default();
    let key = symbol.key.clone();
    model.symbols.insert(key.clone(), symbol);
    model.push_furnishing(Furnishing { symbol: key.clone(), size: [1.0; 3], ..Default::default() });
    let scene = Scene3d::build(&model);
    let shown = &scene.materials[&format!("sym:{key}:0")];
    assert!(shown.cutout && shown.normal_up && shown.tile == [1.0, 1.0]);
    for k in [&shown.texture, &shown.normal_texture, &shown.roughness_texture, &shown.metallic_texture, &shown.occlusion_texture] {
        assert!(scene.image(k.as_deref().unwrap()).is_some(), "{k:?}");
    }
    assert_eq!(scene.image_size(shown.texture.as_deref().unwrap()), Some([512, 512]));
}

#[test]
fn the_obj_material_has_the_mean_of_every_map() {
    let mtl = cadcraft_io::obj::write_mtl(&scene(def(), &files()));
    let value = |key: &str| mtl.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().parse::<f32>().ok()).unwrap();
    assert!((value("Pr ") - 80.0 / 255.0).abs() < 0.02 && (value("Pm ") - 220.0 / 255.0).abs() < 0.02, "{mtl}");
}
