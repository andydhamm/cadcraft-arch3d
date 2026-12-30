//! Own glTF 2.0 GLB writer for CADCraft arch3d scenes.
//!
//! Pure Rust, no new dependency: a single binary buffer, one bufferView and one
//! accessor per attribute (`componentType` 5126/5125, `type` VEC3/VEC2/SCALAR,
//! `min`/`max` on POSITION), one mesh + node per [`Mesh`] named by material
//! (`wall-w{n}`, `floor-r{n}`/`ceiling-r{n}`, `deck-r{n}`, roof:
//! `roof-r{n}p{m}`, `roof-r{n}-fascia`, `roof-r{n}-soffit`; other `<material>-o{n}`),
//! one material per distinct `Mesh::material` (flat pbrMetallicRoughness base
//! colour via [`cadcraft_color`]), and one scene. The GLB header magic is
//! `0x46546C67`, little-endian, 4-byte aligned.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use cadcraft_arch3d::{MaterialDef, Mesh, Scene3d, texture};
use cadcraft_color::{Color, Rgb};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{Finish, ImageFile, ImageRgba};
use serde_json::{Value, json};

use super::glb_ext;

/// Build a GLB from the 3D scene extracted from the drawing's arch model.
pub fn write_drawing(drawing: &Drawing) -> Vec<u8> {
    write(&Scene3d::build(&drawing.arch))
}

/// Write a full GLB file (header + JSON chunk + BIN chunk) for `scene`.
///
/// The file is the 12-byte header, a space-padded JSON chunk and a
/// zero-padded binary chunk, all little-endian and 4-byte aligned.
pub fn write(scene: &Scene3d) -> Vec<u8> {
    let (json_text, bin) = build_bin(scene);

    let json_pad = (4 - json_text.len() % 4) % 4;
    let bin_pad = (4 - bin.len() % 4) % 4;
    let total = 12 + (8 + json_text.len() + json_pad) + (8 + bin.len() + bin_pad);

    let mut out = Vec::with_capacity(total);
    // Magic "glTF" = 0x46546C67 (little-endian).
    out.extend_from_slice(&[0x67, 0x6c, 0x54, 0x46]);
    // Version 2.
    out.extend_from_slice(&[0x02, 0x00, 0x00, 0x00]);
    push_u32(&mut out, total as u32);

    // JSON chunk (0x4E4F534A), padded to 4-byte alignment with 0x20.
    // chunkLength is the padded length per glTF 2.0 §4.4.
    push_u32(&mut out, (json_text.len() + json_pad) as u32);
    out.extend_from_slice(&[0x4a, 0x53, 0x4f, 0x4e]);
    out.extend_from_slice(json_text.as_bytes());
    out.resize(out.len() + json_pad, 0x20);

    // Binary chunk (0x004E4942), padded to 4-byte alignment with 0x00.
    // chunkLength is the padded length per glTF 2.0 §4.4.
    push_u32(&mut out, (bin.len() + bin_pad) as u32);
    out.extend_from_slice(&[0x42, 0x49, 0x4e, 0x00]);
    out.extend_from_slice(&bin);
    out.resize(out.len() + bin_pad, 0);

    out
}

/// Append a 32-bit value in little-endian byte order.
fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.push((v & 0xFF) as u8);
    buf.push(((v >> 8) & 0xFF) as u8);
    buf.push(((v >> 16) & 0xFF) as u8);
    buf.push(((v >> 24) & 0xFF) as u8);
}

/// Append a float in little-endian byte order (platform independent).
fn push_f32(buf: &mut Vec<u8>, v: f32) {
    push_u32(buf, v.to_bits());
}

/// Ensure `buf` length is a multiple of 4.
fn align4(buf: &mut Vec<u8>) {
    let r = buf.len() % 4;
    if r != 0 {
        buf.resize(buf.len() + (4 - r), 0);
    }
}

/// The finish of a finished-face material `wall-<f>`, `roof-<f>`, `floor-<f>` or a bay window's
/// roof `window-roof-<f>` (finished like the house roof), or of the deck boards' `deck` (Wood).
pub(crate) fn finish_of(material: &str) -> Option<Finish> {
    if let Some(f) = cadcraft_arch3d::texture::board_finish(material) {
        return Some(f);
    }
    let rest = material
        .strip_prefix("wall-")
        .or_else(|| material.strip_prefix("roof-"))
        .or_else(|| material.strip_prefix("floor-"))
        .or_else(|| material.strip_prefix("window-roof-"))?;
    Finish::parse(rest)
}

/// Roughness of a finish's material.
fn finish_roughness(f: Finish) -> f64 {
    match f {
        Finish::Siding => 0.6,
        Finish::Shingles => 0.95,
        Finish::Brick => 0.9,
        Finish::Wood => 0.5,
        Finish::Concrete => 0.9,
        Finish::Tile => 0.3,
        Finish::Carpet => 1.0,
        Finish::Drywall => 0.9,
        Finish::Plaster => 0.9,
    }
}

/// Whether a mesh of the material `mat` is the finish of a wall or an outer layer of its type.
fn is_wall_side(mat: &str) -> bool {
    mat.starts_with("wall-face:") || (mat.starts_with("wall-") && finish_of(mat).is_some())
}

/// The name of such a mesh; the outer layers are counted, each face of each part by itself.
fn wall_side_name(m: &Mesh, faces: &mut HashMap<u32, u32>) -> String {
    if finish_of(&m.material).is_some() {
        return format!("wall-{}-exterior", m.object);
    }
    format!("wall-{}-face-{}", m.object, next_index(faces, m.object.0))
}

/// One node name per written mesh (those with vertices), in scene order, shared with the OBJ
/// writer. Roof planes are numbered in scene order: `roof-r{n}p0`, `roof-r{n}p1`, ...
pub(crate) fn node_names(scene: &Scene3d) -> Vec<String> {
    let mut roof_planes: HashMap<u32, u32> = HashMap::new();
    let mut foundation_stems: HashMap<u32, u32> = HashMap::new();
    let mut foundation_footings: HashMap<u32, u32> = HashMap::new();
    let mut wall_bodies: HashMap<u32, u32> = HashMap::new();
    let (mut roof_caps, mut roof_walls, mut dormer_walls, mut wall_faces) = (HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let mut names = Vec::new();
    for m in scene.meshes.iter().filter(|m| !m.positions.is_empty()) {
        let name = match m.material.as_str() {
            mat if mat.starts_with("sym:") => format!("furnishing-f{}", m.object.0),
            mat if mat.starts_with("pull:") => format!("cabinet-cb{}-pull", m.object.0),
            mat if mat.starts_with("paint:") => paint_node_name(mat, m.object),
            "roof" => {
                let plane = match roof_planes.entry(m.object.0) {
                    Entry::Occupied(mut e) => {
                        let i = *e.get();
                        *e.get_mut() += 1;
                        i
                    }
                    Entry::Vacant(_) => {
                        roof_planes.insert(m.object.0, 1);
                        0
                    }
                };
                format!("roof-r{}p{}", m.object.0, plane)
            }
            "fascia" => format!("roof-r{}-fascia", m.object.0),
            "fascia-cap" => format!("roof-r{}-cap-{}", m.object.0, next_index(&mut roof_caps, m.object.0)),
            mat if mat.starts_with("fascia-dormer") => {
                let part = mat.split(':').next().unwrap_or(mat).trim_start_matches("fascia-dormer").trim_start_matches('-');
                format!("dormer-dm{}-{}", m.object.0, if part.is_empty() { "fascia" } else { part })
            }
            mat if mat.starts_with("fascia-") => format!("roof-r{}-{}", m.object.0, mat.trim_start_matches("fascia-")),
            mat if mat == "wall-roof" || mat.starts_with("wall-roof:") => {
                format!("roof-r{}-wall-{}", m.object.0, next_index(&mut roof_walls, m.object.0))
            }
            mat if mat.starts_with("roof-dormer") => format!("dormer-dm{}", m.object.0),
            mat if mat.starts_with("wall-dormer") => format!("dormer-dm{}-wall-{}", m.object.0, next_index(&mut dormer_walls, m.object.0)),
            "window-frame-dormer" => format!("dormer-dm{}-frame", m.object.0),
            "window-glass-dormer" => format!("dormer-dm{}-glass", m.object.0),
            "soffit" => format!("roof-r{}-soffit", m.object.0),
            "wall" => {
                // A vault's rise is a second plain wall mesh of the same wall.
                let i = next_index(&mut wall_bodies, m.object.0);
                if i == 0 { format!("wall-{}", m.object) } else { format!("wall-{}-rise", m.object) }
            }
            mat if mat == "soffit-box" || mat.starts_with("soffit-box:") => format!("soffit-sf{}", m.object.0),
            mat if mat.starts_with("column") => format!("post-pt{}{}", m.object.0, part_suffix(mat, "column")),
            mat if mat.starts_with("girder") => format!("beam-bm{}{}", m.object.0, part_suffix(mat, "girder")),
            "foundation" => format!("foundation-fd{}-{}", m.object.0, next_index(&mut foundation_stems, m.object.0)),
            "footing" => format!("footing-fd{}-{}", m.object.0, next_index(&mut foundation_footings, m.object.0)),
            "slab" => format!("slab-r{}", m.object.0),
            "ceiling-layer" => format!("ceiling-r{}-layer", m.object.0),
            mat if is_wall_side(mat) => wall_side_name(m, &mut wall_faces),
            mat if mat.starts_with("roof-") && finish_of(mat).is_some() => {
                let plane = roof_planes.entry(m.object.0).or_insert(0);
                let i = *plane;
                *plane += 1;
                format!("roof-r{}p{}", m.object.0, i)
            }
            mat if mat.starts_with("floor-") && finish_of(mat).is_some() => format!("floor-r{}", m.object.0),
            "stair" => format!("stair-s{}", m.object.0),
            "railing" => format!("railing-ra{}", m.object.0),
            mat if mat.starts_with("stair-") => format!("stair-s{}", m.object.0),
            mat if mat.starts_with("railing-") => format!("railing-ra{}", m.object.0),
            "deck" => format!("deck-r{}", m.object.0),
            "deck-ledger" => format!("deck-r{}-ledger", m.object.0),
            "deck-joist" => format!("deck-r{}-joists", m.object.0),
            "deck-rim" => format!("deck-r{}-rims", m.object.0),
            "deck-beam" => format!("deck-r{}-beams", m.object.0),
            "deck-post" => format!("deck-r{}-posts", m.object.0),
            "deck-footing" => format!("deck-r{}-piers", m.object.0),
            "floor" => format!("floor-r{}", m.object.0),
            "ceiling" => format!("ceiling-r{}", m.object.0),
            "terrain" => "terrain".to_string(),
            "plant-crown" => format!("plant-pl{}", m.object.0),
            "plant-trunk" => format!("plant-pl{}-trunk", m.object.0),
            "light-trim" => format!("light-lf{}", m.object.0),
            "light-strip" => format!("light-lf{}", m.object.0),
            mat if mat.starts_with("light-lens") => format!("light-lf{}-lens", m.object.0),
            mat if mat.starts_with("light-") => format!("light-lf{}-{}", m.object.0, mat.trim_start_matches("light-")),
            mat if mat.starts_with("path-") => {
                let kind = mat.trim_start_matches("path-").split('-').next().unwrap_or("path");
                format!("{kind}-tm{}", m.object.0)
            }
            "molding-line" => format!("molding-ml{}", m.object.0),
            mat if mat.starts_with("molding-room-") => {
                let rest = mat.strip_prefix("molding-room-").unwrap_or(mat);
                let (kind, index) = rest.rsplit_once('-').unwrap_or((rest, "0"));
                format!("molding-r{}-{}-{}", m.object.0, kind, index)
            }
            "countertop" => format!("countertop-ct{}", m.object.0),
            "countertop-waterfall" => format!("countertop-ct{}-waterfall", m.object.0),
            "backsplash" => format!("backsplash-bs{}", m.object.0),
            "glass-wall" => format!("wall-w{}-glass", m.object.0),
            mat if mat.starts_with("niche-back:") => {
                let rest = mat.strip_prefix("niche-back:o").unwrap_or("0");
                format!("wall-w{}-niche-o{}", m.object.0, rest)
            }
            "cabinet-crown" => format!("cabinet-cb{}-crown", m.object.0),
            "cabinet-lightrail" => format!("cabinet-cb{}-lightrail", m.object.0),
            "cabinet-frame" => format!("cabinet-cb{}-frame", m.object.0),
            "cabinet-shelves" => format!("cabinet-cb{}-shelves", m.object.0),
            "cabinet-appliance" => format!("cabinet-cb{}-appliance", m.object.0),
            "cabinet-box" => format!("cabinet-cb{}", m.object.0),
            "cabinet-front" => format!("cabinet-cb{}-front", m.object.0),
            "counter" => format!("cabinet-cb{}-counter", m.object.0),
            mat if mat.starts_with("opening-hardware:") => format!("door-hardware-o{}", m.object.0),
            mat if mat.starts_with("fixture-") => format!("fixture-fx{}", m.object.0),
            mat if mat.starts_with("electrical:") => format!("electrical-el{}", m.object.0),
            mat => board_name(mat, m.object).unwrap_or_else(|| format!("{mat}-o{}", m.object.0)),
        };
        names.push(name);
    }
    names
}

/// The node name of a board of a wall, an opening, a room or its ceiling, without its material:
/// `wall-w0-trim-frieze`, `door-trim-left-o0`, `wainscot-r0-rail`, `ceiling-r0-beam`,
/// `roof-r0-frame-rafter`.
pub(crate) fn board_name(material: &str, object: cadcraft_doc::ArchId) -> Option<String> {
    let part = material.split(':').next()?;
    if let Some((framed, role)) = cadcraft_arch::frame::of_mesh(part) {
        use cadcraft_arch::frame::Framed;
        let of = match framed {
            Framed::Wall => "wall-w",
            Framed::Floor => "floor-r",
            Framed::Level => "floor-level",
            Framed::Ceiling => "ceiling-r",
            Framed::Roof => "roof-r",
        };
        return Some(format!("{of}{}-frame-{}", object.0, role.word()));
    }
    if let Some(rest) = part.strip_prefix("wall-trim-") {
        return Some(format!("wall-w{}-trim-{rest}", object.0));
    }
    if let Some(rest) = part.strip_prefix("wainscot-") {
        return Some(format!("wainscot-r{}-{rest}", object.0));
    }
    if let Some(rest) = part.strip_prefix("ceiling-beam") {
        return Some(format!("ceiling-r{}-beam{rest}", object.0));
    }
    if part == "wall-cast" {
        return Some(format!("wall-w{}-cast", object.0));
    }
    let of_opening = ["window-", "door-", "garage-"].iter().any(|p| part.starts_with(p));
    of_opening.then(|| format!("{part}-o{}", object.0))
}

/// `-pier` for `column-pier:<material>`: the part a post's or a beam's mesh names after `base`.
fn part_suffix<'a>(material: &'a str, base: &str) -> &'a str {
    material.strip_prefix(base).and_then(|rest| rest.split(':').next()).unwrap_or("")
}

/// The running 0-based index of `key`'s next mesh in `counts`.
fn next_index(counts: &mut HashMap<u32, u32>, key: u32) -> u32 {
    let n = counts.entry(key).or_insert(0);
    let i = *n;
    *n = n.saturating_add(1);
    i
}

/// Separates a node name from a mesh index in `build_bin`'s node keys; never part of a node name.
const NODE_KEY_SEP: char = '\u{1}';

/// Whether a mesh of `material` joins the other meshes of its node: a furnishing's parts (`sym:`, its paints) and a
/// cabinet's pulls (`pull:`, `paint:cabinet/cb<n>/pull`), and (phase 17) the parts of a stair (`stair-…`), of a railing
/// (`railing-…`) and of one deck-structure kind (`deck-ledger`, `-joist`, `-rim`, `-beam`, `-post`, `-footing`). The
/// bare legacy `stair` / `railing` and the boards `deck` keep a node per mesh. The like parts of one post or beam
/// (`column-…`, `girder-…`) are one node each too.
pub(crate) fn shares_a_node(material: &str) -> bool {
    material.starts_with("stair-")
        || material.starts_with("railing-")
        || matches!(material, "deck-ledger" | "deck-joist" | "deck-rim" | "deck-beam" | "deck-post" | "deck-footing")
        || material.starts_with("sym:")
        || material.starts_with("pull:")
        || material.starts_with("paint:furnishing/")
        || (material.starts_with("paint:cabinet/") && material.ends_with("/pull"))
        || material == "light-strip"
        || material.starts_with("column")
        || material.starts_with("girder")
}

fn paint_node_name(material: &str, object: cadcraft_doc::ArchId) -> String {
    let key = material.strip_prefix("paint:").unwrap_or(material);
    let Some(surface) = cadcraft_doc::arch::Surface::parse(key) else {
        return format!("{}-o{}", material, object.0);
    };
    match surface {
        cadcraft_doc::arch::Surface::WallSide { wall, side } => {
            format!("wall-w{}-{}", wall.0, if side == cadcraft_doc::arch::Side::Left { "left" } else { "right" })
        }
        cadcraft_doc::arch::Surface::RoomFloor(r) => format!("floor-r{}", r.0),
        cadcraft_doc::arch::Surface::RoomCeiling(r) => format!("ceiling-r{}", r.0),
        cadcraft_doc::arch::Surface::Roof(r) => format!("roof-r{}p0", r.0),
        cadcraft_doc::arch::Surface::RoofPart { roof, part } => format!("roof-r{}-{}", roof.0, part.name()),
        cadcraft_doc::arch::Surface::Cabinet { cabinet, part } => {
            let base = format!("cabinet-cb{}", cabinet.0);
            match part {
                cadcraft_doc::arch::CabinetPart::Carcass => base,
                cadcraft_doc::arch::CabinetPart::Front => format!("{base}-front"),
                cadcraft_doc::arch::CabinetPart::Counter => format!("{base}-counter"),
                cadcraft_doc::arch::CabinetPart::Pull => format!("{base}-pull"),
                cadcraft_doc::arch::CabinetPart::Crown => format!("{base}-crown"),
                cadcraft_doc::arch::CabinetPart::LightRail => format!("{base}-lightrail"),
                cadcraft_doc::arch::CabinetPart::Frame => format!("{base}-frame"),
            }
        }
        cadcraft_doc::arch::Surface::Fixture(fx) => format!("fixture-fx{}", fx.0),
        cadcraft_doc::arch::Surface::Furnishing { furnishing, .. } => format!("furnishing-f{}", furnishing.0),
        cadcraft_doc::arch::Surface::Countertop(c) => format!("countertop-ct{}", c.0),
        cadcraft_doc::arch::Surface::Backsplash(b) => format!("backsplash-bs{}", b.0),
        cadcraft_doc::arch::Surface::Electrical(e) => format!("electrical-el{}", e.0),
        cadcraft_doc::arch::Surface::RoomMolding { room, kind } => format!("molding-r{}-{}", room.0, kind.key()),
        cadcraft_doc::arch::Surface::MoldingLine(l) => format!("molding-ml{}", l.0),
        cadcraft_doc::arch::Surface::Casing(o) => format!("casing-o{}", o.0),
        cadcraft_doc::arch::Surface::Opening { opening, part } => format!("{}-o{}", part.name(), opening.0),
        cadcraft_doc::arch::Surface::Terrain => "terrain".to_string(),
        cadcraft_doc::arch::Surface::Path(id) => format!("path-tm{id}"),
    }
}

fn texture_image_name(key: &str) -> String {
    if let Some(rest) = key.strip_suffix(":normal") {
        format!("{}-normal", texture_image_name(rest))
    } else if let Some(rest) = key.strip_prefix("sym:") {
        format!("sym-{}", rest.replace(':', "-"))
    } else if let Some(rest) = key.strip_prefix("item:") {
        rest.to_string()
    } else if let Some(rest) = key.strip_prefix("finish:") {
        rest.to_string()
    } else {
        key.replace(':', "-")
    }
}

fn uv_for_mesh(m: &Mesh, scene: &Scene3d) -> Vec<[f32; 2]> {
    let Some(def) = scene.materials.get(&m.material) else { return m.uvs.clone().into() };
    let [u, v] = def.tile;
    if !u.is_finite() || !v.is_finite() || u <= 0.0 || v <= 0.0 {
        return m.uvs.clone().into();
    }
    if u == 1.0 && v == 1.0 {
        return m.uvs.clone().into();
    }
    let factor_u = 1.0 / u;
    let factor_v = 1.0 / v;
    m.uvs.iter().map(|uv| [uv[0] * factor_u, uv[1] * factor_v]).collect()
}

/// The images to embed, each key once, in the order they were first needed.
#[derive(Default)]
struct Pngs {
    /// Name, file bytes and MIME type.
    files: Vec<(String, Vec<u8>, &'static str)>,
    /// The place in `files` by key: a scene texture's key, or `finish:<name>` and `finish:<name>:normal`.
    index: HashMap<String, u32>,
}

impl Pngs {
    /// What the materials of `meshes` need: the built-in finishes first, then the scene's own textures.
    fn of(scene: &Scene3d, meshes: &[&Mesh]) -> Self {
        let mut pngs = Pngs::default();
        for f in Finish::ALL {
            if meshes.iter().any(|m| finish_of(&m.material) == Some(f)) {
                let t = texture::texture(f);
                if let Ok(bytes) = crate::png::encode_rgba8(t.width, t.height, &t.rgba) {
                    pngs.add(format!("finish:{}", f.name()), bytes, f.name().to_string());
                }
                if matches!(f, Finish::Brick | Finish::Siding | Finish::Shingles | Finish::Wood) {
                    let mut nt = texture::normal_map(f);
                    turn_green(&mut nt.rgba);
                    if let Ok(bytes) = crate::png::encode_rgba8(nt.width, nt.height, &nt.rgba) {
                        pngs.add(format!("finish:{}:normal", f.name()), bytes, format!("{}-normal", f.name()));
                    }
                }
            }
        }
        for def in meshes.iter().filter_map(|m| scene.materials.get(&m.material)) {
            for key in [&def.texture, &def.occlusion_texture].into_iter().flatten() {
                pngs.add_scene_texture(scene, key);
            }
            pngs.add_normal(scene, def);
            pngs.add_surface(scene, def);
        }
        pngs
    }

    fn add(&mut self, key: String, bytes: Vec<u8>, name: String) {
        self.add_file(key, bytes, name, "image/png");
    }

    fn add_file(&mut self, key: String, bytes: Vec<u8>, name: String, mime: &'static str) {
        if let Entry::Vacant(slot) = self.index.entry(key) {
            slot.insert(self.files.len() as u32);
            self.files.push((name, bytes, mime));
        }
    }

    /// The normal map of `def`. glTF wants its green up: a finish's map and a scanned one that point
    /// it down are written turned.
    fn add_normal(&mut self, scene: &Scene3d, def: &MaterialDef) {
        let Some(key) = &def.normal_texture else { return };
        if key.starts_with("finish:") {
            if let Some(mut image) = scene.image(key).map(|i| i.into_owned()) {
                turn_green(&mut image.rgba);
                if let Ok(bytes) = crate::png::encode_rgba8(image.width, image.height, &image.rgba) {
                    self.add(key.clone(), bytes, texture_image_name(key));
                }
            }
            return;
        }
        let Some(place) = normal_key(scene, def).filter(|p| p != key) else { return self.add_scene_texture(scene, key) };
        if self.index.contains_key(&place) {
            return;
        }
        if let Some(mut image) = scene.image(key).map(|i| i.into_owned()) {
            turn_green(&mut image.rgba);
            if let Ok(file) = ImageFile::of(&image) {
                self.add_file(place, file.bytes().to_vec(), texture_image_name(key), file.mime());
            }
        }
    }

    /// The metallic-roughness image of `def`: roughness in green, metalness in blue. One image that
    /// already serves is written as it is, else the two are put together.
    fn add_surface(&mut self, scene: &Scene3d, def: &MaterialDef) {
        let Some(place) = surface_key(def) else { return };
        if Some(&place) == def.roughness_texture.as_ref() {
            return self.add_scene_texture(scene, &place);
        }
        if self.index.contains_key(&place) {
            return;
        }
        let maps =
            [None, def.roughness_texture.as_deref().and_then(|k| scene.image(k)), def.metallic_texture.as_deref().and_then(|k| scene.image(k))];
        let size = maps.iter().flatten().fold([0, 0], |s, i| [i.width.max(s[0]), i.height.max(s[1])]);
        let mut out = ImageRgba::new(size[0], size[1], vec![255; size[0] as usize * size[1] as usize * 4]);
        for (c, image) in maps.iter().enumerate() {
            let Some(image) = image else { continue };
            for (i, px) in (0u32..).zip(out.rgba.chunks_exact_mut(4)) {
                let (x, y) = (i % size[0] * image.width / size[0], i / size[0] * image.height / size[1]);
                let at = (y as usize * image.width as usize + x as usize) * 4 + c;
                if let (Some(d), Some(s)) = (px.get_mut(c), image.rgba.get(at)) {
                    *d = *s;
                }
            }
        }
        if let Ok(file) = ImageFile::of(&out) {
            let name = def.roughness_texture.as_deref().or(def.metallic_texture.as_deref()).map(texture_image_name).unwrap_or_default();
            self.add_file(place, file.bytes().to_vec(), format!("{name}-surface"), file.mime());
        }
    }

    fn add_scene_texture(&mut self, scene: &Scene3d, key: &str) {
        if let Some(file) = scene.image_file(key) {
            if !self.index.contains_key(key) {
                self.add_file(key.to_string(), file.bytes().to_vec(), texture_image_name(key), file.mime());
            }
        } else if let Some(image) = scene.textures.get(key)
            && image.is_valid()
            && !self.index.contains_key(key)
            && let Ok(bytes) = crate::png::encode_rgba8(image.width, image.height, &image.rgba)
        {
            self.add(key.to_string(), bytes, texture_image_name(key));
        }
    }
}

/// Turn the green channel of a normal map over: down the image to up it, or back.
fn turn_green(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        if let Some(green) = px.get_mut(1) {
            *green = 255 - *green;
        }
    }
}

/// The place in [`Pngs`] of the normal map of `def`: its key, or another for a scanned map (a
/// picture file) that has to be turned.
fn normal_key(scene: &Scene3d, def: &MaterialDef) -> Option<String> {
    let key = def.normal_texture.as_ref()?;
    let turned = !def.normal_up && scene.image_file(key).is_some();
    Some(if turned { format!("{key}:up") } else { key.clone() })
}

/// The place in [`Pngs`] of the metallic-roughness image of `def`: the roughness image itself when
/// it is the metalness image too, or when the material is no metal at all.
fn surface_key(def: &MaterialDef) -> Option<String> {
    match (&def.roughness_texture, &def.metallic_texture) {
        (None, None) => None,
        (Some(r), Some(m)) if r == m => Some(r.clone()),
        (Some(r), None) if def.metallic == 0.0 => Some(r.clone()),
        (r, m) => Some(format!("surface:{}:{}", r.as_deref().unwrap_or(""), m.as_deref().unwrap_or(""))),
    }
}

/// The glTF material `material` of `scene`, without its extensions.
fn material_json(scene: &Scene3d, material: &str, pngs: &Pngs) -> Value {
    let def = scene.materials.get(material);
    let is_roof = matches!(material, "roof" | "window-roof" | "roof-dormer");
    let rgb = base_color_for(material);
    let is_glass = material.contains("glass");
    let mut mat = json!({
        "name": material,
        "pbrMetallicRoughness": {
            "baseColorFactor": if is_roof {
                [ROOF_ALBEDO[0], ROOF_ALBEDO[1], ROOF_ALBEDO[2], 1.0]
            } else if let Some(d) = def {
                // A textured material's image may not be written below; its flat mean
                // colour then stands in (a textured one overwrites this with the white
                // base factor and the image).
                let m = if d.texture.is_some() { d.mean_color } else { [1.0; 4] };
                base_factor(d.base_color, m)
            } else {
                [
                    rgb.0 as f64 / 255.0,
                    rgb.1 as f64 / 255.0,
                    rgb.2 as f64 / 255.0,
                    if is_glass { 0.35 } else { 1.0 }
                ]
            },
            "metallicFactor": if let Some(d) = def { d.metallic as f64 } else { 0.0 },
            "roughnessFactor": if let Some(d) = def { d.roughness as f64 } else if is_roof { 0.9 } else if is_glass { 0.05 } else { 1.0 },
        },
    });
    if let Some(d) = def {
        add_definition_textures(&mut mat, scene, d, pngs);
    } else if let Some(f) = finish_of(material) {
        add_finish_textures(&mut mat, f, pngs);
    }
    // A definition with alpha below one (a material spec's transparency) blends too.
    if is_glass || def.is_some_and(|d| d.blend || d.base_color[3] < 1.0) {
        mat["alphaMode"] = json!("BLEND");
    } else if def.is_some_and(|d| d.cutout) {
        mat["alphaMode"] = json!("MASK");
    }
    mat
}

/// Put the textures of a material definition on `mat`; its flat base colour then goes.
fn add_definition_textures(mat: &mut Value, scene: &Scene3d, d: &MaterialDef, pngs: &Pngs) {
    if let Some(tex) = &d.texture
        && let Some(index) = pngs.index.get(tex)
    {
        mat["pbrMetallicRoughness"] = json!({
            "baseColorTexture": { "index": *index },
            "baseColorFactor": base_factor(d.base_color, [1.0; 4]),
            "metallicFactor": d.metallic as f64,
            "roughnessFactor": d.roughness as f64,
        });
    }
    if let Some(index) = surface_key(d).and_then(|k| pngs.index.get(&k)) {
        mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = json!({ "index": *index });
    }
    if let Some(index) = d.occlusion_texture.as_ref().and_then(|k| pngs.index.get(k)) {
        mat["occlusionTexture"] = json!({ "index": *index });
    }
    if let Some(index) = normal_key(scene, d).and_then(|k| pngs.index.get(&k)) {
        let mut normal = json!({ "index": *index });
        if d.normal_scale != 1.0 {
            normal["scale"] = json!(d.normal_scale as f64);
        }
        mat["normalTexture"] = normal;
    }
}

/// Put the textures of a built-in finish on `mat`.
fn add_finish_textures(mat: &mut Value, f: Finish, pngs: &Pngs) {
    let Some(index) = pngs.index.get(&format!("finish:{}", f.name())) else {
        return;
    };
    mat["pbrMetallicRoughness"] = json!({
        "baseColorTexture": { "index": *index },
        "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
        "metallicFactor": 0.0,
        "roughnessFactor": finish_roughness(f),
    });
    if let Some(norm_idx) = pngs.index.get(&format!("finish:{}:normal", f.name())) {
        mat["normalTexture"] = json!({ "index": *norm_idx });
    }
}

/// The glTF materials of a scene's meshes, each once, in mesh order.
#[derive(Default)]
struct Materials {
    list: Vec<Value>,
    index: HashMap<String, u32>,
    /// The extensions they use, repeats and all.
    extensions: Vec<String>,
}

impl Materials {
    fn of(scene: &Scene3d, meshes: &[&Mesh], pngs: &Pngs) -> Self {
        let mut out = Materials::default();
        for m in meshes {
            if out.index.contains_key(&m.material) {
                continue;
            }
            let mut mat = material_json(scene, &m.material, pngs);
            let (ext_map, ext_used) = glb_ext::material_extensions(&cadcraft_arch3d::material_ext::resolve(scene, &m.material));
            if !ext_map.is_empty() {
                mat["extensions"] = Value::Object(ext_map);
            }
            out.extensions.extend(ext_used.into_iter().map(|name| name.to_string()));
            out.index.insert(m.material.clone(), out.list.len() as u32);
            out.list.push(mat);
        }
        out
    }
}

/// The binary buffer with its views and accessors.
#[derive(Default)]
struct Buffers {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buffers {
    /// Pad the buffer and close the view that began at `start` and holds `len` bytes. Returns its index.
    fn end_view(&mut self, start: usize, len: usize, target: u32) -> usize {
        align4(&mut self.bin);
        self.views.push(json!({
            "buffer": 0,
            "byteOffset": start,
            "byteLength": len as u32,
            "target": target,
        }));
        self.views.len() - 1
    }

    fn accessor(&mut self, accessor: Value) -> usize {
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    /// Write three-component vectors as a vertex view. Returns its index.
    fn vec3_view(&mut self, vectors: &[[f32; 3]]) -> usize {
        let start = self.bin.len();
        for v in vectors.iter().flatten() {
            push_f32(&mut self.bin, *v);
        }
        self.end_view(start, vectors.len() * 12, ARRAY_BUFFER)
    }

    fn positions(&mut self, positions: &[[f32; 3]]) -> usize {
        let view = self.vec3_view(positions);
        let (pmin, pmax) = extents3(positions);
        self.accessor(json!({
            "bufferView": view,
            "byteOffset": 0,
            "count": positions.len() as u32,
            "type": "VEC3",
            "componentType": 5126,
            "min": [pmin[0] as f64, pmin[1] as f64, pmin[2] as f64],
            "max": [pmax[0] as f64, pmax[1] as f64, pmax[2] as f64],
        }))
    }

    fn normals(&mut self, normals: &[[f32; 3]]) -> usize {
        let view = self.vec3_view(normals);
        self.accessor(json!({
            "bufferView": view,
            "byteOffset": 0,
            "count": normals.len() as u32,
            "type": "VEC3",
            "componentType": 5126,
        }))
    }

    fn uvs(&mut self, uvs: &[[f32; 2]]) -> usize {
        let start = self.bin.len();
        for v in uvs.iter().flatten() {
            push_f32(&mut self.bin, *v);
        }
        let view = self.end_view(start, uvs.len() * 8, ARRAY_BUFFER);
        let mut accessor = json!({
            "bufferView": view,
            "byteOffset": 0,
            "count": uvs.len() as u32,
            "type": "VEC2",
            "componentType": 5126,
        });
        if let Some(first) = uvs.first() {
            let (mut lo, mut hi) = (*first, *first);
            for uv in uvs {
                for k in 0..2 {
                    lo[k] = lo[k].min(uv[k]);
                    hi[k] = hi[k].max(uv[k]);
                }
            }
            accessor["min"] = json!([lo[0] as f64, lo[1] as f64]);
            accessor["max"] = json!([hi[0] as f64, hi[1] as f64]);
        }
        self.accessor(accessor)
    }

    fn indices(&mut self, indices: &[u32]) -> usize {
        let start = self.bin.len();
        for idx in indices {
            push_u32(&mut self.bin, *idx);
        }
        let view = self.end_view(start, indices.len() * 4, ELEMENT_ARRAY_BUFFER);
        self.accessor(json!({
            "bufferView": view,
            "byteOffset": 0,
            "count": indices.len() as u32,
            "type": "SCALAR",
            "componentType": 5125,
        }))
    }

    /// Write an image file. Returns its view.
    fn image(&mut self, png: &[u8]) -> usize {
        let start = self.bin.len();
        self.bin.extend_from_slice(png);
        align4(&mut self.bin);
        self.views.push(json!({ "buffer": 0, "byteOffset": start, "byteLength": png.len() as u32 }));
        self.views.len() - 1
    }
}

/// What a buffer view holds: vertex attributes or indices.
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// Write the geometry of `meshes` and return the glTF nodes and the glTF meshes they show, one of each per
/// node key, in the order the keys first appear.
fn write_meshes(scene: &Scene3d, meshes: &[&Mesh], materials: &Materials, buffers: &mut Buffers) -> (Vec<Value>, Vec<Value>) {
    let names = node_names(scene);
    let mut node_order: Vec<String> = Vec::new();
    let mut node_meshes: HashMap<String, Vec<Value>> = HashMap::new();
    for (i, m) in meshes.iter().enumerate() {
        let name = names.get(i).cloned().unwrap_or_default();
        let mat_idx = *materials.index.get(&m.material).unwrap_or(&0);
        let uv_data = uv_for_mesh(m, scene);
        let acc_pos = buffers.positions(&m.positions);
        let acc_norm = buffers.normals(&m.normals);
        let acc_uv = buffers.uvs(&uv_data);
        let acc_idx = buffers.indices(&m.indices);
        let primitive = json!({
            "attributes": {
                "POSITION": acc_pos,
                "NORMAL": acc_norm,
                "TEXCOORD_0": acc_uv
            },
            "indices": acc_idx,
            "material": mat_idx
        });
        // Only a furnishing's parts and a cabinet's pulls share one node (a primitive each); every other mesh keeps a
        // node of its own, as before phase 14, even when it shares its name (a fixture of two materials).
        let key = if shares_a_node(&m.material) { name.clone() } else { format!("{name}{NODE_KEY_SEP}{i}") };
        if !node_meshes.contains_key(&key) {
            node_order.push(key.clone());
        }
        node_meshes.entry(key).or_default().push(primitive);
    }

    let shown = |key: &str| key.split(NODE_KEY_SEP).next().unwrap_or(key).to_string();
    let mut gltf_nodes: Vec<Value> = Vec::new();
    let mut gltf_meshes: Vec<Value> = Vec::new();
    for (i, key) in node_order.iter().enumerate() {
        gltf_meshes.push(json!({
            "name": shown(key),
            "primitives": node_meshes.get(key).cloned().unwrap_or_default()
        }));
        gltf_nodes.push(json!({
            "name": shown(key),
            "mesh": i as u32,
        }));
    }
    (gltf_nodes, gltf_meshes)
}

/// Build the JSON text plus the single binary buffer (with all views/accessors) for `scene`.
fn build_bin(scene: &Scene3d) -> (String, Vec<u8>) {
    let written_meshes: Vec<&Mesh> = scene.meshes.iter().filter(|m| !m.positions.is_empty()).collect();
    let pngs = Pngs::of(scene, &written_meshes);
    let materials = Materials::of(scene, &written_meshes, &pngs);
    let mut buffers = Buffers::default();
    let (gltf_nodes, gltf_meshes) = write_meshes(scene, &written_meshes, &materials, &mut buffers);

    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    for (name, file, mime) in &pngs.files {
        let view = buffers.image(file);
        images.push(json!({ "bufferView": view, "mimeType": mime, "name": name }));
        textures.push(json!({ "sampler": 0, "source": images.len() - 1, "name": name }));
    }

    let Buffers { bin, views: buffer_views, accessors } = buffers;
    let buffers: Vec<Value> = if bin.is_empty() { Vec::new() } else { vec![json!({ "byteLength": bin.len() as u32 })] };
    let (light_defs, light_nodes) = crate::glb_lights::punctual_lights(scene);
    let root = if written_meshes.is_empty() {
        Vec::new()
    } else {
        let mut children: Vec<u32> = (1..=gltf_nodes.len() as u32).collect();
        children.extend((0..light_nodes.len() as u32).map(|k| gltf_nodes.len() as u32 + 1 + k));
        vec![json!({
            "name": "arch3d-root",
            "rotation": [ROOT_ROTATION[0], ROOT_ROTATION[1], ROOT_ROTATION[2], ROOT_ROTATION[3]],
            "children": children,
        })]
    };
    let has_root = !root.is_empty();
    let all_nodes: Vec<Value> = root.into_iter().chain(gltf_nodes).chain(if has_root { light_nodes } else { Vec::new() }).collect();
    let scene_nodes: Vec<Value> = if written_meshes.is_empty() { Vec::new() } else { vec![json!(0)] };
    let mut value = json!({
        "asset": { "version": "2.0", "generator": "CADCraft arch3d" },
        "scene": 0,
        "scenes": [ { "name": "arch3d", "nodes": scene_nodes } ],
        "nodes": all_nodes,
        "meshes": gltf_meshes,
        "materials": materials.list,
        "buffers": buffers,
        "bufferViews": buffer_views,
        "accessors": accessors,
    });
    if crate::shows_a_frame(scene) {
        value["asset"]["extras"] = json!({ "note": cadcraft_arch::plan::framing::NOTICE });
    }
    if !pngs.files.is_empty() {
        value["samplers"] = json!([{ "magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497 }]);
        value["images"] = json!(images);
        value["textures"] = json!(textures);
    }
    if has_root {
        let mut all_names: Vec<String> = materials.extensions;
        if !light_defs.is_empty() {
            all_names.push("KHR_lights_punctual".to_string());
        }
        if !all_names.is_empty() {
            all_names.sort();
            all_names.dedup();
            value["extensionsUsed"] = Value::Array(all_names.iter().map(|n| Value::String(n.clone())).collect());
            if !light_defs.is_empty() {
                value["extensions"] = json!({ "KHR_lights_punctual": { "lights": light_defs } });
            }
        }
    }

    (json_string(value), bin)
}

/// Root node rotation: -90 degrees about X, the quaternion that turns the Z-up
/// arch3d scene into glTF's Y-up convention, mapping (x, y, z) to (x, z, -y).
/// Stored as (x, y, z, w); the angle is -π/2, so the axis (1,0,0) scaled by
/// sin(-π/4) ≈ -0.7071068 with w = cos(-π/4) ≈ 0.7071068.
const ROOT_ROTATION: [f64; 4] = [-std::f64::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f64::consts::FRAC_1_SQRT_2];

/// Matte reddish roof albedo, as a 0..=1 `f64` triple.
const ROOF_ALBEDO: [f64; 3] = [151.0 / 255.0, 84.0 / 255.0, 74.0 / 255.0];

/// Resolve a material name to a flat base colour via [`cadcraft_color`].
fn base_color_for(name: &str) -> Rgb {
    match name {
        "cabinet-box" => Rgb(222, 184, 135),   // Light wood tone
        "cabinet-front" => Rgb(205, 164, 115), // Slightly darker wood
        "counter" => Rgb(160, 160, 160),       // Stone grey
        "fixture-sink" | "fixture-lavatory" | "fixture-toilet" | "fixture-bathtub" | "fixture-shower" => Rgb(240, 240, 240), // White
        "fixture-range" | "fixture-refrigerator" | "fixture-dishwasher" => Rgb(192, 192, 192), // Stainless grey
        _ => {
            let c = Color::parse(name).unwrap_or(Color::ByLayer);
            c.resolve(Color::ByLayer, Color::ByLayer)
        }
    }
}

/// A glTF `baseColorFactor`: `base` multiplied channel-wise by `tint`, each channel kept inside
/// the 0..=1 range the spec requires. A material spec read from a hostile DXF can carry any
/// finite `f64` (a transparency past one makes the alpha negative), so the factor is clamped
/// rather than written out of range; a non-finite channel falls back to opaque white.
fn base_factor(base: [f32; 4], tint: [f32; 4]) -> [f64; 4] {
    let mut out = [1.0f64; 4];
    for i in 0..3 {
        let c = (base[i] * tint[i]) as f64;
        out[i] = if c.is_finite() { c.clamp(0.0, 1.0) } else { 1.0 };
    }
    let a = base[3] as f64;
    out[3] = if a.is_finite() { a.clamp(0.0, 1.0) } else { 1.0 };
    out
}

/// Linear 0..=1 RGBA of material `name`, as the GLB's base colour factor shows it (roof albedo,
/// glass at 0.35 alpha).
pub(crate) fn material_rgba(name: &str) -> [f64; 4] {
    if matches!(name, "roof" | "window-roof" | "roof-dormer") {
        return [ROOF_ALBEDO[0], ROOF_ALBEDO[1], ROOF_ALBEDO[2], 1.0];
    }
    let rgb = base_color_for(name);
    let alpha = if name.contains("glass") { 0.35 } else { 1.0 };
    [rgb.0 as f64 / 255.0, rgb.1 as f64 / 255.0, rgb.2 as f64 / 255.0, alpha]
}

/// Axis-aligned extents (min/max) of a set of `VEC3` vertices. NaN components are
/// skipped; an axis whose components are all NaN gets min = max = 0.
fn extents3(v: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    if v.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut any = [false; 3];
    for p in v {
        for i in 0..3 {
            if p[i].is_nan() {
                continue;
            }
            any[i] = true;
            if p[i] < min[i] {
                min[i] = p[i];
            }
            if p[i] > max[i] {
                max[i] = p[i];
            }
        }
    }
    for i in 0..3 {
        if !any[i] {
            min[i] = 0.0;
            max[i] = 0.0;
        }
    }
    (min, max)
}

/// Serialize a `Value` to a `String`. `serde_json::to_string` never fails for a
/// `Value`, so the fallback is defensive only.
fn json_string(v: Value) -> String {
    serde_json::to_string(&v).unwrap_or_default()
}

/// The parsed JSON chunk of the GLB for `scene` (shared by other modules' tests).
#[cfg(test)]
pub(crate) fn tests_json(scene: &Scene3d) -> Value {
    let bytes = write(scene);
    let len = bytes.get(12..16).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    bytes.get(20..20 + len).and_then(|j| serde_json::from_slice(j).ok()).unwrap_or_default()
}

/// A one-wall model with a duplex (el0) and a dimmer (el1) on it (shared by tests).
#[cfg(test)]
pub(crate) fn wired_model() -> cadcraft_doc::arch::ArchModel {
    use cadcraft_doc::arch::{ArchModel, ElectricalDevice, ElectricalKind, Level, Wall, WallSide};
    use cadcraft_geom::Vec2;
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, elevation: 0.0, ..Level::default() });
    let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), 0.2));
    m.push_electrical(ElectricalDevice { kind: ElectricalKind::Duplex, wall, side: WallSide::Left, offset: 1.5, ..Default::default() });
    m.push_electrical(ElectricalDevice { kind: ElectricalKind::Dimmer, wall, side: WallSide::Left, offset: 3.0, ..Default::default() });
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    use cadcraft_arch3d::{MaterialDef, Mesh, Scene3d};
    use cadcraft_doc::ArchId;
    use cadcraft_doc::arch::ImageRgba;
    use serde_json::Value;

    /// One triangle, one triangle's indices, and a known material/id.
    fn wall_mesh() -> Mesh {
        Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]].into(),
            normals: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]].into(),
            uvs: vec![[0.0, 0.0], [0.5, 0.0], [0.5, 0.5]].into(),
            indices: vec![0, 1, 2].into(),
            ..Mesh::new("wall", ArchId(1))
        }
    }

    #[test]
    fn window_roof_exports_with_the_roof_finish() {
        for f in Finish::ALL {
            let name = f.name();
            assert!(finish_of(&format!("roof-{name}")).is_some());
            assert_eq!(finish_of(&format!("window-roof-{name}")), finish_of(&format!("roof-{name}")));
        }
        assert_eq!(finish_of("window-roof"), None);
        assert_eq!(finish_of("window-roof-"), None);
        assert_eq!(finish_of("window-roof-nonsense"), None);
        assert_eq!(material_rgba("window-roof"), material_rgba("roof"));
    }

    #[test]
    fn new_opening_parts_keep_the_opening_node_names() {
        let materials = ["window-sash", "window-mullion", "window-seat", "window-headboard", "window-roof-shingles"];
        let mut scene = scene_with(0);
        for material in materials {
            let mut m = wall_mesh();
            m.material = material.to_string();
            m.object = ArchId(3);
            scene.meshes.push(m);
        }
        let mut roof = wall_mesh();
        roof.material = "roof-shingles".to_string();
        roof.object = ArchId(0);
        scene.meshes.push(roof);
        let mut expected: Vec<String> = materials.iter().map(|m| format!("{m}-o3")).collect();
        expected.push("roof-r0p0".to_string());
        assert_eq!(node_names(&scene), expected);
    }

    /// The `window-roof-` prefix is stripped like `roof-`, case-sensitively, and anything that is
    /// not a finish name stays `None`.
    #[test]
    fn window_roof_finish_prefix_is_case_sensitive_and_rejects_garbage() {
        assert_eq!(finish_of("window-roof-wood"), Some(Finish::Wood));
        for f in Finish::ALL {
            assert_eq!(finish_of(&format!("window-roof-{}", f.name())), finish_of(&format!("roof-{}", f.name())));
        }
        assert_eq!(finish_of("window-roof-Wood"), None);
        assert_eq!(finish_of("window-roof-WOOD"), None);
        assert_eq!(finish_of("Window-roof-wood"), None);
        assert_eq!(finish_of("window-roof- roof-wood"), None);
        assert_eq!(finish_of("window-roof-shingles-shingles"), None);
        assert_eq!(finish_of(""), None);
        assert_eq!(finish_of("-"), None);
        assert_eq!(finish_of("window-roof"), None);
    }

    /// A bay roof with no finish keeps the opening-node fallback (no roof-plane number), and a
    /// finished bay roof does too.
    #[test]
    fn window_roof_node_names_keep_the_opening_suffix() {
        let scene = p17_scene(&[("window-roof", 3), ("window-roof-shingles", 4)]);
        assert_eq!(node_names(&scene), ["window-roof-o3", "window-roof-shingles-o4"]);
    }

    /// A plain `window-roof` takes the house roof's albedo and its roughness, stays opaque and
    /// embeds no image.
    #[test]
    fn window_roof_writes_the_roof_albedo_without_images() {
        let scene = p17_scene(&[("window-roof", 3), ("roof", 3)]);
        let json = glb_json_chunk(&write(&scene));
        let mats = json["materials"].as_array().unwrap();
        let bay = mats.iter().find(|m| m["name"] == "window-roof").unwrap();
        let house = mats.iter().find(|m| m["name"] == "roof").unwrap();
        assert_eq!(bay["pbrMetallicRoughness"]["baseColorFactor"], house["pbrMetallicRoughness"]["baseColorFactor"]);
        assert_eq!(bay["pbrMetallicRoughness"]["roughnessFactor"].as_f64().unwrap(), 0.9);
        assert!(bay.get("alphaMode").is_none());
        assert!(json.get("images").is_none(), "a plain roof embeds no image");
        assert_eq!(material_rgba("window-roof"), material_rgba("roof"));
        assert_eq!(material_rgba("window-roof")[3], 1.0);
    }

    /// A finished bay roof embeds the finish's base colour and normal maps like the house roof,
    /// and keeps its opening node name.
    #[test]
    fn finished_window_roof_embeds_the_finish_textures() {
        let scene = p17_scene(&[("window-roof-shingles", 3)]);
        let bytes = write(&scene);
        assert_eq!(node_names(&scene), ["window-roof-shingles-o3"]);
        let json = glb_json_chunk(&bytes);
        let names: Vec<&str> = json["images"].as_array().unwrap().iter().filter_map(|i| i["name"].as_str()).collect();
        assert!(names.contains(&"shingles") && names.contains(&"shingles-normal"), "{names:?}");
        let mat = json["materials"].as_array().unwrap().iter().find(|m| m["name"] == "window-roof-shingles").unwrap();
        let base = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().unwrap() as usize;
        let norm = mat["normalTexture"]["index"].as_u64().unwrap() as usize;
        assert_eq!(names[base], "shingles");
        assert_eq!(names[norm], "shingles-normal");
        assert_eq!(mat["pbrMetallicRoughness"]["roughnessFactor"].as_f64().unwrap(), 0.95);
        assert_eq!(mat["pbrMetallicRoughness"]["baseColorFactor"], json!([1.0, 1.0, 1.0, 1.0]));
    }

    /// NaN and huge positions on a bay-roof mesh leave finite, ordered accessor extents.
    #[test]
    fn window_roof_with_hostile_positions_keeps_valid_extents() {
        let mut scene = p17_scene(&[("window-roof", 3)]);
        scene.meshes[0].positions[0][0] = f32::NAN;
        scene.meshes[0].positions[1][2] = 1e10;
        let json = glb_json_chunk(&write(&scene));
        let pos = &json["accessors"][0];
        let min = pos["min"].as_array().unwrap();
        let max = pos["max"].as_array().unwrap();
        for i in 0..3 {
            let (lo, hi) = (min[i].as_f64().unwrap(), max[i].as_f64().unwrap());
            assert!(lo.is_finite() && hi.is_finite(), "axis {i}: {lo} / {hi}");
            assert!(lo <= hi, "axis {i}: min > max");
        }
    }

    /// A bay roof with no vertices is skipped like every other empty mesh, and its finish's image
    /// is then not written at all.
    #[test]
    fn empty_window_roof_mesh_is_skipped() {
        let mut scene = p17_scene(&[("window-roof-shingles", 3)]);
        scene.meshes[0].positions.clear();
        assert_eq!(node_names(&scene), Vec::<String>::new());
        let json = glb_json_chunk(&write(&scene));
        assert_eq!(json["meshes"].as_array().unwrap().len(), 0);
        assert!(json.get("images").is_none());
    }

    /// Exports of a scene with a finished and an unfinished bay roof are byte-identical.
    #[test]
    fn window_roof_glb_is_byte_deterministic() {
        let scene = p17_scene(&[("window-roof-shingles", 3), ("window-roof", 3), ("window-roof-shingles", 3)]);
        assert_eq!(write(&scene), write(&scene));
    }

    #[test]
    #[test]
    fn paint_node_names_for_countertop_and_backsplash() {
        assert_eq!(paint_node_name("paint:terrain/t0", ArchId(0)), "terrain");
        assert_eq!(paint_node_name("paint:terrain/tm3", ArchId(3)), "path-tm3");
        assert_eq!(paint_node_name("paint:countertop/ct3", ArchId(3)), "countertop-ct3");
        assert_eq!(paint_node_name("paint:backsplash/bs2", ArchId(2)), "backsplash-bs2");
    }

    fn scene_with(walls: usize) -> Scene3d {
        Scene3d {
            meshes: (0..walls)
                .map(|i| {
                    let mut m = wall_mesh();
                    m.object = ArchId((i + 1) as u32);
                    m
                })
                .collect(),
            ..Default::default()
        }
    }

    /// A roof scene: two roof planes, a fascia and a soffit, all on roof 0.
    fn scene_with_roof() -> Scene3d {
        let mut scene = scene_with(0);
        scene.meshes.extend(["roof", "roof", "fascia", "soffit"].iter().map(|material| {
            let mut m = wall_mesh();
            m.material = material.to_string();
            m.object = ArchId(0);
            m
        }));
        scene
    }

    /// Parse the JSON chunk of a GLB byte slice.
    fn glb_json(bytes: &[u8], offset: usize, len: usize) -> Value {
        serde_json::from_slice(&bytes[offset..offset + len]).unwrap_or_default()
    }

    /// The root node of the scene, if any (present only when there is a mesh).
    fn root_node(json: &Value) -> Option<&Value> {
        json["nodes"].as_array()?.first()
    }

    /// Read the JSON chunk of a GLB byte slice and parse it.
    fn glb_json_chunk(bytes: &[u8]) -> Value {
        let json_len = le32(bytes, 12) as usize;
        glb_json(bytes, 20, json_len)
    }

    /// A little-endian `u32` stored at byte offset `off` (4 bytes, LE).
    fn le32(bytes: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    }

    #[test]
    fn glb_header_and_chunk_layout_are_valid() {
        let bytes = write(&scene_with(1));
        assert_eq!(&bytes[0..4], b"glTF");
        assert_eq!(&bytes[4..8], &[0x02, 0x00, 0x00, 0x00]);
        let total = le32(&bytes, 8);
        assert_eq!(total as usize, bytes.len());

        let json_len = le32(&bytes, 12) as usize;
        assert_eq!(le32(&bytes, 16), 0x4E4F534A);
        let json_pad = (4 - json_len % 4) % 4;
        let bin_start = 12 + 8 + json_len + json_pad;
        assert_eq!(bin_start % 4, 0);
        let bin_len = le32(&bytes, bin_start) as usize;
        assert_eq!(le32(&bytes, bin_start + 4), 0x004E4942);
        let bin_pad = (4 - bin_len % 4) % 4;
        assert_eq!(bytes.len(), bin_start + 8 + bin_len + bin_pad);
    }

    #[test]
    fn glb_json_chunk_parses_and_has_one_mesh_per_wall() {
        let bytes = write(&scene_with(3));
        let json = glb_json_chunk(&bytes);
        match &json["meshes"] {
            Value::Array(m) => {
                assert_eq!(m.len(), 3);
                for i in 0..3 {
                    assert_eq!(m[i]["name"], format!("wall-w{}", i + 1));
                }
            }
            _ => panic!("json['meshes'] is not an array"),
        }
    }

    #[test]
    fn glb_accessor_min_max_match_the_geometry() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        let pos = &json["accessors"][0];
        match &pos["min"] {
            Value::Array(a) => {
                assert_eq!(a.len(), 3);
                assert_eq!(a[0].as_f64().unwrap_or(f64::NAN), 0.0);
                assert_eq!(a[1].as_f64().unwrap_or(f64::NAN), 0.0);
                assert_eq!(a[2].as_f64().unwrap_or(f64::NAN), 0.0);
            }
            _ => panic!("min is not an array"),
        }
        match &pos["max"] {
            Value::Array(a) => {
                assert_eq!(a.len(), 3);
                assert_eq!(a[0].as_f64().unwrap_or(f64::NAN), 1.0);
                assert_eq!(a[1].as_f64().unwrap_or(f64::NAN), 0.0);
                assert_eq!(a[2].as_f64().unwrap_or(f64::NAN), 1.0);
            }
            _ => panic!("max is not an array"),
        }
    }

    #[test]
    fn glb_indices_count_is_a_multiple_of_three() {
        let bytes = write(&scene_with(2));
        let json = glb_json_chunk(&bytes);
        match &json["accessors"] {
            Value::Array(accs) => {
                for acc in accs {
                    if let Some(t) = acc["type"].as_str()
                        && t == "SCALAR"
                    {
                        match acc["count"].as_u64() {
                            Some(count) => assert!(count % 3 == 0, "indices count {count} is not a multiple of 3"),
                            _ => panic!("no count on SCALAR accessor"),
                        }
                    }
                }
            }
            _ => panic!("accessors is not an array"),
        }
    }

    fn finished(material: &str, id: u32) -> Mesh {
        let mut m = wall_mesh();
        m.material = material.into();
        m.object = ArchId(id);
        m
    }

    #[test]
    fn glb_embeds_one_png_per_finish_used() {
        let mut scene = scene_with(0);
        scene.meshes = vec![finished("wall-brick", 1), finished("wall-brick", 2), finished("roof-shingles", 0), finished("floor-wood", 3)];
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let images = json["images"].as_array().unwrap();
        let names: Vec<&str> = images.iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["shingles", "shingles-normal", "brick", "brick-normal", "wood", "wood-normal"]);
        let json_len = le32(&bytes, 12) as usize;
        let bin = 20 + json_len + 8;
        for (i, img) in images.iter().enumerate() {
            assert_eq!(img["mimeType"], "image/png");
            let bv = &json["bufferViews"][img["bufferView"].as_u64().unwrap() as usize];
            assert!(bv.get("target").is_none() && bv.get("byteStride").is_none());
            let off = bv["byteOffset"].as_u64().unwrap() as usize;
            assert_eq!(off % 4, 0);
            assert_eq!(&bytes[bin + off..bin + off + 8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
            assert_eq!(json["textures"][i]["source"], i as u64);
            assert_eq!(json["textures"][i]["sampler"], 0);
        }
        assert_eq!(json["samplers"][0]["minFilter"], 9987);
        assert_eq!(json["samplers"][0]["wrapS"], 10497);
        assert_eq!(write(&scene), bytes);
    }

    #[test]
    fn finished_material_uses_its_texture() {
        let mut scene = scene_with(0);
        scene.meshes = vec![finished("wall-brick", 1), finished("roof-shingles", 0)];
        let json = glb_json_chunk(&write(&scene));
        let mats = json["materials"].as_array().unwrap();
        let brick = mats.iter().find(|m| m["name"] == "wall-brick").unwrap();
        let pbr = &brick["pbrMetallicRoughness"];
        assert_eq!(pbr["baseColorTexture"]["index"], 2);
        assert_eq!(pbr["baseColorFactor"], json!([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(pbr["metallicFactor"].as_f64().unwrap(), 0.0);
        assert_eq!(pbr["roughnessFactor"].as_f64().unwrap(), 0.9);
        let roof = mats.iter().find(|m| m["name"] == "roof-shingles").unwrap();
        assert_eq!(roof["pbrMetallicRoughness"]["baseColorTexture"]["index"], 0);
        assert_eq!(roof["pbrMetallicRoughness"]["roughnessFactor"].as_f64().unwrap(), 0.95);
        let uv = json["accessors"].as_array().unwrap().iter().find(|a| a["type"] == "VEC2").unwrap();
        assert_eq!(uv["max"], json!([0.5, 0.5]));
    }

    #[test]
    fn deck_boards_carry_the_wood_texture() {
        let mut scene = scene_with(0);
        scene.meshes = vec![finished("deck", 4), finished("deck-joist", 4)];
        let json = glb_json_chunk(&write(&scene));
        let names: Vec<&str> = json["images"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["wood", "wood-normal"]);
        let mats = json["materials"].as_array().unwrap();
        let deck = &mats.iter().find(|m| m["name"] == "deck").unwrap()["pbrMetallicRoughness"];
        assert_eq!(deck["baseColorTexture"]["index"], 0);
        assert_eq!(deck["roughnessFactor"].as_f64().unwrap(), 0.5);
        let joist = &mats.iter().find(|m| m["name"] == "deck-joist").unwrap()["pbrMetallicRoughness"];
        assert!(joist.get("baseColorTexture").is_none());
        assert_eq!(node_names(&scene), ["deck-r4", "deck-r4-joists"]);
    }

    #[test]
    fn normal_texture_for_brick_and_item_materials() {
        let mut scene = Scene3d::default();
        let mut brick = wall_mesh();
        brick.material = "wall-brick".to_string();
        brick.object = ArchId(1);
        scene.materials.insert(
            "wall-brick".to_string(),
            MaterialDef {
                base_color: [1.0; 4],
                texture: Some("finish:brick".to_string()),
                normal_texture: Some("finish:brick:normal".to_string()),
                normal_scale: 1.5,
                ..Default::default()
            },
        );
        scene.textures.insert("finish:brick".to_string(), ImageRgba { width: 8, height: 8, rgba: vec![255; 8 * 8 * 4], ..Default::default() });
        scene.textures.insert("finish:brick:normal".to_string(), ImageRgba { width: 8, height: 8, rgba: vec![128; 8 * 8 * 4], ..Default::default() });

        let mut item = wall_mesh();
        item.material = "paint:room/r0/floor".to_string();
        item.object = ArchId(2);
        scene.materials.insert(
            "paint:room/r0/floor".to_string(),
            MaterialDef {
                base_color: [1.0; 4],
                texture: Some("item:test-mat".to_string()),
                normal_texture: Some("test-mat:normal".to_string()),
                normal_scale: 1.0,
                ..Default::default()
            },
        );
        scene.textures.insert("item:test-mat".to_string(), ImageRgba { width: 8, height: 8, rgba: vec![200; 8 * 8 * 4], ..Default::default() });
        scene.textures.insert("test-mat:normal".to_string(), ImageRgba { width: 8, height: 8, rgba: vec![64; 8 * 8 * 4], ..Default::default() });
        scene.meshes = vec![brick, item];

        let json = glb_json_chunk(&write(&scene));
        let names: Vec<&str> = json["images"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
        assert!(names.starts_with(&["brick", "brick-normal"]));
        assert!(names.contains(&"test-mat"));
        assert!(names.contains(&"test-mat-normal"));
        let brick_mat = json["materials"].as_array().unwrap().iter().find(|m| m["name"] == "wall-brick").unwrap();
        assert_eq!(brick_mat["normalTexture"]["index"], 1);
        assert_eq!(brick_mat["normalTexture"]["scale"], 1.5);
        let item_mat = json["materials"].as_array().unwrap().iter().find(|m| m["name"] == "paint:room/r0/floor").unwrap();
        assert_eq!(item_mat["normalTexture"]["index"], 3);
        assert_eq!(item_mat["normalTexture"].get("scale"), None);
    }

    #[test]
    fn glb_without_finishes_has_no_images() {
        let json = glb_json_chunk(&write(&scene_with_roof()));
        assert!(json.get("images").is_none() && json.get("textures").is_none() && json.get("samplers").is_none());
    }

    #[test]
    fn exterior_face_node_is_named_wall_exterior() {
        let mut scene = scene_with(0);
        scene.meshes = vec![finished("wall-siding", 4), finished("roof-wood", 2), finished("roof-wood", 2), finished("floor-wood", 5)];
        assert_eq!(node_names(&scene), ["wall-w4-exterior", "roof-r2p0", "roof-r2p1", "floor-r5"]);
    }

    #[test]
    fn electrical_plate_materials_reach_the_glb() {
        let scene = Scene3d::build(&wired_model());
        let json = glb_json_chunk(&write(&scene));
        let materials = json["materials"].as_array().cloned().unwrap_or_default();
        let is_plate = |m: &Value| m["name"].as_str().is_some_and(|n| n.starts_with("electrical:"));
        let plates: Vec<&str> = materials.iter().filter(|m| is_plate(m)).filter_map(|m| m["name"].as_str()).collect();
        assert_eq!(plates, ["electrical:duplex", "electrical:dimmer"]);
        for m in materials.iter().filter(|m| is_plate(m)) {
            let f = m["pbrMetallicRoughness"]["baseColorFactor"].as_array().cloned().unwrap_or_default();
            assert_eq!(f.len(), 4);
            assert!(f.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)));
        }
        let meshes = json["meshes"].as_array().cloned().unwrap_or_default();
        for (node, mat) in [("electrical-el0", "electrical:duplex"), ("electrical-el1", "electrical:dimmer")] {
            let want = materials.iter().position(|m| m["name"] == mat);
            assert!(want.is_some(), "{mat} missing");
            let referenced = json["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|n| n["name"] == node)
                .filter_map(|n| n["mesh"].as_u64())
                .filter_map(|i| meshes.get(i as usize))
                .flat_map(|m| m["primitives"].as_array().cloned().unwrap_or_default())
                .any(|p| p["material"].as_u64().map(|i| i as usize) == want);
            assert!(referenced, "{node} does not reference {mat}");
        }
    }

    #[test]
    fn node_names_unknown_material() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "unknown-material".into();
            m.object = ArchId(5);
            m
        });
        let names = node_names(&scene);
        assert_eq!(names, ["unknown-material-o5"]);
    }

    #[test]
    fn node_names_for_soffits_foundations_footings_slabs_stack_layers_and_wall_rises() {
        let mesh = |material: &str, object: u32| {
            let mut m = wall_mesh();
            m.material = material.to_string();
            m.object = ArchId(object);
            m
        };
        let scene = Scene3d {
            meshes: vec![
                mesh("wall", 4),
                mesh("wall", 4),
                mesh("wall", 0),
                mesh("soffit-box", 0),
                mesh("soffit-box:paint", 1),
                mesh("foundation", 0),
                mesh("foundation", 0),
                mesh("footing", 0),
                mesh("footing", 0),
                mesh("foundation", 1),
                mesh("slab", 3),
                mesh("ceiling-layer", 2),
            ],
            ..Scene3d::default()
        };
        assert_eq!(
            node_names(&scene),
            [
                "wall-w4",
                "wall-w4-rise",
                "wall-w0",
                "soffit-sf0",
                "soffit-sf1",
                "foundation-fd0-0",
                "foundation-fd0-1",
                "footing-fd0-0",
                "footing-fd0-1",
                "foundation-fd1-0",
                "slab-r3",
                "ceiling-r2-layer"
            ]
        );
    }

    fn p17_scene(materials: &[(&str, u32)]) -> Scene3d {
        let meshes = materials
            .iter()
            .map(|&(material, object)| {
                let mut m = wall_mesh();
                m.material = material.to_string();
                m.object = ArchId(object);
                m
            })
            .collect();
        Scene3d { meshes, ..Scene3d::default() }
    }

    #[test]
    fn node_names_for_phase18_meshes() {
        let scene = p17_scene(&[
            ("molding-room-base-2", 5),
            ("molding-room-crown-2", 5),
            ("molding-line", 6),
            ("countertop", 7),
            ("countertop-waterfall", 7),
            ("backsplash", 8),
            ("glass-wall", 9),
            ("niche-back:o3", 9),
            ("cabinet-crown", 10),
            ("cabinet-lightrail", 10),
            ("cabinet-frame", 10),
            ("cabinet-shelves", 10),
            ("cabinet-appliance", 10),
            ("cabinet-box", 11),
            ("cabinet-front", 11),
        ]);
        assert_eq!(
            node_names(&scene),
            [
                "molding-r5-base-2",
                "molding-r5-crown-2",
                "molding-ml6",
                "countertop-ct7",
                "countertop-ct7-waterfall",
                "backsplash-bs8",
                "wall-w9-glass",
                "wall-w9-niche-o3",
                "cabinet-cb10-crown",
                "cabinet-cb10-lightrail",
                "cabinet-cb10-frame",
                "cabinet-cb10-shelves",
                "cabinet-cb10-appliance",
                "cabinet-cb11",
                "cabinet-cb11-front",
            ]
        );
    }

    #[test]
    fn node_names_for_phase17_materials() {
        let scene = p17_scene(&[
            ("stair-tread", 2),
            ("stair-riser", 2),
            ("stair-landing", 2),
            ("stair", 2),
            ("railing-post", 3),
            ("railing-rail", 3),
            ("railing", 3),
            ("deck", 4),
            ("deck-ledger", 4),
            ("deck-joist", 4),
            ("deck-rim", 4),
            ("deck-beam", 4),
            ("deck-post", 4),
            ("deck-footing", 4),
            ("window-grille", 5),
            ("window-sill-left", 5),
            ("door-casing-left", 6),
        ]);
        assert_eq!(
            node_names(&scene),
            [
                "stair-s2",
                "stair-s2",
                "stair-s2",
                "stair-s2",
                "railing-ra3",
                "railing-ra3",
                "railing-ra3",
                "deck-r4",
                "deck-r4-ledger",
                "deck-r4-joists",
                "deck-r4-rims",
                "deck-r4-beams",
                "deck-r4-posts",
                "deck-r4-piers",
                "window-grille-o5",
                "window-sill-left-o5",
                "door-casing-left-o6"
            ]
        );
    }

    #[test]
    fn phase17_parts_share_one_node() {
        let scene = p17_scene(&[
            ("stair-tread", 0),
            ("stair-riser", 0),
            ("railing-post", 1),
            ("deck-joist", 2),
            ("deck-joist", 2),
            ("stair", 0),
            ("stair", 0),
            ("deck", 2),
        ]);
        let json = tests_json(&scene);
        let nodes: Vec<&str> = json["nodes"].as_array().map(|a| a.iter().filter_map(|n| n["name"].as_str()).collect()).unwrap_or_default();
        let count = |n: &str| nodes.iter().filter(|&&x| x == n).count();
        assert_eq!(count("stair-s0"), 3, "{nodes:?}"); // one shared node + two legacy nodes
        assert_eq!(count("railing-ra1"), 1);
        assert_eq!(count("deck-r2-joists"), 1);
        assert_eq!(count("deck-r2"), 1);
        for m in ["stair-tread", "railing-rail", "deck-footing", "deck-post"] {
            assert!(shares_a_node(m), "{m}");
        }
        for m in ["stair", "railing", "deck", "wall", "window-grille"] {
            assert!(!shares_a_node(m), "{m}");
        }
    }

    #[test]
    fn glb_nodes_are_named_electrical_el() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![
            {
                let mut m = wall_mesh();
                m.material = "electrical:duplex".to_string();
                m.object = ArchId(0);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "electrical:gfci".to_string();
                m.object = ArchId(3);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "electrical:dimmer".to_string();
                m.object = ArchId(7);
                m
            },
        ];
        let names = node_names(&scene);
        assert_eq!(names, ["electrical-el0", "electrical-el3", "electrical-el7"]);
        assert!(names.iter().all(|n| !n.contains(':')));
    }

    #[test]
    fn glb_electrical_all_kinds_named() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![
            {
                let mut m = wall_mesh();
                m.material = "electrical:duplex".to_string();
                m.object = ArchId(0);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "electrical:gfci".to_string();
                m.object = ArchId(1);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "electrical:dimmer".to_string();
                m.object = ArchId(2);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "electrical:single-pole".to_string();
                m.object = ArchId(3);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "electrical:three-way".to_string();
                m.object = ArchId(4);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "electrical:240v".to_string();
                m.object = ArchId(5);
                m
            },
        ];
        let names = node_names(&scene);
        assert_eq!(names, ["electrical-el0", "electrical-el1", "electrical-el2", "electrical-el3", "electrical-el4", "electrical-el5",]);
        assert!(names.iter().all(|n| n.starts_with("electrical-el")));
        assert!(names.iter().all(|n| !n.contains(':')));
    }

    #[test]
    fn glb_electrical_large_id() {
        let mut scene = Scene3d::default();
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:duplex".to_string();
            m.object = ArchId(65535);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:dimmer".to_string();
            m.object = ArchId(1048576);
            m
        });
        let names = node_names(&scene);
        assert_eq!(names, ["electrical-el65535", "electrical-el1048576"]);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert!(node_names.contains(&"electrical-el65535".to_string()));
        assert!(node_names.contains(&"electrical-el1048576".to_string()));
    }

    #[test]
    fn glb_electrical_deterministic() {
        let scene = Scene3d::build(&wired_model());
        let a = write(&scene);
        let b = write(&scene);
        assert_eq!(a, b);
    }

    #[test]
    fn glb_electrical_empty_mesh_skipped() {
        let mut scene = Scene3d::default();
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:duplex".to_string();
            m.object = ArchId(1);
            m.positions.clear();
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:gfci".to_string();
            m.object = ArchId(2);
            m
        });
        let names = node_names(&scene);
        assert_eq!(names, ["electrical-el2"]);
    }

    #[test]
    fn glb_electrical_prefix_only_and_no_colon() {
        let mut scene = Scene3d::default();
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:".to_string();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical".to_string();
            m.object = ArchId(2);
            m
        });
        let names = node_names(&scene);
        assert_eq!(names, ["electrical-el1", "electrical-o2"]);
    }

    #[test]
    fn glb_electrical_scene_order_preserved() {
        let mut scene = Scene3d::default();
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:dimmer".to_string();
            m.object = ArchId(5);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:duplex".to_string();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:gfci".to_string();
            m.object = ArchId(3);
            m
        });
        let names = node_names(&scene);
        assert_eq!(names, ["electrical-el5", "electrical-el1", "electrical-el3"]);
    }

    #[test]
    fn glb_electrical_with_nan_and_huge_positions() {
        let mut scene = Scene3d::default();
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:duplex".to_string();
            m.object = ArchId(1);
            m.positions[0][0] = f32::NAN;
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "electrical:gfci".to_string();
            m.object = ArchId(2);
            m.positions[0][0] = 1e10;
            m
        });
        let names = node_names(&scene);
        assert_eq!(names, ["electrical-el1", "electrical-el2"]);
    }

    #[test]
    fn glb_is_byte_deterministic() {
        let a = write(&scene_with(2));
        let b = write(&scene_with(2));
        assert_eq!(a, b);
    }

    #[test]
    fn glb_chunk_header_is_length_then_type() {
        let bytes = write(&scene_with(1));
        let json_len = le32(&bytes, 12);
        assert_eq!(le32(&bytes, 16), 0x4E4F534A);
        let json_pad = (4 - json_len as usize % 4) % 4;
        let bin_start = 12 + 8 + json_len as usize + json_pad;
        let _bin_len = le32(&bytes, bin_start);
        assert_eq!(le32(&bytes, bin_start + 4), 0x004E4942);
    }

    #[test]
    fn glb_buffers_use_byte_length() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        assert!(json["buffers"][0].get("byteLength").is_some());
        assert!(json["buffers"][0].get("offset").is_none());
        assert!(json["buffers"][0].get("length").is_none());
    }

    #[test]
    fn glb_buffer_views_use_byte_offset_and_length() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        for bv in json["bufferViews"].as_array().unwrap() {
            assert!(bv.get("byteOffset").is_some());
            assert!(bv.get("byteLength").is_some());
            assert!(bv.get("target").is_some());
            assert!(bv.get("offset").is_none());
            assert!(bv.get("length").is_none());
            assert!(bv.get("viewType").is_none());
        }
    }

    #[test]
    fn glb_accessors_reference_buffer_views() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        for acc in json["accessors"].as_array().unwrap() {
            assert!(acc.get("bufferView").is_some());
            assert!(acc.get("byteOffset").is_some());
            assert!(acc.get("buffer").is_none());
            assert!(acc.get("offset").is_none());
        }
    }

    #[test]
    fn glb_asset_declares_version_2_0() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        assert_eq!(json["asset"]["version"], "2.0");
        assert_eq!(json["asset"]["generator"], "CADCraft arch3d");
    }

    #[test]
    fn glb_json_chunk_is_space_padded() {
        let bytes = write(&scene_with(1));
        let json_len = le32(&bytes, 12) as usize;
        let json_pad = (4 - json_len % 4) % 4;
        for i in 0..json_pad {
            assert_eq!(bytes[20 + json_len + i], 0x20);
        }
    }

    #[test]
    fn empty_scene_writes_a_valid_empty_glb() {
        let scene = Scene3d::default();
        let bytes = write(&scene);
        assert_eq!(&bytes[0..4], b"glTF");
        assert_eq!(&bytes[4..8], &[0x02, 0x00, 0x00, 0x00]);
        let total = le32(&bytes, 8);
        assert_eq!(total as usize, bytes.len());
        let json = glb_json_chunk(&bytes);
        assert_eq!(json["meshes"].as_array().map(|a| a.len()), Some(0));
        assert_eq!(json["scenes"][0]["nodes"].as_array().map(|a| a.len()), Some(0));
        // No root node when the scene is empty.
        assert_eq!(json["nodes"].as_array().map(|a| a.len()), Some(0));
        let json_len = le32(&bytes, 12) as usize;
        let json_pad = (4 - json_len % 4) % 4;
        let bin_start = 12 + 8 + json_len + json_pad;
        assert_eq!(le32(&bytes, bin_start + 4), 0x004E4942);
        assert_eq!(bytes.len(), bin_start + 8);
    }

    #[test]
    fn glb_wall_names_are_unchanged() {
        let scene = scene_with(3);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let meshes = json["meshes"].as_array().unwrap();
        assert_eq!(meshes[0]["name"], "wall-w1");
        assert_eq!(meshes[1]["name"], "wall-w2");
        assert_eq!(meshes[2]["name"], "wall-w3");
    }

    #[test]
    fn one_node_per_furnishing_with_a_primitive_per_part() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![
            {
                let mut m = wall_mesh();
                m.material = "sym:thing:0".to_string();
                m.object = ArchId(1);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "sym:thing:1".to_string();
                m.object = ArchId(1);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "sym:other:0".to_string();
                m.object = ArchId(2);
                m
            },
        ];
        let json = glb_json_chunk(&write(&scene));
        let mesh_names: Vec<&str> = json["meshes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
        assert!(mesh_names.contains(&"furnishing-f1"));
        assert!(mesh_names.contains(&"furnishing-f2"));
        let f1 = json["meshes"].as_array().unwrap().iter().find(|m| m["name"] == "furnishing-f1").unwrap();
        assert_eq!(f1["primitives"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn only_furnishings_and_pulls_share_a_node() {
        // A fixture of two materials was two nodes before phase 14 (the OBJ groups match them); it stays two.
        let mut scene = Scene3d::default();
        scene.meshes = ["fixture-chrome", "fixture-ceramic", "pull:bar", "pull:bar"]
            .iter()
            .map(|mat| {
                let mut m = wall_mesh();
                m.material = (*mat).to_string();
                m.object = ArchId(3);
                m
            })
            .collect();
        let json = glb_json_chunk(&write(&scene));
        let names: Vec<&str> = json["nodes"].as_array().unwrap().iter().filter_map(|n| n["name"].as_str()).collect();
        assert_eq!(names.iter().filter(|n| **n == "fixture-fx3").count(), 2, "{names:?}");
        assert_eq!(names.iter().filter(|n| **n == "cabinet-cb3-pull").count(), 1, "{names:?}");
    }

    #[test]
    fn cabinet_pulls_are_one_node() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![
            {
                let mut m = wall_mesh();
                m.material = "pull:bar:0".to_string();
                m.object = ArchId(7);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "paint:cabinet/cb7/pull".to_string();
                m.object = ArchId(7);
                m
            },
        ];
        let json = glb_json_chunk(&write(&scene));
        let names: Vec<&str> = json["meshes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"cabinet-cb7-pull"));
        assert_eq!(names.iter().filter(|n| **n == "cabinet-cb7-pull").count(), 1);
    }

    #[test]
    fn painted_wall_sides_are_named_nodes() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![
            {
                let mut m = wall_mesh();
                m.material = "paint:wall/w3/left".to_string();
                m.object = ArchId(3);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "paint:wall/w3/right".to_string();
                m.object = ArchId(3);
                m
            },
        ];
        let json = glb_json_chunk(&write(&scene));
        let names: Vec<&str> = json["meshes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"wall-w3-left"));
        assert!(names.contains(&"wall-w3-right"));
    }

    #[test]
    fn symbol_textures_embed_once_as_png() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![
            {
                let mut m = wall_mesh();
                m.material = "sym:demo:0".to_string();
                m.object = ArchId(9);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "sym:demo:1".to_string();
                m.object = ArchId(9);
                m
            },
        ];
        scene.materials.insert("sym:demo:0".to_string(), MaterialDef { texture: Some("sym:demo:t0".to_string()), ..Default::default() });
        scene.materials.insert("sym:demo:1".to_string(), MaterialDef { texture: Some("sym:demo:t0".to_string()), ..Default::default() });
        let mut rgba = vec![0_u8; 2 * 2 * 4];
        for p in rgba.chunks_exact_mut(4) {
            p[3] = 255;
        }
        scene.textures.insert("sym:demo:t0".to_string(), ImageRgba { width: 2, height: 2, rgba, ..Default::default() });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let image_names: Vec<&str> = json["images"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(image_names, ["sym-demo-t0"]);
    }

    #[test]
    fn paint_tints_reach_base_color_factor() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![{
            let mut m = wall_mesh();
            m.material = "paint:wall/w4/left".to_string();
            m.object = ArchId(4);
            m
        }];
        let tint = [0x20, 0x40, 0x80];
        scene
            .materials
            .insert("paint:wall/w4/left".to_string(), MaterialDef { base_color: [0.38, 0.46, 0.62, 1.0], tint: Some(tint), ..Default::default() });
        let json = glb_json_chunk(&write(&scene));
        let factor = &json["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"];
        let values = factor.as_array().unwrap();
        assert!((values[0].as_f64().unwrap() - 0.38).abs() < 1e-6);
        assert!((values[1].as_f64().unwrap() - 0.46).abs() < 1e-6);
        assert!((values[2].as_f64().unwrap() - 0.62).abs() < 1e-6);
        assert!((values[3].as_f64().unwrap() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn unpainted_scenes_write_the_same_glb() {
        let scene = scene_with(2);
        let a = write(&scene);
        let b = write(&scene);
        assert_eq!(a, b);
    }

    #[test]
    fn glb_names_opening_meshes_by_component() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "glass".into();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "frame".into();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "leaf".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "casing".into();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "sill".into();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "header".into();
            m.object = ArchId(0);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let meshes = json["meshes"].as_array().unwrap();
        assert_eq!(meshes[0]["name"], "glass-o2");
        assert_eq!(meshes[1]["name"], "frame-o0");
        assert_eq!(meshes[2]["name"], "leaf-o1");
        assert_eq!(meshes[3]["name"], "casing-o2");
        assert_eq!(meshes[4]["name"], "sill-o2");
        assert_eq!(meshes[5]["name"], "header-o0");
    }

    #[test]
    fn glb_glass_material_blends() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "glass".into();
            m.object = ArchId(2);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mat = &json["materials"][0];
        let pbr = &mat["pbrMetallicRoughness"];
        let base = &pbr["baseColorFactor"];
        assert_eq!(base[3].as_f64().unwrap(), 0.35);
        assert_eq!(pbr["metallicFactor"].as_f64().unwrap(), 0.0);
        assert_eq!(pbr["roughnessFactor"].as_f64().unwrap(), 0.05);
        assert_eq!(mat["alphaMode"], "BLEND");
    }

    #[test]
    fn glb_is_byte_deterministic_with_openings() {
        let mut scene = scene_with(2);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "glass".into();
            m.object = ArchId(5);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "frame".into();
            m.object = ArchId(3);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "leaf".into();
            m.object = ArchId(4);
            m
        });
        let a = write(&scene);
        let b = write(&scene);
        assert_eq!(a, b);
    }

    #[test]
    fn glb_nodes_include_door_window_and_glass() {
        let mut scene = scene_with(0);
        // Door frame mesh (o0).
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "door-frame".into();
            m.object = ArchId(0);
            m
        });
        // Window glass mesh (o1) — verifies {material}-o{number} naming.
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "window-glass".into();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let nodes = json["nodes"].as_array().unwrap();
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect();
        assert!(mesh_names.contains(&"door-frame-o0".to_string()), "missing door-frame-o0: {:?}", mesh_names);
        assert!(mesh_names.contains(&"window-glass-o1".to_string()), "missing window-glass-o1: {:?}", mesh_names);
        // Nodes mirror mesh names (the first node is the root, the rest are meshes).
        let node_names: Vec<String> = nodes.iter().skip(1).map(|n| n["name"].as_str().unwrap().to_string()).collect();
        assert!(node_names.contains(&"door-frame-o0".to_string()), "node missing door-frame-o0: {:?}", node_names);
        assert!(node_names.contains(&"window-glass-o1".to_string()), "node missing window-glass-o1: {:?}", node_names);
        // Glass material: alphaMode BLEND and baseColorFactor[3] < 0.6.
        let materials = json["materials"].as_array().unwrap();
        assert!(
            materials.iter().any(|m| m["name"] == "window-glass"
                && m["alphaMode"] == "BLEND"
                && m["pbrMetallicRoughness"]["baseColorFactor"][3].as_f64().unwrap() < 0.6),
            "window-glass material missing BLEND/alpha"
        );
    }

    #[test]
    fn glb_names_roof_nodes() {
        let bytes = write(&scene_with_roof());
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["roof-r0p0", "roof-r0p1", "roof-r0-fascia", "roof-r0-soffit"]);
        // The first node is the root; the rest are the per-mesh nodes.
        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert_eq!(node_names, vec!["roof-r0p0", "roof-r0p1", "roof-r0-fascia", "roof-r0-soffit"]);
    }

    #[test]
    fn glb_roof_material_is_distinct() {
        let scene = Scene3d {
            meshes: vec![wall_mesh(), {
                let mut m = wall_mesh();
                m.material = "roof".into();
                m.object = ArchId(0);
                m
            }],
            ..Default::default()
        };
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mats = json["materials"].as_array().unwrap();
        assert_eq!(mats.len(), 2);
        let roof = mats.iter().find(|m| m["name"] == "roof").unwrap();
        let pbr = &roof["pbrMetallicRoughness"];
        let base = &pbr["baseColorFactor"];
        assert!(base[0].as_f64().unwrap() > 0.5 && base[1].as_f64().unwrap() < 0.5 && base[2].as_f64().unwrap() < 0.5, "roof albedo not reddish");
        assert_eq!(base[3].as_f64().unwrap(), 1.0);
        assert_eq!(pbr["metallicFactor"].as_f64().unwrap(), 0.0);
        assert_eq!(pbr["roughnessFactor"].as_f64().unwrap(), 0.9);
        // Distinct from the wall entry.
        let wall = mats.iter().find(|m| m["name"] == "wall").unwrap();
        assert_eq!(wall["pbrMetallicRoughness"]["roughnessFactor"].as_f64().unwrap(), 1.0);
        assert_ne!(wall["pbrMetallicRoughness"]["baseColorFactor"].as_array().unwrap(), base.as_array().unwrap());
    }

    #[test]
    fn glb_is_deterministic_with_a_roof() {
        let scene = scene_with_roof();
        let a = write(&scene);
        let b = write(&scene);
        assert_eq!(a, b);
    }

    #[test]
    fn glb_names_multiple_roofs_with_interleaved_planes() {
        let mut scene = scene_with(0);
        // Roof 0, plane 0
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(0);
            m
        });
        // Roof 1, plane 0
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(1);
            m
        });
        // Roof 0, plane 1
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(0);
            m
        });
        // Roof 1, plane 1
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["roof-r0p0", "roof-r1p0", "roof-r0p1", "roof-r1p1"]);
    }

    #[test]
    fn glb_roof_with_nan_positions_is_valid() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(0);
            m.positions[0][0] = f32::NAN;
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        assert_eq!(json["meshes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn glb_roof_with_huge_positions_is_valid() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(0);
            m.positions[0][0] = 1e10;
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        assert_eq!(json["meshes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn glb_roof_with_zero_planes_creates_no_meshes() {
        let scene = scene_with(0);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.is_empty());
    }

    #[test]
    fn glb_roof_material_only_created_when_roof_mesh_exists() {
        let scene = scene_with(0);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let materials: Vec<String> = json["materials"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(!materials.contains(&"roof".to_string()));
    }

    /// Verify that both chunk length fields carry the PADDED length (a multiple
    /// of 4) and that the BIN chunk header sits exactly at 12 + 8 + jsonChunkLen.
    /// Four successive model sizes are tested so every alignment residue (0‥3)
    /// is exercised, guaranteeing that the padding code path is hit.
    #[test]
    fn glb_chunk_lengths_are_padded_multiples_of_four() {
        for n in 0..=3 {
            let bytes = write(&scene_with(n));
            let json_chunk_len = le32(&bytes, 12) as usize;
            assert_eq!(json_chunk_len % 4, 0, "n={n}: JSON chunkLength {json_chunk_len} is not 4-byte aligned");
            // BIN chunk must start at 12 (header) + 8 (JSON chunk header) + json_chunk_len.
            let bin_offset = 12 + 8 + json_chunk_len;
            assert!(bin_offset + 8 <= bytes.len(), "n={n}: bin_offset {bin_offset} is out of bounds (file len {})", bytes.len());
            assert_eq!(le32(&bytes, bin_offset + 4), 0x004E4942, "n={n}: chunk at byte {bin_offset} is not a BIN chunk");
            let bin_chunk_len = le32(&bytes, bin_offset) as usize;
            assert_eq!(bin_chunk_len % 4, 0, "n={n}: BIN chunkLength {bin_chunk_len} is not 4-byte aligned");
        }
    }

    /// The 12-byte GLB header's `length` field must equal the total byte count.
    #[test]
    fn glb_header_length_is_the_file_length() {
        for n in 0..=3 {
            let bytes = write(&scene_with(n));
            let header_len = le32(&bytes, 8) as usize;
            assert_eq!(header_len, bytes.len(), "n={n}: header length {header_len} != actual file length {}", bytes.len());
        }
    }

    /// Walk the GLB chunk-by-chunk from the 12-byte header to EOF, verifying
    /// each chunk length is a multiple of 4 and that exactly 2 chunks
    /// (JSON + BIN) are found.
    #[test]
    fn glb_chunks_can_be_walked_from_header() {
        let bytes = write(&scene_with(2));
        let total = le32(&bytes, 8) as usize;
        assert_eq!(total, bytes.len());

        let mut offset = 12;
        let mut chunk_count = 0;
        while offset < bytes.len() {
            let chunk_len = le32(&bytes, offset) as usize;
            let _chunk_type = le32(&bytes, offset + 4);
            assert_eq!(chunk_len % 4, 0, "chunk {chunk_count} length {chunk_len} not multiple of 4");
            offset += 8 + chunk_len;
            chunk_count += 1;
        }
        assert_eq!(chunk_count, 2, "expected exactly 2 chunks (JSON + BIN)");
        assert_eq!(offset, bytes.len(), "chunk walking did not reach end of file");
    }

    /// Extract the JSON chunk using only the declared chunk length from the
    /// header and verify it parses as valid JSON.
    #[test]
    fn glb_json_chunk_content_is_valid_when_extracted_by_declared_length() {
        let bytes = write(&scene_with(3));
        let json_len = le32(&bytes, 12) as usize;
        let json_data = &bytes[20..20 + json_len];
        let json_str = std::str::from_utf8(json_data).expect("JSON chunk is not valid UTF-8");
        let value: Value = serde_json::from_str(json_str).expect("JSON chunk is not valid JSON");
        assert_eq!(value["asset"]["version"], "2.0");
        assert!(value.get("meshes").is_some());
    }

    /// Verify chunk structure holds for a larger scene (100 meshes).
    #[test]
    fn glb_large_scene_chunk_structure_is_valid() {
        let bytes = write(&scene_with(100));
        let total = le32(&bytes, 8) as usize;
        assert_eq!(total, bytes.len());

        let json_len = le32(&bytes, 12) as usize;
        assert_eq!(json_len % 4, 0);

        let bin_start = 12 + 8 + json_len;
        let bin_len = le32(&bytes, bin_start) as usize;
        assert_eq!(bin_len % 4, 0);
        assert_eq!(bin_start + 8 + bin_len, bytes.len());
    }

    /// Verify the declared BIN chunk length matches the actual binary data
    /// written (computed from mesh attribute sizes).
    #[test]
    fn glb_bin_chunk_length_matches_actual_bin_data() {
        let n = 5;
        let bytes = write(&scene_with(n));
        let json_len = le32(&bytes, 12) as usize;
        let bin_start = 12 + 8 + json_len;
        let bin_len = le32(&bytes, bin_start) as usize;

        // Each wall mesh contributes: 3*12 (pos) + 3*12 (norm) + 3*8 (uv) + 3*4 (idx) = 108 bytes
        let expected_bin = n * 108;
        assert_eq!(bin_len, expected_bin, "BIN chunk length {bin_len} != expected {expected_bin}");
    }

    /// Every primitive attribute key is a valid glTF 2.0 semantic: one of the
    /// built-in names or an application-specific name starting with "_".
    #[test]
    fn glb_attribute_names_are_gltf_semantics() {
        let bytes = write(&scene_with(2));
        let json = glb_json_chunk(&bytes);
        let attrs = json["meshes"].as_array().unwrap();
        for prim in attrs {
            let attributes = prim["primitives"][0]["attributes"].as_object().unwrap();
            for key in attributes.keys() {
                let builtin =
                    matches!(key.as_str(), "POSITION" | "NORMAL" | "TANGENT" | "TEXCOORD_0" | "TEXCOORD_1" | "COLOR_0" | "JOINTS_0" | "WEIGHTS_0");
                assert!(builtin || key.starts_with('_'), "non-gltf attribute {key}");
            }
        }
    }

    /// The scene is Y-up: a single root node carries the -90°-about-X rotation
    /// and the per-mesh nodes are its children.
    #[test]
    fn glb_scene_is_y_up() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        let root = root_node(&json).expect("root node");
        assert_eq!(root["name"], "arch3d-root");
        let rot = root["rotation"].as_array().unwrap();
        assert_eq!(rot[0].as_f64().unwrap(), -std::f64::consts::FRAC_1_SQRT_2);
        assert_eq!(rot[1].as_f64().unwrap(), 0.0);
        assert_eq!(rot[2].as_f64().unwrap(), 0.0);
        assert_eq!(rot[3].as_f64().unwrap(), std::f64::consts::FRAC_1_SQRT_2);
        let children = root["children"].as_array().unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].as_u64().unwrap(), 1);
        // scenes[0].nodes references only the root.
        assert_eq!(json["scenes"][0]["nodes"].as_array().unwrap().len(), 1);
        assert_eq!(json["scenes"][0]["nodes"][0].as_u64().unwrap(), 0);
    }

    /// The top-level JSON carries no stray "version" key; the version lives in
    /// asset.version per glTF 2.0.
    #[test]
    fn glb_json_has_no_stray_top_level_version() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        assert!(json.get("version").is_none(), "stray top-level version");
        assert_eq!(json["asset"]["version"], "2.0");
    }

    #[test]
    fn glb_roof_material_shared_across_roofs() {
        let mut scene = scene_with(0);
        // Roof 0
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(0);
            m
        });
        // Roof 1
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let materials: Vec<String> = json["materials"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(materials, vec!["roof"]);
    }

    /// An empty scene has no root node and no scene node references.
    #[test]
    fn glb_empty_scene_has_empty_node_list() {
        let scene = Scene3d::default();
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let nodes = json["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 0, "empty scene should have no nodes");
        let scene_nodes = json["scenes"][0]["nodes"].as_array().unwrap();
        assert_eq!(scene_nodes.len(), 0, "empty scene should have no scene node references");
    }

    /// The root node carries only name, rotation and children — no mesh or
    /// translation fields (identity translations were dropped per spec).
    #[test]
    fn glb_root_node_has_no_mesh_or_translation() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        let root = root_node(&json).expect("root node");
        assert!(root.get("mesh").is_none(), "root node should not have a mesh field");
        assert!(root.get("translation").is_none(), "root node should not have a translation field");
        assert!(root.get("name").is_some(), "root node should have a name");
        assert!(root.get("rotation").is_some(), "root node should have a rotation");
        assert!(root.get("children").is_some(), "root node should have children");
    }

    /// No node in the scene carries an identity translation field; the spec
    /// requires all identity translations to be dropped.
    #[test]
    fn glb_all_nodes_lack_identity_translation() {
        let bytes = write(&scene_with(3));
        let json = glb_json_chunk(&bytes);
        let nodes = json["nodes"].as_array().unwrap();
        for node in nodes {
            let name = node["name"].as_str().unwrap_or("<unnamed>");
            assert!(node.get("translation").is_none(), "node {name} should not have a translation field");
        }
    }

    /// Every primitive of every mesh type (wall, roof, glass, frame, etc.) uses
    /// only valid glTF 2.0 attribute semantics.
    #[test]
    fn glb_attribute_names_valid_across_mesh_types() {
        let mut scene = scene_with(1);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "glass".into();
            m.object = ArchId(5);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "frame".into();
            m.object = ArchId(6);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let meshes = json["meshes"].as_array().unwrap();
        for mesh in meshes {
            let mesh_name = mesh["name"].as_str().unwrap_or("<unnamed>");
            let prims = mesh["primitives"].as_array().unwrap();
            for prim in prims {
                let attrs = prim["attributes"].as_object().unwrap();
                for key in attrs.keys() {
                    let builtin = matches!(
                        key.as_str(),
                        "POSITION" | "NORMAL" | "TANGENT" | "TEXCOORD_0" | "TEXCOORD_1" | "COLOR_0" | "JOINTS_0" | "WEIGHTS_0"
                    );
                    assert!(builtin || key.starts_with('_'), "non-gltf attribute {key} on mesh {mesh_name}");
                }
            }
        }
    }

    /// For any non-empty scene, scenes[0].nodes references only the root node
    /// at index 0; per-mesh nodes are children of the root, not scene-level.
    #[test]
    fn glb_scenes_nodes_always_references_root_only() {
        let bytes = write(&scene_with(5));
        let json = glb_json_chunk(&bytes);
        let scene_nodes = json["scenes"][0]["nodes"].as_array().unwrap();
        assert_eq!(scene_nodes.len(), 1, "scene should reference only the root node");
        assert_eq!(scene_nodes[0].as_u64().unwrap(), 0, "scene should reference root node at index 0");
    }

    /// Buffer views use ARRAY_BUFFER (34962) for attributes and
    /// ELEMENT_ARRAY_BUFFER (34963) for indices.
    #[test]
    fn glb_buffer_view_targets_are_correct() {
        let bytes = write(&scene_with(2));
        let json = glb_json_chunk(&bytes);
        let views = json["bufferViews"].as_array().unwrap();
        assert_eq!(views.len(), 8);
        for i in 0..8 {
            let target = views[i]["target"].as_u64().unwrap();
            if i % 4 == 3 {
                assert_eq!(target, 34963, "indices buffer view target wrong");
            } else {
                assert_eq!(target, 34962, "attribute buffer view target wrong");
            }
        }
    }

    /// The material list contains one entry per distinct material name.
    #[test]
    fn glb_material_count_matches_distinct_materials() {
        let mut scene = scene_with(2);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "glass".into();
            m.object = ArchId(5);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "glass".into();
            m.object = ArchId(6);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "frame".into();
            m.object = ArchId(7);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let materials = json["materials"].as_array().unwrap();
        assert_eq!(materials.len(), 3);
    }

    /// A non-empty scene has one root node plus one node per mesh.
    #[test]
    fn glb_node_count_is_one_plus_mesh_count() {
        let bytes = write(&scene_with(4));
        let json = glb_json_chunk(&bytes);
        let nodes = json["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 5);
    }

    /// Glass detection works for material names containing "glass" at any position.
    #[test]
    fn glb_glass_detection_for_various_names() {
        let mut scene = scene_with(0);
        for name in ["glass", "window-glass", "glass-panel", "tinted-glass"] {
            scene.meshes.push({
                let mut m = wall_mesh();
                m.material = name.into();
                m.object = ArchId(0);
                m
            });
        }
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let materials = json["materials"].as_array().unwrap();
        for mat in materials {
            assert_eq!(mat["alphaMode"], "BLEND", "material {} should be BLEND", mat["name"]);
            let alpha = mat["pbrMetallicRoughness"]["baseColorFactor"][3].as_f64().unwrap();
            assert_eq!(alpha, 0.35, "material {} alpha should be 0.35", mat["name"]);
        }
    }

    /// Meshes with empty positions are skipped entirely, producing no nodes or accessors.
    /// Non-glass materials remain opaque (no alphaMode, alpha 1.0).
    #[test]
    fn glb_non_glass_materials_are_opaque() {
        let mut scene = scene_with(0);
        for name in ["wall", "frame", "leaf", "casing", "sill", "header", "roof"] {
            scene.meshes.push({
                let mut m = wall_mesh();
                m.material = name.into();
                m.object = ArchId(0);
                m
            });
        }
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let materials = json["materials"].as_array().unwrap();
        for mat in materials {
            assert!(mat.get("alphaMode").is_none(), "material {} should not have alphaMode", mat["name"]);
            let alpha = mat["pbrMetallicRoughness"]["baseColorFactor"][3].as_f64().unwrap();
            assert_eq!(alpha, 1.0, "material {} alpha should be 1.0", mat["name"]);
        }
    }

    /// Every buffer view's byteOffset is a multiple of 4 (4-byte alignment).
    #[test]
    fn glb_buffer_views_are_4_byte_aligned() {
        let bytes = write(&scene_with(3));
        let json = glb_json_chunk(&bytes);
        for bv in json["bufferViews"].as_array().unwrap() {
            let offset = bv["byteOffset"].as_u64().unwrap();
            assert_eq!(offset % 4, 0, "buffer view byteOffset {} not 4-byte aligned", offset);
        }
    }

    /// Accessor type and componentType match the glTF 2.0 spec for each attribute.
    #[test]
    fn glb_accessor_types_and_component_types() {
        let bytes = write(&scene_with(1));
        let json = glb_json_chunk(&bytes);
        let accessors = json["accessors"].as_array().unwrap();
        // 4 accessors per mesh: POSITION(VEC3/5126), NORMAL(VEC3/5126), TEXCOORD_0(VEC2/5126), INDICES(SCALAR/5125)
        assert_eq!(accessors.len(), 4);
        assert_eq!(accessors[0]["type"], "VEC3");
        assert_eq!(accessors[0]["componentType"], 5126);
        assert_eq!(accessors[1]["type"], "VEC3");
        assert_eq!(accessors[1]["componentType"], 5126);
        assert_eq!(accessors[2]["type"], "VEC2");
        assert_eq!(accessors[2]["componentType"], 5126);
        assert_eq!(accessors[3]["type"], "SCALAR");
        assert_eq!(accessors[3]["componentType"], 5125);
    }

    /// The buffer's byteLength matches the BIN chunk's declared length.
    #[test]
    fn glb_buffer_byte_length_matches_bin_chunk() {
        let bytes = write(&scene_with(2));
        let json = glb_json_chunk(&bytes);
        let buffer_len = json["buffers"][0]["byteLength"].as_u64().unwrap();
        let json_len = le32(&bytes, 12) as usize;
        let bin_start = 12 + 8 + json_len;
        let bin_len = le32(&bytes, bin_start) as u64;
        assert_eq!(buffer_len, bin_len, "buffer byteLength {} != BIN chunk length {}", buffer_len, bin_len);
    }

    /// Every node's mesh index is within the range of the meshes array.
    #[test]
    fn glb_node_mesh_indices_are_valid() {
        let bytes = write(&scene_with(3));
        let json = glb_json_chunk(&bytes);
        let mesh_count = json["meshes"].as_array().unwrap().len();
        for node in json["nodes"].as_array().unwrap().iter().skip(1) {
            let mesh_idx = node["mesh"].as_u64().unwrap();
            assert!(mesh_idx < mesh_count as u64, "node mesh index {} >= mesh count {}", mesh_idx, mesh_count);
        }
    }

    /// Every buffer view references buffer 0.
    #[test]
    fn glb_all_buffer_views_reference_buffer_zero() {
        let bytes = write(&scene_with(2));
        let json = glb_json_chunk(&bytes);
        for bv in json["bufferViews"].as_array().unwrap() {
            assert_eq!(bv["buffer"].as_u64().unwrap(), 0, "buffer view does not reference buffer 0");
        }
    }

    #[test]
    fn glb_names_stair_nodes() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "stair".into();
            m.object = ArchId(42);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.contains(&"stair-s42".to_string()), "missing stair-s42: {:?}", mesh_names);

        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert!(node_names.contains(&"stair-s42".to_string()), "node missing stair-s42: {:?}", node_names);
    }

    #[test]
    fn glb_names_railing_and_deck_nodes() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "railing".into();
            m.object = ArchId(7);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "deck".into();
            m.object = ArchId(9);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.contains(&"railing-ra7".to_string()), "missing railing-ra7: {:?}", mesh_names);
        assert!(mesh_names.contains(&"deck-r9".to_string()), "missing deck-r9: {:?}", mesh_names);

        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert!(node_names.contains(&"railing-ra7".to_string()), "node missing railing-ra7: {:?}", node_names);
        assert!(node_names.contains(&"deck-r9".to_string()), "node missing deck-r9: {:?}", node_names);
    }

    #[test]
    fn glb_multiple_stairs_railings_decks_interleaved() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "stair".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "railing".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "deck".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "stair".into();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "railing".into();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "deck".into();
            m.object = ArchId(2);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["stair-s1", "railing-ra1", "deck-r1", "stair-s2", "railing-ra2", "deck-r2"]);

        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert_eq!(node_names, vec!["stair-s1", "railing-ra1", "deck-r1", "stair-s2", "railing-ra2", "deck-r2"]);
    }

    #[test]
    fn glb_stair_railing_deck_zero_id() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "stair".into();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "railing".into();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "deck".into();
            m.object = ArchId(0);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["stair-s0", "railing-ra0", "deck-r0"]);

        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert_eq!(node_names, vec!["stair-s0", "railing-ra0", "deck-r0"]);
    }

    #[test]
    fn glb_stair_railing_deck_large_id() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "stair".into();
            m.object = ArchId(65535);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "railing".into();
            m.object = ArchId(65536);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "deck".into();
            m.object = ArchId(1048576);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["stair-s65535", "railing-ra65536", "deck-r1048576"]);

        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert_eq!(node_names, vec!["stair-s65535", "railing-ra65536", "deck-r1048576"]);
    }

    #[test]
    fn glb_mixed_scene_all_types_node_count() {
        let mut scene = scene_with(2);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "stair".into();
            m.object = ArchId(5);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "railing".into();
            m.object = ArchId(3);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "deck".into();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof".into();
            m.object = ArchId(0);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let meshes = json["meshes"].as_array().unwrap();
        assert_eq!(meshes.len(), 6);
        let mesh_names: Vec<String> = meshes.iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["wall-w1", "wall-w2", "stair-s5", "railing-ra3", "deck-r2", "roof-r0p0"]);

        let nodes = json["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 7);
    }

    #[test]
    fn glb_stair_railing_deck_have_pbr_materials() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "stair".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "railing".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "deck".into();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let materials = json["materials"].as_array().unwrap();
        assert_eq!(materials.len(), 3);
        for mat in materials {
            let name = mat["name"].as_str().unwrap();
            let pbr = &mat["pbrMetallicRoughness"];
            let base = &pbr["baseColorFactor"];
            assert_eq!(base.as_array().unwrap().len(), 4, "material {} baseColorFactor must have 4 components", name);
            assert!(pbr.get("metallicFactor").is_some(), "material {} must have metallicFactor", name);
            assert!(pbr.get("roughnessFactor").is_some(), "material {} must have roughnessFactor", name);
            assert_eq!(base[3].as_f64().unwrap(), 1.0, "material {} should be opaque", name);
            assert!(mat.get("alphaMode").is_none(), "material {} should not have alphaMode", name);
        }
        let mat_names: Vec<String> = materials.iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mat_names.contains(&"stair".to_string()));
        assert!(mat_names.contains(&"railing".to_string()));
        assert!(mat_names.contains(&"deck".to_string()));
    }

    /// Floor and ceiling nodes are named by the room's id (`floor-r{n}` /
    /// `ceiling-r{n}`), not the default `<material>-o{n}` arm.
    #[test]
    fn glb_names_floors_and_ceilings_by_room() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "floor".into();
            m.object = ArchId(3);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "ceiling".into();
            m.object = ArchId(3);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.contains(&"floor-r3".to_string()), "missing floor-r3: {:?}", mesh_names);
        assert!(mesh_names.contains(&"ceiling-r3".to_string()), "missing ceiling-r3: {:?}", mesh_names,);
    }

    /// Floor and ceiling with id 0 use the `r0` suffix, not `o0`.
    #[test]
    fn glb_floor_ceiling_zero_id() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "floor".into();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "ceiling".into();
            m.object = ArchId(0);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.contains(&"floor-r0".to_string()), "missing floor-r0: {:?}", mesh_names);
        assert!(mesh_names.contains(&"ceiling-r0".to_string()), "missing ceiling-r0: {:?}", mesh_names);
    }

    /// Floor and ceiling with different ids get distinct names.
    #[test]
    fn glb_floor_ceiling_different_ids() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "floor".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "ceiling".into();
            m.object = ArchId(2);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.contains(&"floor-r1".to_string()), "missing floor-r1: {:?}", mesh_names);
        assert!(mesh_names.contains(&"ceiling-r2".to_string()), "missing ceiling-r2: {:?}", mesh_names);
    }

    /// Floor, ceiling and deck with the same id all use the `r{id}` suffix.
    #[test]
    fn glb_floor_ceiling_deck_same_id() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "floor".into();
            m.object = ArchId(5);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "ceiling".into();
            m.object = ArchId(5);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "deck".into();
            m.object = ArchId(5);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["floor-r5", "ceiling-r5", "deck-r5"]);
    }

    /// Floor and ceiling with large ids preserve the full id in the name.
    #[test]
    fn glb_floor_ceiling_large_id() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "floor".into();
            m.object = ArchId(65535);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "ceiling".into();
            m.object = ArchId(1048576);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.contains(&"floor-r65535".to_string()), "missing floor-r65535: {:?}", mesh_names);
        assert!(mesh_names.contains(&"ceiling-r1048576".to_string()), "missing ceiling-r1048576: {:?}", mesh_names);
    }

    #[test]
    fn glb_cabinet_zero_id() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "cabinet-box".into();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "fixture-sink".into();
            m.object = ArchId(0);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.contains(&"cabinet-cb0".to_string()), "missing cabinet-cb0: {:?}", mesh_names);
        assert!(mesh_names.contains(&"fixture-fx0".to_string()), "missing fixture-fx0: {:?}", mesh_names);
    }

    #[test]
    fn glb_multiple_cabinets_interleaved() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "cabinet-box".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "cabinet-box".into();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "cabinet-front".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "counter".into();
            m.object = ArchId(2);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["cabinet-cb1", "cabinet-cb2", "cabinet-cb1-front", "cabinet-cb2-counter"]);
    }

    #[test]
    fn glb_cabinet_material_colors() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "cabinet-box".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "cabinet-front".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "counter".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "fixture-sink".into();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "fixture-range".into();
            m.object = ArchId(3);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let materials = json["materials"].as_array().unwrap();
        let box_mat = materials.iter().find(|m| m["name"] == "cabinet-box").unwrap();
        let box_color = &box_mat["pbrMetallicRoughness"]["baseColorFactor"];
        // Light wood tone: 222/255, 184/255, 135/255
        assert!((box_color[0].as_f64().unwrap() - 222.0 / 255.0).abs() < 0.01);
        assert!((box_color[1].as_f64().unwrap() - 184.0 / 255.0).abs() < 0.01);
        assert!((box_color[2].as_f64().unwrap() - 135.0 / 255.0).abs() < 0.01);
        let front_mat = materials.iter().find(|m| m["name"] == "cabinet-front").unwrap();
        let front_color = &front_mat["pbrMetallicRoughness"]["baseColorFactor"];
        // Slightly darker wood: 205/255, 164/255, 115/255
        assert!((front_color[0].as_f64().unwrap() - 205.0 / 255.0).abs() < 0.01);
        let counter_mat = materials.iter().find(|m| m["name"] == "counter").unwrap();
        let counter_color = &counter_mat["pbrMetallicRoughness"]["baseColorFactor"];
        // Stone grey: 160/255
        assert!((counter_color[0].as_f64().unwrap() - 160.0 / 255.0).abs() < 0.01);
        let sink_mat = materials.iter().find(|m| m["name"] == "fixture-sink").unwrap();
        let sink_color = &sink_mat["pbrMetallicRoughness"]["baseColorFactor"];
        // White: 240/255
        assert!((sink_color[0].as_f64().unwrap() - 240.0 / 255.0).abs() < 0.01);
        let range_mat = materials.iter().find(|m| m["name"] == "fixture-range").unwrap();
        let range_color = &range_mat["pbrMetallicRoughness"]["baseColorFactor"];
        // Stainless grey: 192/255
        assert!((range_color[0].as_f64().unwrap() - 192.0 / 255.0).abs() < 0.01);
    }

    #[test]
    fn cabinet_nodes_are_named_by_label() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "cabinet-box".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "cabinet-front".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "counter".into();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "fixture-sink".into();
            m.object = ArchId(2);
            m
        });

        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();

        assert!(mesh_names.contains(&"cabinet-cb1".to_string()), "missing cabinet-cb1: {:?}", mesh_names);
        assert!(mesh_names.contains(&"cabinet-cb1-front".to_string()), "missing cabinet-cb1-front: {:?}", mesh_names);
        assert!(mesh_names.contains(&"cabinet-cb1-counter".to_string()), "missing cabinet-cb1-counter: {:?}", mesh_names);
        assert!(mesh_names.contains(&"fixture-fx2".to_string()), "missing fixture-fx2: {:?}", mesh_names);
    }

    #[test]
    fn glb_finished_wall_interior_and_exterior_both_named() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall".into();
            m.object = ArchId(3);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-brick".into();
            m.object = ArchId(3);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert!(mesh_names.contains(&"wall-w3".to_string()), "missing wall-w3: {:?}", mesh_names);
        assert!(mesh_names.contains(&"wall-w3-exterior".to_string()), "missing wall-w3-exterior: {:?}", mesh_names);
    }

    #[test]
    fn glb_texture_accessor_min_max_with_zero_uvs() {
        let mut m = wall_mesh();
        m.uvs = vec![[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]].into();
        let mut scene = scene_with(0);
        scene.meshes.push(m);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let uv = json["accessors"].as_array().unwrap().iter().find(|a| a["type"] == "VEC2").unwrap();
        assert_eq!(uv["min"], json!([0.0, 0.0]));
        assert_eq!(uv["max"], json!([0.0, 0.0]));
    }

    #[test]
    fn glb_texture_accessor_min_max_with_negative_uvs() {
        let mut m = wall_mesh();
        m.uvs = vec![[-1.0, 2.0], [3.0, -4.0], [0.0, 0.0]].into();
        let mut scene = scene_with(0);
        scene.meshes.push(m);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let uv = json["accessors"].as_array().unwrap().iter().find(|a| a["type"] == "VEC2").unwrap();
        assert_eq!(uv["min"], json!([-1.0, -4.0]));
        assert_eq!(uv["max"], json!([3.0, 2.0]));
    }

    #[test]
    fn glb_interleaved_stair_parts_from_two_stairs() {
        let scene = p17_scene(&[("stair-tread", 0), ("stair-tread", 1), ("stair-riser", 0), ("stair-riser", 1)]);
        let json = tests_json(&scene);
        let nodes: Vec<&str> = json["nodes"].as_array().map(|a| a.iter().filter_map(|n| n["name"].as_str()).collect()).unwrap_or_default();
        let s0 = nodes.iter().filter(|&&n| n == "stair-s0").count();
        let s1 = nodes.iter().filter(|&&n| n == "stair-s1").count();
        assert_eq!(s0, 1, "{nodes:?}");
        assert_eq!(s1, 1, "{nodes:?}");
        for name in ["stair-s0", "stair-s1"] {
            let mesh = json["meshes"].as_array().unwrap().iter().find(|m| m["name"] == name).unwrap();
            assert_eq!(mesh["primitives"].as_array().unwrap().len(), 2, "{name}");
        }
    }

    #[test]
    fn glb_stair_and_railing_same_object_id() {
        let scene = p17_scene(&[("stair-tread", 5), ("railing-post", 5)]);
        let names = node_names(&scene);
        assert_eq!(names, ["stair-s5", "railing-ra5"]);
        let json = tests_json(&scene);
        let nodes: Vec<&str> = json["nodes"].as_array().map(|a| a.iter().filter_map(|n| n["name"].as_str()).collect()).unwrap_or_default();
        assert_eq!(nodes.iter().filter(|&&n| n == "stair-s5").count(), 1, "{nodes:?}");
        assert_eq!(nodes.iter().filter(|&&n| n == "railing-ra5").count(), 1, "{nodes:?}");
    }

    #[test]
    fn shares_a_node_edge_cases() {
        assert!(!shares_a_node("stair"));
        assert!(!shares_a_node("railing"));
        assert!(!shares_a_node("deck"));
        assert!(shares_a_node("stair-tread"));
        assert!(shares_a_node("stair-riser"));
        assert!(shares_a_node("stair-stringer"));
        assert!(shares_a_node("stair-skirt"));
        assert!(shares_a_node("stair-landing"));
        assert!(shares_a_node("railing-post"));
        assert!(shares_a_node("railing-rail"));
        assert!(shares_a_node("railing-panel"));
        assert!(shares_a_node("railing-baluster"));
        assert!(shares_a_node("deck-ledger"));
        assert!(shares_a_node("deck-joist"));
        assert!(shares_a_node("deck-rim"));
        assert!(shares_a_node("deck-beam"));
        assert!(shares_a_node("deck-post"));
        assert!(shares_a_node("deck-footing"));
        assert!(!shares_a_node("wall"));
        assert!(!shares_a_node("roof"));
        assert!(!shares_a_node("floor"));
        assert!(!shares_a_node("window-grille"));
        assert!(!shares_a_node("door-casing-left"));
        assert!(shares_a_node("light-strip"));
        assert!(!shares_a_node("light-lens"));
        assert!(!shares_a_node("light-trim"));
    }

    #[test]
    fn strip_housing_node_is_light_lf() {
        let mut scene = Scene3d::default();
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "light-strip".to_string();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "light-lens".to_string();
            m.object = ArchId(0);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["light-lf0", "light-lf0-lens"]);
        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert_eq!(node_names, vec!["light-lf0", "light-lf0-lens"]);
    }

    #[test]
    fn multiple_strip_fixtures_get_distinct_nodes() {
        let mut scene = Scene3d::default();
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "light-strip".to_string();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "light-strip".to_string();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["light-lf0", "light-lf1"]);
        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert_eq!(node_names, vec!["light-lf0", "light-lf1"]);
    }

    #[test]
    fn strip_segments_share_one_node() {
        let mut scene = Scene3d::default();
        for _ in 0..3 {
            scene.meshes.push({
                let mut m = wall_mesh();
                m.material = "light-strip".to_string();
                m.object = ArchId(2);
                m
            });
        }
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["light-lf2"]);
        let mesh = &json["meshes"].as_array().unwrap()[0];
        assert_eq!(mesh["primitives"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn strip_mixed_with_trim_and_lens_fixtures() {
        let mut scene = Scene3d::default();
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "light-strip".to_string();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "light-lens".to_string();
            m.object = ArchId(0);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "light-trim".to_string();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "light-lens".to_string();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mesh_names: Vec<String> = json["meshes"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).map(String::from).collect();
        assert_eq!(mesh_names, vec!["light-lf0", "light-lf0-lens", "light-lf1", "light-lf1-lens"]);
        let node_names: Vec<String> = json["nodes"].as_array().unwrap().iter().skip(1).filter_map(|n| n["name"].as_str()).map(String::from).collect();
        assert_eq!(node_names, vec!["light-lf0", "light-lf0-lens", "light-lf1", "light-lf1-lens"]);
    }

    #[test]
    fn finish_wall_material_exports_normal_texture() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-brick".to_string();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mat = &json["materials"][0];
        assert!(mat.get("normalTexture").is_some(), "wall-brick should have normalTexture");
        let norm = &mat["normalTexture"];
        let idx = norm["index"].as_u64().unwrap() as usize;
        let images = json["images"].as_array().unwrap();
        assert!(idx < images.len(), "normalTexture index out of range");
        assert_eq!(images[idx]["name"], "brick-normal");
    }

    #[test]
    fn finish_material_normal_texture_is_top_level() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-brick".to_string();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mat = &json["materials"][0];
        assert!(mat.get("normalTexture").is_some(), "normalTexture must be at the material's top level");
        assert!(mat["pbrMetallicRoughness"].get("normalTexture").is_none(), "normalTexture must not appear inside pbrMetallicRoughness");
    }

    #[test]
    fn finish_normal_image_is_named_after_its_base() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-siding".to_string();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let names: Vec<String> = json["images"].as_array().unwrap().iter().filter_map(|i| i["name"].as_str()).map(String::from).collect();
        assert_eq!(names, vec!["siding", "siding-normal"]);
    }

    #[test]
    fn plain_finishes_export_no_normal_texture() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-concrete".to_string();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mat = &json["materials"][0];
        let pbr = &mat["pbrMetallicRoughness"];
        assert!(pbr.get("normalTexture").is_none(), "concrete finish should not have normalTexture");
        let names: Vec<String> = json["images"].as_array().unwrap().iter().filter_map(|i| i["name"].as_str()).map(String::from).collect();
        assert!(names.iter().all(|n| !n.ends_with("-normal")), "{:?}", names);
    }

    #[test]
    fn glb_node_names_ignore_rooms_without_moldings() {
        let mut scene = scene_with(0);
        // A wall mesh only - no moldings
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall".into();
            m.object = ArchId(1);
            m
        });
        let names = node_names(&scene);
        assert_eq!(names, ["wall-w1"]);
        // No molding names should appear
        assert!(!names.iter().any(|n| n.starts_with("molding-")));
    }

    #[test]
    fn all_four_finishes_export_normal_maps() {
        let mut scene = scene_with(0);
        for (material, id) in [("wall-brick", 1), ("wall-siding", 2), ("roof-shingles", 3), ("floor-wood", 4)] {
            scene.meshes.push({
                let mut m = wall_mesh();
                m.material = material.to_string();
                m.object = ArchId(id);
                m
            });
        }
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let images = json["images"].as_array().unwrap();
        let names: Vec<&str> = images.iter().map(|i| i["name"].as_str().unwrap()).collect();
        // Images are added in Finish::ALL order: Siding, Shingles, Brick, Wood, ...
        assert_eq!(names, ["siding", "siding-normal", "shingles", "shingles-normal", "brick", "brick-normal", "wood", "wood-normal"]);
        let mats = json["materials"].as_array().unwrap();
        for mat in mats {
            let name = mat["name"].as_str().unwrap();
            assert!(mat.get("normalTexture").is_some(), "{name} should have normalTexture");
        }
    }

    #[test]
    fn finish_normal_texture_index_points_to_correct_image() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-brick".to_string();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mat = &json["materials"][0];
        let norm_idx = mat["normalTexture"]["index"].as_u64().unwrap() as usize;
        let images = json["images"].as_array().unwrap();
        assert_eq!(images[norm_idx]["name"], "brick-normal");
        let base_idx = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().unwrap() as usize;
        assert_eq!(images[base_idx]["name"], "brick");
    }

    #[test]
    fn normal_maps_are_byte_identical_across_exports() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-brick".to_string();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-siding".to_string();
            m.object = ArchId(2);
            m
        });
        let a = write(&scene);
        let b = write(&scene);
        assert_eq!(a, b);
        let json_a = glb_json_chunk(&a);
        let json_b = glb_json_chunk(&b);
        let mats_a = json_a["materials"].as_array().unwrap();
        let mats_b = json_b["materials"].as_array().unwrap();
        for (ma, mb) in mats_a.iter().zip(mats_b.iter()) {
            if ma.get("normalTexture").is_some() {
                assert_eq!(ma["normalTexture"]["index"], mb["normalTexture"]["index"]);
            }
        }
    }

    #[test]
    fn normal_map_image_is_valid_png() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-brick".to_string();
            m.object = ArchId(1);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let json_len = le32(&bytes, 12) as usize;
        let bin = 20 + json_len + 8;
        let images = json["images"].as_array().unwrap();
        let norm_img = images.iter().find(|i| i["name"] == "brick-normal").unwrap();
        let bv = &json["bufferViews"][norm_img["bufferView"].as_u64().unwrap() as usize];
        let off = bv["byteOffset"].as_u64().unwrap() as usize;
        assert_eq!(&bytes[bin + off..bin + off + 8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    }

    #[test]
    fn finish_roughness_all_nine() {
        let expected: [(Finish, f64); 9] = [
            (Finish::Siding, 0.6),
            (Finish::Shingles, 0.95),
            (Finish::Brick, 0.9),
            (Finish::Wood, 0.5),
            (Finish::Concrete, 0.9),
            (Finish::Tile, 0.3),
            (Finish::Carpet, 1.0),
            (Finish::Drywall, 0.9),
            (Finish::Plaster, 0.9),
        ];
        for (f, rough) in expected {
            assert_eq!(finish_roughness(f), rough, "finish {} roughness", f.name());
        }
    }

    #[test]
    fn multiple_finishes_normal_indices_are_distinct() {
        let mut scene = scene_with(0);
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-brick".to_string();
            m.object = ArchId(1);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "wall-siding".to_string();
            m.object = ArchId(2);
            m
        });
        scene.meshes.push({
            let mut m = wall_mesh();
            m.material = "roof-shingles".to_string();
            m.object = ArchId(3);
            m
        });
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mats = json["materials"].as_array().unwrap();
        let indices: Vec<u64> = mats.iter().filter_map(|m| m.get("normalTexture").map(|n| n["index"].as_u64().unwrap())).collect();
        assert_eq!(indices.len(), 3);
        // Images are added in Finish::ALL order: Siding(0,1), Shingles(2,3), Brick(4,5).
        // Materials are in mesh order: wall-brick, wall-siding, roof-shingles.
        assert_eq!(indices[0], 5); // brick-normal
        assert_eq!(indices[1], 1); // siding-normal
        assert_eq!(indices[2], 3); // shingles-normal
    }

    #[test]
    fn counter_exports_clearcoat() {
        let scene = p17_scene(&[("counter", 1)]);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mat = &json["materials"][0];
        assert!(mat.get("extensions").is_some(), "counter should have extensions");
        assert!(mat["extensions"].get("KHR_materials_clearcoat").is_some(), "missing KHR_materials_clearcoat");
    }

    #[test]
    fn stainless_exports_anisotropy_and_carpet_sheen() {
        let scene = p17_scene(&[("fixture-range", 1), ("floor-carpet", 2)]);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mats = json["materials"].as_array().unwrap();
        let stainless = mats.iter().find(|m| m["name"].as_str().unwrap_or("") == "fixture-range").unwrap();
        assert!(stainless.get("extensions").is_some(), "fixture-range should have extensions");
        assert!(stainless["extensions"].get("KHR_materials_anisotropy").is_some(), "missing KHR_materials_anisotropy on fixture-range",);
        assert!(stainless["extensions"].get("KHR_materials_sheen").is_some(), "missing KHR_materials_sheen on fixture-range",);
        let carpet = mats.iter().find(|m| m["name"].as_str().unwrap_or("") == "floor-carpet").unwrap();
        assert!(carpet.get("extensions").is_some(), "floor-carpet should have extensions");
        assert!(carpet["extensions"].get("KHR_materials_sheen").is_some(), "missing KHR_materials_sheen on floor-carpet",);
    }

    #[test]
    fn glass_exports_transmission_and_volume() {
        let scene = p17_scene(&[("glass", 1)]);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mat = &json["materials"][0];
        assert!(mat.get("extensions").is_some(), "glass should have extensions");
        assert!(mat["extensions"].get("KHR_materials_transmission").is_some(), "missing KHR_materials_transmission",);
        assert!(mat["extensions"].get("KHR_materials_volume").is_some(), "missing KHR_materials_volume");
    }

    #[test]
    fn plain_materials_export_no_extensions() {
        let scene = p17_scene(&[("wall", 1)]);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let mat = &json["materials"][0];
        assert!(mat.get("extensions").is_none(), "wall should not have extensions");
        assert!(json.get("extensionsUsed").is_none(), "no extensionsUsed for plain wall scene");
    }

    #[test]
    fn extensions_used_lists_exactly_what_is_used() {
        let scene = p17_scene(&[("counter", 1), ("fixture-range", 2), ("floor-carpet", 3), ("glass", 4), ("wall", 5)]);
        let a = write(&scene);
        let b = write(&scene);
        assert_eq!(a, b, "two exports of the same scene must be byte-identical");
        let json = glb_json_chunk(&a);
        let ext_used = json["extensionsUsed"].as_array().cloned().unwrap();
        let names: Vec<String> = ext_used.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect();
        let expected =
            vec!["KHR_materials_anisotropy", "KHR_materials_clearcoat", "KHR_materials_sheen", "KHR_materials_transmission", "KHR_materials_volume"];
        assert_eq!(names, expected, "extensionsUsed: {:?}", names);
    }

    #[test]
    fn node_names_empty_scene() {
        let scene = Scene3d::default();
        assert_eq!(node_names(&scene), Vec::<String>::new());
    }

    #[test]
    fn node_names_foundation_footings_only() {
        let scene = p17_scene(&[("footing", 0), ("footing", 0)]);
        assert_eq!(node_names(&scene), ["footing-fd0-0", "footing-fd0-1"]);
    }

    #[test]
    fn node_names_multiple_foundations() {
        let scene = p17_scene(&[("foundation", 0), ("foundation", 1), ("footing", 0), ("footing", 1)]);
        assert_eq!(node_names(&scene), ["foundation-fd0-0", "foundation-fd1-0", "footing-fd0-0", "footing-fd1-0"]);
    }

    #[test]
    fn painted_cabinet_parts_keep_unpainted_node_names() {
        let scene = p17_scene(&[
            ("paint:cabinet/cb1/carcass", 1),
            ("paint:cabinet/cb1/front", 1),
            ("paint:cabinet/cb1/counter", 1),
            ("paint:cabinet/cb1/pull", 1),
        ]);
        assert_eq!(node_names(&scene), ["cabinet-cb1", "cabinet-cb1-front", "cabinet-cb1-counter", "cabinet-cb1-pull"]);
    }

    #[test]
    fn painted_room_surfaces_keep_unpainted_node_names() {
        let scene = p17_scene(&[
            ("paint:room/r0/floor", 0),
            ("paint:room/r0/ceiling", 0),
            ("paint:roof/r0", 0),
            ("paint:fixture/fx0", 0),
            ("paint:countertop/ct0", 0),
            ("paint:backsplash/bs0", 0),
        ]);
        assert_eq!(node_names(&scene), ["floor-r0", "ceiling-r0", "roof-r0p0", "fixture-fx0", "countertop-ct0", "backsplash-bs0"]);
    }

    #[test]
    fn furnishing_sym_and_paint_parts_share_one_node() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![
            {
                let mut m = wall_mesh();
                m.material = "sym:chair:0".to_string();
                m.object = ArchId(3);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "sym:chair:1".to_string();
                m.object = ArchId(3);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "paint:furnishing/f3/0".to_string();
                m.object = ArchId(3);
                m
            },
        ];
        let json = tests_json(&scene);
        let nodes: Vec<&str> = json["nodes"].as_array().map(|a| a.iter().filter_map(|n| n["name"].as_str()).collect()).unwrap_or_default();
        let count = nodes.iter().filter(|&&n| n == "furnishing-f3").count();
        assert_eq!(count, 1, "{nodes:?}");
        let mesh = json["meshes"].as_array().unwrap().iter().find(|m| m["name"] == "furnishing-f3").unwrap();
        assert_eq!(mesh["primitives"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn painted_wall_sides_left_and_right_both_named() {
        let scene = p17_scene(&[("paint:wall/w5/left", 5), ("paint:wall/w5/right", 5)]);
        assert_eq!(node_names(&scene), ["wall-w5-left", "wall-w5-right"]);
    }

    #[test]
    fn uv_for_mesh_with_tile_one_is_identity() {
        let m = wall_mesh();
        let mut scene = Scene3d::default();
        scene.materials.insert("wall".to_string(), MaterialDef { tile: [1.0, 1.0], ..Default::default() });
        let uvs = uv_for_mesh(&m, &scene);
        assert_eq!(uvs, m.uvs);
    }

    #[test]
    fn uv_for_mesh_with_large_tile_scales_down() {
        let m = wall_mesh();
        let mut scene = Scene3d::default();
        scene.materials.insert("wall".to_string(), MaterialDef { tile: [2.0, 4.0], ..Default::default() });
        let uvs = uv_for_mesh(&m, &scene);
        assert_eq!(uvs[0], [0.0, 0.0]);
        assert_eq!(uvs[1], [0.25, 0.0]);
        assert_eq!(uvs[2], [0.25, 0.125]);
    }

    #[test]
    fn uv_for_mesh_with_nonfinite_tile_is_identity() {
        let m = wall_mesh();
        let mut scene = Scene3d::default();
        scene.materials.insert("wall".to_string(), MaterialDef { tile: [f32::NAN, 1.0], ..Default::default() });
        let uvs = uv_for_mesh(&m, &scene);
        assert_eq!(uvs, m.uvs);
    }

    #[test]
    fn uv_for_mesh_with_zero_tile_is_identity() {
        let m = wall_mesh();
        let mut scene = Scene3d::default();
        scene.materials.insert("wall".to_string(), MaterialDef { tile: [0.0, 0.0], ..Default::default() });
        let uvs = uv_for_mesh(&m, &scene);
        assert_eq!(uvs, m.uvs);
    }

    #[test]
    fn material_with_tint_only_has_tinted_base_color() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![{
            let mut m = wall_mesh();
            m.material = "paint:wall/w1/left".to_string();
            m.object = ArchId(1);
            m
        }];
        // Tint already multiplied into base_color per spec
        scene.materials.insert(
            "paint:wall/w1/left".to_string(),
            MaterialDef { base_color: [128.0 / 255.0, 64.0 / 255.0, 32.0 / 255.0, 1.0], tint: Some([128, 64, 32]), ..Default::default() },
        );
        let json = tests_json(&scene);
        let factor = &json["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"];
        let values = factor.as_array().unwrap();
        assert!((values[0].as_f64().unwrap() - 128.0 / 255.0).abs() < 1e-6);
        assert!((values[1].as_f64().unwrap() - 64.0 / 255.0).abs() < 1e-6);
        assert!((values[2].as_f64().unwrap() - 32.0 / 255.0).abs() < 1e-6);
        assert!((values[3].as_f64().unwrap() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn shares_a_node_painted_cabinet_pull_vs_other_parts() {
        assert!(shares_a_node("paint:cabinet/cb1/pull"));
        assert!(!shares_a_node("paint:cabinet/cb1/front"));
        assert!(!shares_a_node("paint:cabinet/cb1/carcass"));
        assert!(!shares_a_node("paint:cabinet/cb1/counter"));
    }

    #[test]
    fn multiple_painted_furnishings_distinct_nodes() {
        let mut scene = Scene3d::default();
        scene.meshes = vec![
            {
                let mut m = wall_mesh();
                m.material = "sym:s1:0".to_string();
                m.object = ArchId(1);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "sym:s2:0".to_string();
                m.object = ArchId(2);
                m
            },
            {
                let mut m = wall_mesh();
                m.material = "paint:furnishing/f1/0".to_string();
                m.object = ArchId(1);
                m
            },
        ];
        let json = tests_json(&scene);
        let nodes: Vec<&str> = json["nodes"].as_array().map(|a| a.iter().filter_map(|n| n["name"].as_str()).collect()).unwrap_or_default();
        let f1 = nodes.iter().filter(|&&n| n == "furnishing-f1").count();
        let f2 = nodes.iter().filter(|&&n| n == "furnishing-f2").count();
        assert_eq!(f1, 1, "{nodes:?}");
        assert_eq!(f2, 1, "{nodes:?}");
    }

    #[test]
    fn glb_nan_positions_produce_valid_min_max() {
        let mut m = wall_mesh();
        m.positions[0][0] = f32::NAN;
        m.positions[1][1] = f32::NAN;
        m.positions[2][2] = f32::NAN;
        let mut scene = scene_with(0);
        scene.meshes.push(m);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let pos = &json["accessors"][0];
        let min = pos["min"].as_array().unwrap();
        let max = pos["max"].as_array().unwrap();
        // x: one NaN, so min/max from the other two (1.0 and 1.0)
        assert_eq!(min[0].as_f64().unwrap(), 1.0);
        assert_eq!(max[0].as_f64().unwrap(), 1.0);
        // y: one NaN, so min/max from the other two (0.0 and 0.0)
        assert_eq!(min[1].as_f64().unwrap(), 0.0);
        assert_eq!(max[1].as_f64().unwrap(), 0.0);
        // z: one NaN, so min/max from the other two (0.0 and 0.0)
        assert_eq!(min[2].as_f64().unwrap(), 0.0);
        assert_eq!(max[2].as_f64().unwrap(), 0.0);
        // min <= max on every axis
        for i in 0..3 {
            assert!(min[i].as_f64().unwrap() <= max[i].as_f64().unwrap(), "axis {i}: min > max");
        }
    }

    #[test]
    fn glb_all_nan_on_one_axis_gives_zero_extent() {
        let mut m = wall_mesh();
        m.positions[0][0] = f32::NAN;
        m.positions[1][0] = f32::NAN;
        m.positions[2][0] = f32::NAN;
        let mut scene = scene_with(0);
        scene.meshes.push(m);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let pos = &json["accessors"][0];
        let min = pos["min"].as_array().unwrap();
        let max = pos["max"].as_array().unwrap();
        assert_eq!(min[0].as_f64().unwrap(), 0.0);
        assert_eq!(max[0].as_f64().unwrap(), 0.0);
    }

    #[test]
    fn glb_coincident_points() {
        let mut m = wall_mesh();
        m.positions = vec![[2.0, 3.0, 4.0], [2.0, 3.0, 4.0], [2.0, 3.0, 4.0]].into();
        let mut scene = scene_with(0);
        scene.meshes.push(m);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let pos = &json["accessors"][0];
        let min = pos["min"].as_array().unwrap();
        let max = pos["max"].as_array().unwrap();
        for i in 0..3 {
            assert_eq!(min[i].as_f64().unwrap(), max[i].as_f64().unwrap(), "axis {i}");
        }
        assert_eq!(min[0].as_f64().unwrap(), 2.0);
        assert_eq!(min[1].as_f64().unwrap(), 3.0);
        assert_eq!(min[2].as_f64().unwrap(), 4.0);
    }

    #[test]
    fn glb_zero_indices_mesh() {
        let mut m = wall_mesh();
        m.indices = vec![].into();
        let mut scene = scene_with(0);
        scene.meshes.push(m);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        // The mesh is still written (positions are non-empty), but with zero indices.
        let accs = json["accessors"].as_array().unwrap();
        let idx_acc = accs.iter().find(|a| a["type"] == "SCALAR").unwrap();
        assert_eq!(idx_acc["count"].as_u64().unwrap(), 0);
    }

    #[test]
    fn glb_large_scene() {
        let scene = scene_with(1000);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        let meshes = json["meshes"].as_array().unwrap();
        assert_eq!(meshes.len(), 1000);
        let nodes = json["nodes"].as_array().unwrap();
        // One root + 1000 mesh nodes
        assert_eq!(nodes.len(), 1001);
        // Verify chunk structure is still valid
        let total = le32(&bytes, 8) as usize;
        assert_eq!(total, bytes.len());
    }

    #[test]
    fn glb_round_trip_json_valid() {
        let scene = scene_with(3);
        let bytes = write(&scene);
        let json = glb_json_chunk(&bytes);
        // All required top-level fields per glTF 2.0
        assert!(json.get("asset").is_some());
        assert!(json.get("scene").is_some());
        assert!(json.get("scenes").is_some());
        assert!(json.get("nodes").is_some());
        assert!(json.get("meshes").is_some());
        assert!(json.get("materials").is_some());
        assert!(json.get("buffers").is_some());
        assert!(json.get("bufferViews").is_some());
        assert!(json.get("accessors").is_some());
        // asset.version must be "2.0"
        assert_eq!(json["asset"]["version"], "2.0");
        // scene must reference a valid scene index
        let scene_idx = json["scene"].as_u64().unwrap() as usize;
        assert!(scene_idx < json["scenes"].as_array().unwrap().len());
        // Every node's mesh index must be valid
        let mesh_count = json["meshes"].as_array().unwrap().len();
        for node in json["nodes"].as_array().unwrap().iter().skip(1) {
            if let Some(mesh_idx) = node["mesh"].as_u64() {
                assert!((mesh_idx as usize) < mesh_count, "node mesh index out of range");
            }
        }
        // Every bufferView must reference a valid buffer
        let buffer_count = json["buffers"].as_array().unwrap().len();
        for bv in json["bufferViews"].as_array().unwrap() {
            let buf_idx = bv["buffer"].as_u64().unwrap() as usize;
            assert!(buf_idx < buffer_count, "bufferView buffer index out of range");
        }
        // Every accessor must reference a valid bufferView
        let bv_count = json["bufferViews"].as_array().unwrap().len();
        for acc in json["accessors"].as_array().unwrap() {
            let bv_idx = acc["bufferView"].as_u64().unwrap() as usize;
            assert!(bv_idx < bv_count, "accessor bufferView index out of range");
        }
    }
}
