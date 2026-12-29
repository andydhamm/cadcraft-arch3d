//! Wavefront OBJ + MTL writer for CADCraft arch3d scenes.
//!
//! Objects carry the same names as the GLB's nodes ([`crate::glb::node_names`]) and vertices are in
//! glTF's Y-up axes, `(x, y, z)` -> `(x, z, -y)`, as the GLB root rotation shows them. Meshes
//! without vertices or triangles are left out of both files.

use std::collections::BTreeMap;
use std::fmt::Write;

use cadcraft_arch3d::{MaterialDef, Mesh, Scene3d, texture};

use crate::glb;

/// A number with six decimals, trailing zeros trimmed (`-0` and non-finite values become `0`).
fn num(v: f32) -> String {
    let mut s = if v.is_finite() { format!("{v:.6}") } else { "0.000000".to_string() };
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    if s == "-0" { "0".to_string() } else { s }
}

/// The meshes both files write, with their object names.
fn written(scene: &Scene3d) -> Vec<(String, &Mesh)> {
    let names = glb::node_names(scene);
    scene.meshes.iter().filter(|m| !m.positions.is_empty()).zip(names).filter(|(m, _)| m.indices.len() >= 3).map(|(m, n)| (n, m)).collect()
}

/// The OBJ text for `scene`, referencing the material library `mtl_name`. Each mesh is its own
/// `o` group, except that every mesh of one furnishing (`furnishing-f<n>`) or of one cabinet's pulls
/// (`cabinet-cb<n>-pull`), the objects the GLB writes as one node of several primitives, is one
/// group at its first mesh's place, with a `usemtl` per part.
pub fn write_obj(scene: &Scene3d, mtl_name: &str) -> String {
    let mut out = String::from("# CADCraft arch3d\n");
    if crate::shows_a_frame(scene) {
        let _ = writeln!(out, "# {}", cadcraft_arch::plan::framing::NOTICE);
    }
    let _ = writeln!(out, "mtllib {mtl_name}");
    let mut base: usize = 0;
    for (name, meshes) in groups(written(scene)) {
        let _ = writeln!(out, "o {name}");
        for m in meshes {
            write_mesh(&mut out, m, base);
            base = base.saturating_add(m.positions.len());
        }
    }
    out
}

/// Whether the meshes named `name` are one object node of several primitives in the GLB.
fn one_node(name: &str) -> bool {
    name.starts_with("furnishing-") || (name.starts_with("cabinet-") && name.ends_with("-pull"))
}

/// The written meshes as OBJ groups, in scene order: one per mesh, or one per [`one_node`] name
/// holding all its meshes.
fn groups(written: Vec<(String, &Mesh)>) -> Vec<(String, Vec<&Mesh>)> {
    let mut out: Vec<(String, Vec<&Mesh>)> = Vec::new();
    let mut slot: BTreeMap<String, usize> = BTreeMap::new();
    for (name, m) in written {
        if one_node(&name) || glb::shares_a_node(&m.material) {
            if let Some(group) = slot.get(&name).and_then(|&i| out.get_mut(i)) {
                group.1.push(m);
                continue;
            }
            slot.insert(name.clone(), out.len());
        }
        out.push((name, vec![m]));
    }
    out
}

/// One mesh's `usemtl`, vertices, normals and faces; its vertices are numbered after `base`.
fn write_mesh(out: &mut String, m: &Mesh, base: usize) {
    let _ = writeln!(out, "usemtl {}", m.material);
    for p in &m.positions {
        let _ = writeln!(out, "v {} {} {}", num(p[0]), num(p[2]), num(-p[1]));
    }
    for n in m.positions.iter().enumerate().map(|(i, _)| m.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0])) {
        let _ = writeln!(out, "vn {} {} {}", num(n[0]), num(n[2]), num(-n[1]));
    }
    for t in m.indices.chunks_exact(3) {
        let ix: Vec<usize> =
            t.iter().map(|&i| (i as usize).min(m.positions.len().saturating_sub(1)).saturating_add(base).saturating_add(1)).collect();
        if let [a, b, c] = ix[..] {
            let _ = writeln!(out, "f {a}//{a} {b}//{b} {c}//{c}");
        }
    }
}

/// The MTL text for `scene`: one material per distinct mesh material, in first-use order. A
/// material defined in `scene.materials` (phase 14: symbol parts, paints) shows its base colour as
/// sRGB, or, when textured, its texture's mean colour times its tint; a finish its texture's mean
/// colour; anything else its phase-12 colour. No texture maps (a file of its own holds each image);
/// a scanned material's mean roughness and metalness are its `Pr` and `Pm`.
pub fn write_mtl(scene: &Scene3d) -> String {
    let mut out = String::from("# CADCraft arch3d\n");
    let mut seen: Vec<&str> = Vec::new();
    for (_, m) in written(scene) {
        if seen.contains(&m.material.as_str()) {
            continue;
        }
        seen.push(m.material.as_str());
        let c = match (scene.materials.get(&m.material), glb::finish_of(&m.material)) {
            (Some(def), _) => defined_rgba(scene, def),
            (None, Some(f)) => {
                let [r, g, b] = texture::mean_srgb(&texture::texture(f));
                [f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0, 1.0]
            }
            (None, None) => glb::material_rgba(&m.material),
        };
        let _ = writeln!(out, "newmtl {}", m.material);
        let _ = writeln!(out, "Kd {} {} {}", num(c[0] as f32), num(c[1] as f32), num(c[2] as f32));
        let _ = writeln!(out, "d {}", num(c[3] as f32));
        let _ = writeln!(out, "illum 2");
        if let Some([roughness, metalness]) = scene.materials.get(&m.material).and_then(|def| scanned_surface(scene, def)) {
            let _ = writeln!(out, "Pr {}", num(roughness));
            let _ = writeln!(out, "Pm {}", num(metalness));
        }
    }
    out
}

/// Mean roughness and metalness of a material with images of them; `None` for any other.
fn scanned_surface(scene: &Scene3d, def: &MaterialDef) -> Option<[f32; 2]> {
    let mean = |key: &Option<String>, c: usize| {
        let v = scene.image_file(key.as_deref()?)?.mean.get(c).copied()?;
        Some(f32::from(v) / 255.0)
    };
    let (r, m) = (mean(&def.roughness_texture, 1), mean(&def.metallic_texture, 2));
    (r.is_some() || m.is_some()).then(|| [def.roughness * r.unwrap_or(1.0), def.metallic * m.unwrap_or(1.0)])
}

/// The sRGB colour (0..=1) and alpha of a [`MaterialDef`]: its texture's mean colour times its
/// tint when its texture is in the scene, else its linear base colour (the tint already in it) as
/// sRGB.
fn defined_rgba(scene: &Scene3d, def: &MaterialDef) -> [f64; 4] {
    let alpha = unit(f64::from(def.base_color[3]));
    let mean = def.texture.as_ref().and_then(|key| match scene.image_file(key) {
        Some(file) => Some(file.mean),
        None => scene.textures.get(key).map(|i| i.mean_srgb()),
    });
    if let Some(mean) = mean {
        let tint = def.tint.unwrap_or([255; 3]);
        let c = |k: usize| f64::from(mean[k]) / 255.0 * (f64::from(tint[k]) / 255.0);
        return [c(0), c(1), c(2), alpha];
    }
    // A textured material whose image is missing shows its mean colour (base colour is white).
    let mean = if def.texture.is_some() { def.mean_color } else { [1.0; 4] };
    let c = |k: usize| linear_to_srgb(f64::from(def.base_color[k]) * f64::from(mean[k]));
    [c(0), c(1), c(2), alpha]
}

/// `v` clamped to 0..=1 (0 when it is not a number).
fn unit(v: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

/// A linear colour component (0..=1) as sRGB (IEC 61966-2-1).
fn linear_to_srgb(v: f64) -> f64 {
    let v = unit(v);
    if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::ArchId;

    fn mesh(material: &str, id: u32, tris: bool) -> Mesh {
        let mut m = Mesh::new(material, ArchId(id));
        m.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 3.0]].into();
        m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m.uvs = vec![[0.0, 0.0]; 3].into();
        m.indices = if tris { vec![0, 1, 2].into() } else { Vec::new().into() };
        m.level_elevation = 0.0;
        m
    }

    fn scene() -> Scene3d {
        let mut s = Scene3d::default();
        s.meshes = vec![
            mesh("wall", 1, true),
            mesh("roof", 0, true),
            mesh("roof", 0, true),
            mesh("window-glass", 2, true),
            mesh("wall", 3, false),
            mesh("wall", 4, true),
        ];
        s
    }

    #[test]
    fn obj_groups_are_the_glb_node_names() {
        let s = scene();
        let obj = write_obj(&s, "x.mtl");
        let groups: Vec<&str> = obj.lines().filter_map(|l| l.strip_prefix("o ")).collect();
        assert_eq!(groups, ["wall-w1", "roof-r0p0", "roof-r0p1", "window-glass-o2", "wall-w4"]);
        assert!(obj.starts_with("# CADCraft arch3d\nmtllib x.mtl\n"));
    }

    #[test]
    fn every_usemtl_is_defined_in_the_mtl() {
        let s = scene();
        let obj = write_obj(&s, "x.mtl");
        let mtl = write_mtl(&s);
        let defined: Vec<&str> = mtl.lines().filter_map(|l| l.strip_prefix("newmtl ")).collect();
        assert_eq!(defined, ["wall", "roof", "window-glass"]);
        for u in obj.lines().filter_map(|l| l.strip_prefix("usemtl ")) {
            assert!(defined.contains(&u), "{u} undefined");
        }
        assert!(mtl.contains("d 0.35\n"));
    }

    #[test]
    fn obj_faces_index_existing_vertices() {
        let s = scene();
        let obj = write_obj(&s, "x.mtl");
        let v = obj.lines().filter(|l| l.starts_with("v ")).count();
        let vn = obj.lines().filter(|l| l.starts_with("vn ")).count();
        assert_eq!(v, vn);
        assert_eq!(v, 15);
        let mut faces = 0;
        for l in obj.lines().filter_map(|l| l.strip_prefix("f ")) {
            for p in l.split(' ') {
                let (a, b) = p.split_once("//").expect("v//vn");
                let a: usize = a.parse().expect("index");
                assert_eq!(a.to_string(), b);
                assert!((1..=v).contains(&a));
            }
            faces += 1;
        }
        assert_eq!(faces, 5);
        assert!(obj.contains("v 0 3 -2\n"), "Y-up axes");
    }

    #[test]
    fn obj_mtl_gives_a_finished_material_its_mean_colour() {
        let mut s = Scene3d::default();
        s.meshes = vec![mesh("wall-brick", 1, true), mesh("wall", 1, true)];
        let obj = write_obj(&s, "x.mtl");
        assert!(obj.contains("o wall-w1-exterior\nusemtl wall-brick\n"));
        let mtl = write_mtl(&s);
        assert!(!mtl.contains("map_Kd"));
        let [r, g, b] = texture::mean_srgb(&texture::texture(cadcraft_doc::arch::Finish::Brick));
        let want = format!("newmtl wall-brick\nKd {} {} {}\n", num(f32::from(r) / 255.0), num(f32::from(g) / 255.0), num(f32::from(b) / 255.0));
        assert!(mtl.contains(&want), "{mtl}");
    }

    #[test]
    fn obj_export_writes_its_mtl_beside() {
        let d = cadcraft_doc::Drawing::default();
        let obj = crate::write_framed(&d, "house.obj", None).expect("obj");
        let mtl = crate::write_framed(&d, "house.mtl", None).expect("mtl");
        assert!(String::from_utf8(obj).expect("utf8").contains("mtllib house.mtl\n"));
        assert!(String::from_utf8(mtl).expect("utf8").starts_with("# CADCraft arch3d"));
    }

    #[test]
    fn obj_finished_face_uses_exterior_node_name() {
        let mut s = Scene3d::default();
        s.meshes = vec![mesh("wall-brick", 1, true), mesh("wall", 1, true)];
        let obj = write_obj(&s, "x.mtl");
        let groups: Vec<&str> = obj.lines().filter_map(|l| l.strip_prefix("o ")).collect();
        assert_eq!(groups, ["wall-w1-exterior", "wall-w1"]);
    }

    #[test]
    fn obj_empty_scene_is_valid() {
        let s = Scene3d::default();
        let obj = write_obj(&s, "x.mtl");
        assert!(obj.starts_with("# CADCraft arch3d\nmtllib x.mtl\n"));
        assert!(!obj.contains("o "));
        assert!(!obj.contains("v "));
        assert!(!obj.contains("f "));
    }

    const KEY: &str = "00112233aabbccdd";

    /// A model with a two-part symbol (part 0 a plain colour, part 1 textured) and two furnishings
    /// of it, f0 and f1.
    fn furnished() -> cadcraft_doc::arch::ArchModel {
        use cadcraft_doc::arch::{ArchModel, Furnishing, ImageRgba, SymbolMesh, SymbolPart};
        let tri = |z: f32| SymbolPart {
            positions: vec![[-0.5, -0.5, z], [0.5, -0.5, z], [0.0, 0.5, z + 0.5]],
            normals: vec![[0.0, -1.0, 0.0]; 3],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        let plain = SymbolPart { base_color: [0.5, 0.25, 0.125, 1.0], ..tri(0.0) };
        let textured = SymbolPart { uvs: vec![[0.0, 0.0]; 3], texture: Some(0), base_color: [1.0, 1.0, 1.0, 0.5], ..tri(0.5) };
        // Mean colour (150, 75, 100).
        let mut image = ImageRgba { width: 2, height: 1, ..Default::default() };
        image.rgba = vec![200, 100, 50, 255, 100, 50, 150, 255];
        let mut m = ArchModel::default();
        m.symbols.insert(KEY.into(), SymbolMesh::new(KEY.into(), vec![plain, textured], vec![image]));
        for k in 0..2u32 {
            let at = [f64::from(k) * 2.0, 1.0];
            m.furnishings.push(Furnishing { id: ArchId(k), symbol: KEY.into(), at, size: [1.0, 1.0, 1.0], ..Default::default() });
        }
        m
    }

    /// The OBJ's groups in order, each with its `usemtl` lines.
    fn groups_of(obj: &str) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for l in obj.lines() {
            if let Some(g) = l.strip_prefix("o ") {
                out.push((g.to_string(), Vec::new()));
            } else if let (Some(u), Some(last)) = (l.strip_prefix("usemtl "), out.last_mut()) {
                last.1.push(u.to_string());
            }
        }
        out
    }

    #[test]
    fn obj_groups_follow_the_shared_nodes() {
        let mesh = |material: &str, object: u32| Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]].into(),
            normals: vec![[0.0, 0.0, 1.0]; 3].into(),
            uvs: vec![[0.0, 0.0]; 3].into(),
            indices: vec![0, 1, 2].into(),
            ..Mesh::new(material, ArchId(object))
        };
        let scene = Scene3d {
            meshes: vec![
                mesh("stair-tread", 0),
                mesh("railing-post", 1),
                mesh("stair-riser", 0),
                mesh("stair", 2),
                mesh("stair", 2),
                mesh("deck-joist", 3),
                mesh("deck-joist", 3),
            ],
            ..Scene3d::default()
        };
        let obj = write_obj(&scene, "m.mtl");
        let groups: Vec<(String, usize)> = groups_of(&obj).into_iter().map(|(n, u)| (n, u.len())).collect();
        let want = [("stair-s0", 2), ("railing-ra1", 1), ("stair-s2", 1), ("stair-s2", 1), ("deck-r3-joists", 2)];
        assert_eq!(groups, want.iter().map(|&(n, c)| (n.to_string(), c)).collect::<Vec<_>>());
    }

    #[test]
    fn electrical_nodes_are_named_by_device() {
        let scene = Scene3d::build(&glb::wired_model());
        let names = glb::node_names(&scene);
        assert!(names.iter().any(|n| n == "electrical-el0"), "{names:?}");
        assert!(names.iter().any(|n| n == "electrical-el1"), "{names:?}");
        assert!(names.iter().all(|n| !n.contains(':')));

        let obj = write_obj(&scene, "m.mtl");
        let at0 = obj.find("o electrical-el0").unwrap_or(usize::MAX);
        let at1 = obj.find("o electrical-el1").unwrap_or(usize::MAX);
        assert!(at0 < at1, "groups missing or out of device order");
        for (name, from) in [("electrical-el0", at0), ("electrical-el1", at1)] {
            let body = obj.get(from..).unwrap_or("");
            let mut lines = body.lines().skip(1).take_while(|l| !l.starts_with("o "));
            assert!(lines.any(|l| l.starts_with("v ")), "{name} has no vertices");
        }

        let json = glb::tests_json(&scene);
        let nodes: Vec<&str> = json["nodes"].as_array().map(|a| a.iter().filter_map(|n| n["name"].as_str()).collect()).unwrap_or_default();
        assert!(nodes.contains(&"electrical-el0") && nodes.contains(&"electrical-el1"), "{nodes:?}");
    }

    #[test]
    fn obj_electrical_groups_ordered_by_device() {
        use cadcraft_doc::arch::{ArchModel, ElectricalDevice, ElectricalKind, Level, Wall, WallSide};
        use cadcraft_geom::Vec2;
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ..Level::default() });
        let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), 0.2));
        m.push_electrical(ElectricalDevice { kind: ElectricalKind::Duplex, wall, side: WallSide::Left, offset: 1.0, ..Default::default() });
        m.push_electrical(ElectricalDevice { kind: ElectricalKind::Gfci, wall, side: WallSide::Left, offset: 2.0, ..Default::default() });
        m.push_electrical(ElectricalDevice { kind: ElectricalKind::Dimmer, wall, side: WallSide::Left, offset: 3.0, ..Default::default() });
        let scene = Scene3d::build(&m);
        let obj = write_obj(&scene, "m.mtl");
        let at0 = obj.find("o electrical-el0").unwrap_or(usize::MAX);
        let at1 = obj.find("o electrical-el1").unwrap_or(usize::MAX);
        let at2 = obj.find("o electrical-el2").unwrap_or(usize::MAX);
        assert!(at0 < at1, "el0 before el1");
        assert!(at1 < at2, "el1 before el2");
        assert!(at0 < usize::MAX && at1 < usize::MAX && at2 < usize::MAX, "all three groups present");
    }

    #[test]
    fn obj_electrical_mixed_with_walls() {
        use cadcraft_doc::arch::{ArchModel, ElectricalDevice, ElectricalKind, Level, Wall, WallSide};
        use cadcraft_geom::Vec2;
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ..Level::default() });
        let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), 0.2));
        let wall2 = m.push_wall(Wall::new(Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), 0.2));
        m.push_electrical(ElectricalDevice { kind: ElectricalKind::Duplex, wall, side: WallSide::Left, offset: 1.5, ..Default::default() });
        m.push_electrical(ElectricalDevice { kind: ElectricalKind::Dimmer, wall: wall2, side: WallSide::Left, offset: 1.0, ..Default::default() });
        let scene = Scene3d::build(&m);
        let obj = write_obj(&scene, "m.mtl");
        assert!(obj.contains("o wall-w0"), "wall w0 group present");
        assert!(obj.contains("o wall-w1"), "wall w1 group present");
        assert!(obj.contains("o electrical-el0"), "el0 group present");
        assert!(obj.contains("o electrical-el1"), "el1 group present");
        let json = glb::tests_json(&scene);
        let names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert!(names.contains(&"wall-w0".to_string()));
        assert!(names.contains(&"wall-w1".to_string()));
        assert!(names.contains(&"electrical-el0".to_string()));
        assert!(names.contains(&"electrical-el1".to_string()));
    }

    #[test]
    fn obj_electrical_deterministic() {
        let scene = Scene3d::build(&glb::wired_model());
        let a = write_obj(&scene, "m.mtl");
        let b = write_obj(&scene, "m.mtl");
        assert_eq!(a, b);
    }

    #[test]
    fn obj_groups_furnishings_by_node_name() {
        let model = furnished();
        let mut s = Scene3d::build(&model);
        // A wall between f0's two parts: a furnishing is still one group, whatever the mesh order.
        s.meshes.insert(1, mesh("wall", 7, true));
        let obj = write_obj(&s, "x.mtl");
        let (p0, p1) = (format!("sym:{KEY}:0"), format!("sym:{KEY}:1"));
        let want = [
            ("furnishing-f0".to_string(), vec![p0.clone(), p1.clone()]),
            ("wall-w7".to_string(), vec!["wall".to_string()]),
            ("furnishing-f1".to_string(), vec![p0, p1]),
        ];
        assert_eq!(groups_of(&obj), want, "{obj}");
        // The groups are the GLB's node names, and every face indexes a vertex written before it.
        let names: std::collections::BTreeSet<String> = glb::node_names(&s).into_iter().collect();
        assert_eq!(groups_of(&obj).into_iter().map(|g| g.0).collect::<std::collections::BTreeSet<_>>(), names);
        let mut seen = 0usize;
        for l in obj.lines() {
            if l.starts_with("v ") {
                seen += 1;
            } else if let Some(f) = l.strip_prefix("f ") {
                for p in f.split(' ') {
                    let a: usize = p.split_once("//").and_then(|(a, _)| a.parse().ok()).unwrap_or(0);
                    assert!((1..=seen).contains(&a), "{l} after {seen} vertices");
                }
            }
        }
        assert_eq!(seen, 15, "four furnishing parts and the wall");
        // Each part's vertices follow its own usemtl: f0's second part is the triangle at z 0.5..1
        // (plan (-0.5, 0.5, 0.5) is OBJ (-0.5, 0.5, -0.5) in Y-up axes).
        let f0 = obj.split("o furnishing-f0\n").nth(1).unwrap_or_default();
        let second = f0.split(&format!("usemtl sym:{KEY}:1\n")).nth(1).unwrap_or_default();
        assert!(second.starts_with("v -0.5 0.5 -0.5\n"), "{second}");
    }

    #[test]
    fn obj_mtl_has_part_colours() {
        let model = furnished();
        let mut s = Scene3d::build(&model);
        // A paint's tint (the textured part as p14-arch3d-paint will give it).
        if let Some(def) = s.materials.get_mut(&format!("sym:{KEY}:1")) {
            def.tint = Some([255, 128, 0]);
        }
        let obj = write_obj(&s, "x.mtl");
        let mtl = write_mtl(&s);
        let defined: Vec<&str> = mtl.lines().filter_map(|l| l.strip_prefix("newmtl ")).collect();
        let (p0, p1) = (format!("sym:{KEY}:0"), format!("sym:{KEY}:1"));
        assert_eq!(defined, [p0.as_str(), p1.as_str()], "one material per part, however many furnishings use it");
        for u in obj.lines().filter_map(|l| l.strip_prefix("usemtl ")) {
            assert!(defined.contains(&u), "{u} undefined");
        }
        // The plain part: its linear base colour as sRGB.
        let srgb = |c: f64| if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        let kd = |c: [f64; 3]| format!("Kd {} {} {}", num(c[0] as f32), num(c[1] as f32), num(c[2] as f32));
        let plain = format!("newmtl {p0}\n{}\nd 1\n", kd([srgb(0.5), srgb(0.25), srgb(0.125)]));
        assert!(mtl.contains(&plain), "{mtl}");
        assert!(mtl.contains(&format!("newmtl {p0}\nKd 0.735357 0.537099 0.388573\n")), "{mtl}");
        // The textured part: its texture's mean colour (150, 75, 100) times the tint, its alpha as d.
        let mean_tint = |m: f64, t: f64| m / 255.0 * (t / 255.0);
        let textured = format!("newmtl {p1}\n{}\nd 0.5\n", kd([mean_tint(150.0, 255.0), mean_tint(75.0, 128.0), mean_tint(100.0, 0.0)]));
        assert!(mtl.contains(&textured), "{mtl}");
        assert!(!mtl.contains("map_Kd"), "no texture maps, as in phase 13");
    }

    #[test]
    fn obj_furnishing_non_finite_values_become_zero() {
        let mut s = Scene3d::default();
        let mut m = Mesh::new("test", ArchId(0));
        m.positions = vec![[f32::NAN, f32::INFINITY, f32::NEG_INFINITY], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m.uvs = vec![[0.0, 0.0]; 3].into();
        m.indices = vec![0, 1, 2].into();
        m.level_elevation = 0.0;
        s.meshes = vec![m];
        let obj = write_obj(&s, "x.mtl");
        assert!(obj.contains("v 0 0 0"), "non-finite values become 0: {obj}");
    }

    #[test]
    fn obj_groups_interleaved_stair_parts() {
        let scene = Scene3d {
            meshes: vec![mesh("stair-tread", 0, true), mesh("stair-tread", 1, true), mesh("stair-riser", 0, true), mesh("stair-riser", 1, true)],
            ..Scene3d::default()
        };
        let obj = write_obj(&scene, "m.mtl");
        let groups: Vec<(String, usize)> = groups_of(&obj).into_iter().map(|(n, u)| (n, u.len())).collect();
        let want = [("stair-s0", 2), ("stair-s1", 2)];
        assert_eq!(groups, want.iter().map(|&(n, c)| (n.to_string(), c)).collect::<Vec<_>>());
    }

    #[test]
    fn obj_number_formatting_edge_cases() {
        assert_eq!(num(0.0), "0");
        assert_eq!(num(1.0), "1");
        assert_eq!(num(-1.0), "-1");
        assert_eq!(num(1.5), "1.5");
        assert_eq!(num(-0.0), "0");
        assert_eq!(num(1.0000001), "1");
        assert_eq!(num(1.000001), "1.000001");
        assert_eq!(num(1e10), "10000000000");
        assert_eq!(num(1e-7), "0");
        assert_eq!(num(f32::NAN), "0");
        assert_eq!(num(f32::INFINITY), "0");
        assert_eq!(num(f32::NEG_INFINITY), "0");
        assert_eq!(num(0.123456), "0.123456");
        assert_eq!(num(0.1234567), "0.123457");
    }

    #[test]
    fn obj_mesh_with_fewer_than_three_indices_is_left_out() {
        let mut s = Scene3d::default();
        let full = mesh("wall", 1, true);
        let mut partial = mesh("wall", 2, false);
        partial.indices = vec![0, 1].into();
        s.meshes = vec![full, partial];
        let obj = write_obj(&s, "x.mtl");
        let groups: Vec<&str> = obj.lines().filter_map(|l| l.strip_prefix("o ")).collect();
        assert_eq!(groups, ["wall-w1"]);
        let v_count = obj.lines().filter(|l| l.starts_with("v ")).count();
        assert_eq!(v_count, 3);
    }

    #[test]
    fn obj_mtl_empty_scene_has_no_materials() {
        let s = Scene3d::default();
        let mtl = write_mtl(&s);
        assert!(mtl.starts_with("# CADCraft arch3d\n"));
        assert!(!mtl.contains("newmtl "));
    }

    #[test]
    fn obj_output_is_deterministic() {
        let s = scene();
        let a = write_obj(&s, "x.mtl");
        let b = write_obj(&s, "x.mtl");
        assert_eq!(a, b);
        let mtl_a = write_mtl(&s);
        let mtl_b = write_mtl(&s);
        assert_eq!(mtl_a, mtl_b);
    }

    #[test]
    fn obj_mtl_has_illum_2_for_all_materials() {
        let s = scene();
        let mtl = write_mtl(&s);
        let newmtl_count = mtl.lines().filter(|l| l.starts_with("newmtl ")).count();
        let illum_count = mtl.lines().filter(|l| l.trim() == "illum 2").count();
        assert_eq!(newmtl_count, illum_count, "every material must have illum 2");
    }
}
