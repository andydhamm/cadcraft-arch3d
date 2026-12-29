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
    m.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]].into();
    m.normals = vec![[0.0, -1.0, 0.0]; 3].into();
    m.uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]].into();
    m.indices = vec![0, 1, 2].into();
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
    // The colour in full, with its hole; no small copy beside it.
    assert_eq!((file(images.colour).size, file(images.colour).holes, images.holes), ([512, 512], true, true));
    assert!(symbol.textures.is_empty() && symbol.parts[0].texture.is_none());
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

/// `glb` with its JSON changed by `edit`.
fn edited(glb: &[u8], edit: impl Fn(&mut Value)) -> Vec<u8> {
    let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let mut j = json(glb);
    edit(&mut j);
    let mut text = serde_json::to_vec(&j).unwrap();
    text.resize(text.len().next_multiple_of(4), b' ');
    let rest = &glb[20 + len..];
    let mut out = glb[..8].to_vec();
    out.extend(((20 + text.len() + rest.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(&glb[16..20]);
    out.extend(&text);
    out.extend(rest);
    out
}

/// A picture whose left half has alpha `a` and the rest 255.
fn sheer(a: u8) -> ImageFile {
    let rgba = (0..64 * 64u32).flat_map(|i| [90, 120, 150, if i % 64 < 32 { a } else { 255 }]).collect();
    ImageFile::of(&ImageRgba::new(64, 64, rgba)).unwrap()
}

#[test]
fn only_a_mask_cuts_and_at_its_own_cutoff() {
    use cadcraft_doc::arch::{ArchModel, Furnishing};
    let read = |a: u8, mode: &str, cutoff: Option<f64>| {
        let files = [("item:x", picture(64, [90; 3], true)), ("item:y", sheer(a))];
        let glb = cadcraft_io::glb::write(&scene(MaterialDef { texture: Some("item:y".into()), cutout: true, ..Default::default() }, &files));
        let glb = edited(&glb, |j| {
            j["materials"][0]["alphaMode"] = mode.into();
            if let Some(c) = cutoff {
                j["materials"][0]["alphaCutoff"] = c.into();
            }
        });
        let symbol = cadcraft_io::gltf_read::read_glb(&glb).unwrap();
        let mut model = ArchModel::default();
        let key = symbol.key.clone();
        model.symbols.insert(key.clone(), symbol);
        model.push_furnishing(Furnishing { symbol: key.clone(), size: [1.0; 3], ..Default::default() });
        let scene = Scene3d::build(&model);
        let def = scene.materials[&format!("sym:{key}:0")].clone();
        let alpha = def.texture.as_deref().and_then(|k| scene.image(k)).map(|i| [i.rgba[3], i.rgba[4 * 40 + 3]]);
        (def.cutout, alpha)
    };
    // A sheer at 40 % is not cut away and keeps its alpha.
    assert_eq!(read(102, "BLEND", None), (false, Some([102, 255])));
    // A mask cuts what is under its own cutoff: half unless the file says so. Cut texels are under half alpha.
    let cut = |a, c| {
        let (cutout, alpha) = read(a, "MASK", c);
        cutout && alpha.is_some_and(|[left, right]| left < 128 && right >= 128)
    };
    assert!(cut(102, None) && !cut(204, None));
    assert!(!cut(102, Some(0.2)) && cut(204, Some(0.9)));
    assert!(!read(102, "OPAQUE", None).0);
}

/// Ten furnishings with 18 MB of pictures each, and pictures nothing shows.
#[test]
fn a_house_full_of_scanned_props_reopens() {
    use cadcraft_doc::arch::{ArchModel, Furnishing, MaterialRef, Paint, SymbolMesh, SymbolPart, Wall};
    use cadcraft_geom::Vec2;
    let mut seed = 7u32;
    let noise: Vec<u8> = (0..1536 * 1536 * 4)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if i % 4 == 3 { 255 } else { (seed >> 24) as u8 }
        })
        .collect();
    let heavy = ImageFile::of(&ImageRgba::new(1536, 1536, noise)).unwrap();
    let copies = (18 << 20) / heavy.bytes().len() + 1;
    let mut d = cadcraft_doc::Drawing::blank_metric();
    let mut m = ArchModel::default();
    for (id, x) in [(0, 0.0), (1, 5.0)] {
        m.walls.push(Wall { id: ArchId(id), start: Vec2::new(x, 0.0), end: Vec2::new(x, 4.0), thickness: 0.2, height: 2.4, ..Default::default() });
    }
    for i in 0..10u32 {
        let key = format!("prop{i}");
        let part = SymbolPart { positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], indices: vec![0, 1, 2], ..Default::default() };
        m.symbols
            .insert(key.clone(), SymbolMesh { key: key.clone(), parts: vec![part], image_files: vec![heavy.clone(); copies], ..Default::default() });
        for _ in 0..3 {
            m.push_furnishing(Furnishing { symbol: key.clone(), size: [1.0; 3], ..Default::default() });
        }
    }
    m.image_files.insert("unused".into(), sheer(9));
    m.image_files.insert("unused:normal".into(), sheer(9));
    m.image_files.insert("shown".into(), sheer(200));
    m.paints.insert("wall/w0/left".into(), Paint { material: Some(MaterialRef::Item("shown".into())), ..Default::default() });
    m.image_files.insert("shelf".into(), sheer(100));
    m.push_opening(cadcraft_doc::arch::Opening { material: Some("item:shelf".into()), host: ArchId(0), ..Default::default() });
    d.arch = m;
    let bytes = cadcraft_io::write(&d, "house.dxf").unwrap();
    let back = cadcraft_io::read(&bytes, "house.dxf").unwrap();
    assert_eq!((back.arch.walls.len(), back.arch.furnishings.len()), (2, 30), "{} MiB: {:?}", bytes.len() >> 20, back.read_notes);
    // Every prop keeps every picture, some smaller; what is painted stays as it was and the rest is gone.
    for s in back.arch.symbols.values() {
        assert!(s.image_files.len() == copies && s.image_files.iter().all(|f| f.is_valid() && f.size[0] >= 256));
    }
    assert!(back.arch.image_bytes() <= cadcraft_doc::arch::MAX_IMAGE_FILES_BYTES);
    let (_, notes) = cadcraft_io::write_framed_noted(&d, "house.dxf", None).unwrap();
    assert!(notes.iter().any(|n| n.contains("smaller")), "{notes:?}");
    let kept: Vec<&str> = back.arch.image_files.keys().map(String::as_str).collect();
    assert_eq!(kept, ["shelf", "shown"]);
    assert_eq!(
        back.arch.image_files,
        d.arch.image_files.iter().filter(|(k, _)| kept.contains(&k.as_str())).map(|(k, f)| (k.clone(), f.clone())).collect()
    );
}

/// The exported file shows a painted wall's picture as the views do: in glTF, v runs down.
#[test]
fn a_painted_wall_exports_its_picture_the_right_way_round() {
    use cadcraft_doc::arch::{ArchModel, MaterialRef, Paint, Wall};
    let mut m = ArchModel::default();
    m.images.insert("m".into(), ImageRgba::new(2, 2, vec![200; 16]));
    let end = cadcraft_geom::Vec2::new(4.0, 0.0);
    m.walls.push(Wall { id: ArchId(0), end, thickness: 0.2, height: 2.0, ..Default::default() });
    for side in ["left", "right"] {
        m.paints.insert(format!("wall/w0/{side}"), Paint { material: Some(MaterialRef::Item("m".into())), ..Default::default() });
    }
    let symbol = cadcraft_io::gltf_read::read_glb(&cadcraft_io::glb::write(&Scene3d::build(&m))).unwrap();
    let mut seen = 0;
    for part in symbol.parts.iter().filter(|p| p.texture.is_some() || p.images.colour.is_some()) {
        for t in part.indices.chunks_exact(3) {
            let [p, q, r] = [0, 1, 2].map(|k| part.positions[t[k] as usize]);
            let [a, b, c] = [0, 1, 2].map(|k| part.uvs[t[k] as usize]);
            let (e1, e2) = ([q[0] - p[0], q[1] - p[1], q[2] - p[2]], [r[0] - p[0], r[1] - p[1], r[2] - p[2]]);
            let (d1, d2) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
            let det = d1[0] * d2[1] - d2[0] * d1[1];
            let down = (e2[2] * d1[0] - e1[2] * d2[0]) / det;
            assert!(det < 0.0 && down < -0.9, "det {det}, v goes {down} up");
            seen += 1;
        }
    }
    assert!(seen >= 4, "{seen} triangles");
}

/// A square site with a sidewalk, both painted with a picture.
fn painted_site() -> cadcraft_doc::ArchModel {
    use cadcraft_doc::arch::{MaterialRef, MaterialSpec, ModifierKind, Paint, PathKind, Terrain, TerrainModifier};
    let ring = |x: f64, w: f64| [[x, 0.0], [x + w, 0.0], [x + w, 10.0], [x, 10.0]].map(|p| cadcraft_geom::Vec2::new(p[0], p[1])).to_vec();
    let mut m = cadcraft_doc::ArchModel::default();
    m.images.insert("m".into(), ImageRgba::new(2, 2, [90u8, 140, 60, 255].repeat(4)));
    m.materials.insert("m".into(), MaterialSpec { texture: Some("m".into()), size: [2.0, 2.0], ..Default::default() });
    let kind = ModifierKind::Path { kind: PathKind::Sidewalk, polygon: ring(4.0, 2.0), thickness: 0.1, material: "concrete".into() };
    m.terrain = Some(Terrain { boundary: ring(0.0, 10.0), modifiers: vec![TerrainModifier { id: 2, kind }], ..Default::default() });
    for key in ["terrain/t0", "terrain/tm2"] {
        m.paints.insert(key.into(), Paint { material: Some(MaterialRef::Item("m".into())), ..Default::default() });
    }
    m
}

#[test]
fn painted_ground_goes_out_with_its_picture() {
    let scene = Scene3d::build(&painted_site());
    let j = json(&cadcraft_io::glb::write(&scene));
    for name in ["terrain", "path-tm2"] {
        let node = j["nodes"].as_array().unwrap().iter().find(|n| n["name"] == name).unwrap_or_else(|| panic!("{name}"));
        let mesh = &j["meshes"][node["mesh"].as_u64().unwrap() as usize]["primitives"][0];
        assert!(mesh["attributes"]["TEXCOORD_0"].is_u64(), "{name} has UVs");
        let material = &j["materials"][mesh["material"].as_u64().unwrap() as usize];
        assert!(material["pbrMetallicRoughness"]["baseColorTexture"].is_object(), "{name}: {material}");
    }
}

#[test]
fn painted_ground_keeps_its_place_in_ifc() {
    let model = painted_site();
    let mut plain = model.clone();
    plain.paints.clear();
    let elements = |m: &cadcraft_doc::ArchModel| {
        let text = cadcraft_io::ifc::write_model(m, &Scene3d::build(m), &cadcraft_io::ifc::IfcOptions::from_env("x"));
        let of = |l: &&str| l.contains("IFCGEOGRAPHICELEMENT");
        let name = |l: &str| l.split('\'').nth(3).unwrap_or_default().to_string();
        text.lines().filter(of).map(name).collect::<Vec<_>>()
    };
    let names = elements(&model);
    assert_eq!(names, elements(&plain));
    assert!(names.contains(&"terrain".to_string()) && names.contains(&"sidewalk-tm2".to_string()), "{names:?}");
}
