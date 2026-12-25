//! Meshes of the boards on walls and ceilings, and the looks of every wooden or masonry part that
//! carries a material of its own.
//!
//! A mesh is named after its part, then the material (`wall-trim-frieze:finish:wood`); [`materials`]
//! gives every such name its definition.

use std::collections::BTreeMap;

use cadcraft_arch::boards::Board;
use cadcraft_doc::arch::{ArchId, ArchModel, MaterialRef};
use cadcraft_geom::Vec2;

use crate::mesh::Mesh;
use crate::timber::{along_axis, push_stack};
use crate::{MaterialDef, Scene3d};

/// The name of the part `base` in material `key`.
pub(crate) fn named(base: &str, key: Option<&str>) -> String {
    key.and_then(MaterialRef::parse).map_or_else(|| base.to_string(), |m| format!("{base}:{}", m.key()))
}

/// Append every triangle of `src` to `target`.
pub(crate) fn append(target: &mut Mesh, src: Mesh) {
    let base = target.positions.len() as u32;
    target.positions.extend(src.positions);
    target.normals.extend(src.normals);
    target.uvs.extend(src.uvs);
    target.indices.extend(src.indices.into_iter().map(|i| i + base));
}

/// Everything the boards of one wall or room are made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BoardsIn {
    /// What the names of its meshes start with: `wall-trim`, `wainscot` or `ceiling-beam`.
    pub base: &'static str,
    pub object: ArchId,
    /// The elevation of its level.
    pub level: f64,
    pub boards: Vec<Board>,
    /// The closed paths a molding of this size and material runs along, with their height.
    pub molding: (f64, Option<String>),
    pub paths: Vec<(Vec<Vec2>, f64)>,
}

/// The boards of the walls, then of the rooms, of `model`.
pub(crate) fn inputs(model: &ArchModel) -> Vec<(ArchId, BoardsIn)> {
    let mut out = Vec::new();
    for (id, boards) in cadcraft_arch::wall_trim::wall_boards(model) {
        let level = model.wall(id).map_or(0.0, |w| crate::level_for(model, w.base_level).elevation);
        out.push((id, BoardsIn { base: "wall-trim", object: id, level, boards, ..Default::default() }));
    }
    for room in &model.rooms {
        let level = || crate::level_for(model, room.level).elevation;
        if room.wainscot.is_some() {
            let boards = cadcraft_arch::panelling::wainscot_boards(model, room);
            out.push((room.id, BoardsIn { base: "wainscot", object: room.id, level: level(), boards, ..Default::default() }));
        }
        if let Some(c) = &room.ceiling_beams {
            let (boards, paths) = cadcraft_arch::panelling::ceiling_boards(model, room);
            let molding = (c.molding, c.material.clone());
            out.push((room.id, BoardsIn { base: "ceiling-beam", object: room.id, level: level(), boards, molding, paths }));
        }
    }
    out
}

/// One mesh per part and material.
pub(crate) fn meshes(i: &BoardsIn) -> Vec<Mesh> {
    let mut by: BTreeMap<String, Mesh> = BTreeMap::new();
    for b in &i.boards {
        // A ceiling's beams are its only part.
        let base = if b.part == "beam" { i.base.to_string() } else { format!("{}-{}", i.base, b.part) };
        let name = named(&base, b.material.as_deref());
        let mesh = by.entry(name.clone()).or_insert_with(|| Mesh::new(&name, i.object));
        append(mesh, board(b, i.object));
    }
    let (size, material) = &i.molding;
    if *size > 0.0 {
        let name = named("ceiling-beam-molding", material.as_deref());
        let profile = cadcraft_arch::molding_profile::builtin_profile("molding:crown").unwrap_or_default();
        if let Ok(profile) = cadcraft_arch::molding_profile::scaled(&profile, [*size; 2]) {
            for (path, top) in &i.paths {
                let z = vec![top - size; path.len()];
                if let Some(swept) = crate::sweep::sweep(&profile.points, path, &z, true, 1.0, &name, i.object) {
                    append(by.entry(name.clone()).or_insert_with(|| Mesh::new(&name, i.object)), swept);
                }
            }
        }
    }
    by.into_values()
        .filter(|m| !m.indices.is_empty() && crate::mesh_is_finite(m))
        .map(|mut m| {
            m.level_elevation = i.level;
            m
        })
        .collect()
}

fn board(b: &Board, object: ArchId) -> Mesh {
    let mut mesh = Mesh::new("", object);
    if b.bevel > 0.0 {
        push_field(&mut mesh, b);
    } else {
        push_stack(&mut mesh, &[(b.ring.clone(), b.z.0), (b.ring.clone(), b.z.1)], false, false);
    }
    along_axis(&mut mesh, if b.along == Vec2::ZERO { [0.0, 0.0, 1.0] } else { [b.along.x, b.along.y, 0.0] });
    mesh
}

/// A board whose face is drawn in by its bevel on all four sides from its back (the first two
/// points of its ring).
fn push_field(mesh: &mut Mesh, b: &Board) {
    let [p, q, r, s] = b.ring.as_slice() else { return };
    let (z0, z1) = b.z;
    let side = (*q - *p).normalized() * b.bevel;
    if !(b.bevel * 2.0 < p.dist(*q) && b.bevel * 2.0 < z1 - z0) {
        return;
    }
    let at = |p: Vec2, z: f64| [p.x, p.y, z];
    // Seen from the front: the back's corners, then the face's, both the same way round.
    let back = [at(*q, z0), at(*p, z0), at(*p, z1), at(*q, z1)];
    let front = [at(*r - side, z0 + b.bevel), at(*s + side, z0 + b.bevel), at(*s + side, z1 - b.bevel), at(*r - side, z1 - b.bevel)];
    push_quad(mesh, [back[0], back[3], back[2], back[1]]);
    push_quad(mesh, front);
    for k in 0..4 {
        let n = (k + 1) % 4;
        push_quad(mesh, [back[k], back[n], front[n], front[k]]);
    }
}

/// Append the flat quadrilateral `c`, counter-clockwise seen from outside.
fn push_quad(mesh: &mut Mesh, c: [[f64; 3]; 4]) {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let (e, f) = (sub(c[2], c[0]), sub(c[3], c[1]));
    let n = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if !(len > 1e-12) {
        return;
    }
    let base = mesh.positions.len() as u32;
    for p in c {
        mesh.positions.push(p.map(|v| v as f32));
        mesh.normals.push(n.map(|v| (v / len) as f32));
        mesh.uvs.push([0.0, 0.0]);
    }
    mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// What the names of the parts with materials of their own start with.
const OURS: [&str; 8] = ["column", "girder", "wall-trim", "wainscot", "ceiling-beam", "window-trim", "door-trim", "garage-trim"];

/// The look of a part with no material of its own; `None` for the timber parts, which the renderers
/// know by name.
fn plain_def(base: &str) -> Option<MaterialDef> {
    let (c, roughness) = match base {
        "column-pier" | "wall-trim-base" => ([0.32, 0.29, 0.26, 1.0], 0.9),
        "column-cap" | "wall-trim-cap" => ([0.5, 0.49, 0.46, 1.0], 0.9),
        b if b.starts_with("column") || b.starts_with("girder") => return None,
        b if b.starts_with("ceiling-beam") => ([0.46, 0.26, 0.12, 1.0], 0.6),
        _ => ([0.84, 0.83, 0.79, 1.0], 0.5),
    };
    Some(MaterialDef { base_color: c, roughness, ..Default::default() })
}

/// Add the definitions, with their pictures, of the materials of these parts to `scene`.
pub(crate) fn materials(model: &ArchModel, scene: &mut Scene3d) {
    let ours = |n: &&String| OURS.iter().any(|p| n.starts_with(p));
    let names: std::collections::BTreeSet<String> = scene.meshes.iter().map(|m| &m.material).filter(ours).cloned().collect();
    for name in names {
        let (base, key) = name.split_once(':').unwrap_or((&name, ""));
        let Some(def) = MaterialRef::parse(key).map(|m| crate::paint::ref_def(model, &m)).or_else(|| plain_def(base)) else { continue };
        for key in [&def.texture, &def.normal_texture].into_iter().flatten() {
            if !scene.textures.contains_key(key)
                && let Some(image) = crate::roof_skin::image_of(model, key)
            {
                scene.textures.insert(key.clone(), image);
            }
        }
        scene.materials.insert(name, def);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::incremental::SceneCache;
    use crate::timber::tests::{normals_agree, volume};
    use cadcraft_doc::arch::{CeilingBeamLayout, CeilingBeams, Room, RoomType, Wainscot, WainscotStyle, Wall, WallBase, WallTrim};

    /// A trimmed box of a house with one panelled room.
    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(-0.1, -0.1), (5.1, -0.1), (5.1, 4.1), (-0.1, 4.1)].map(|(x, y)| Vec2::new(x, y));
        let base = WallBase { material: Some("brick".into()), ..Default::default() };
        let trim = WallTrim { corner: 0.12, frieze: 0.2, water_table: 0.1, material: Some("#ffffff".into()), base: Some(base), ..Default::default() };
        for i in 0..4 {
            let mut w = Wall::new(c[i], c[(i + 1) % 4], 0.2);
            w.trim = Some(trim.clone());
            m.push_wall(w);
        }
        let polygon = [(0.0, 0.0), (5.0, 0.0), (5.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room {
            polygon,
            room_type: RoomType::Dining,
            wainscot: Some(Wainscot { style: WainscotStyle::Raised, ..Default::default() }),
            ceiling_beams: Some(CeilingBeams { layout: CeilingBeamLayout::Coffers, molding: 0.06, ..Default::default() }),
            ..Default::default()
        });
        m
    }

    #[test]
    fn every_board_mesh_is_closed_faces_out_and_belongs_to_its_wall_or_room() {
        let scene = Scene3d::build(&house());
        let ours: Vec<&Mesh> = scene.meshes.iter().filter(|m| OURS.iter().any(|p| m.material.starts_with(p))).collect();
        assert!(ours.len() > 20, "{}", ours.len());
        for m in &ours {
            assert!(m.is_manifold() && normals_agree(m) && volume(m) > 0.0, "{}", m.material);
            let kind = if m.material.starts_with("wall-trim") { crate::ObjectKind::Wall } else { crate::ObjectKind::Room };
            assert_eq!(crate::object_key(m).kind, kind, "{}", m.material);
            assert!(scene.materials.contains_key(&m.material), "{}", m.material);
        }
        for part in ["wall-trim-base:finish:brick", "wall-trim-corner:colour:#ffffff", "wainscot-field", "ceiling-beam", "ceiling-beam-molding"] {
            assert!(ours.iter().any(|m| m.material == part), "{part}");
        }
        // The boards go round the house without a gap or an overlap: a ring of the wall's outline.
        let base: f64 = ours.iter().filter(|m| m.material.starts_with("wall-trim-base")).map(|m| volume(m)).sum();
        let ring = (5.4 + 0.16) * (4.4 + 0.16) - 5.4 * 4.4;
        assert!((base - ring * 0.84).abs() < 1e-4, "{base}");
    }

    #[test]
    fn a_change_to_trim_or_panelling_rebuilds_the_same_scene_as_a_full_build() {
        let mut m = house();
        let mut cache = SceneCache::new(&m).0;
        let same = |cache: &mut SceneCache, m: &ArchModel| {
            cache.update(m);
            assert_eq!(cache.scene().digest(), Scene3d::build(m).digest());
        };
        m.walls[1].trim = None;
        same(&mut cache, &m);
        m.rooms[0].wainscot = None;
        same(&mut cache, &m);
        m.walls[2].end.x += 1.0;
        m.walls[3].start.x += 1.0;
        same(&mut cache, &m);
        m.rooms[0].ceiling_beams = Some(CeilingBeams::default());
        same(&mut cache, &m);
    }
}
