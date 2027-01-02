//! Meshes of the boards on walls and ceilings, and the looks of every wooden or masonry part that
//! carries a material of its own.
//!
//! A mesh is named after its part, then the material (`wall-trim-frieze:finish:wood`); [`materials`]
//! gives every such name its definition.

use std::collections::BTreeMap;

use cadcraft_arch::boards::Board;
use cadcraft_arch::frame::{Concrete, ConcretePart, HouseFrame, Member};
use cadcraft_doc::arch::{ArchId, ArchModel, MaterialRef};
use cadcraft_geom::Vec2;

use crate::mesh::Mesh;
use crate::planar::{PlaneZ, push_between};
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
    /// What the names of its meshes start with: `wall-trim`, `wainscot`, `ceiling-beam`, `frame`; all of the name of
    /// concrete.
    pub base: &'static str,
    pub object: ArchId,
    /// The elevation of its level.
    pub level: f64,
    pub boards: Vec<Board>,
    /// The closed paths a molding of this size and material runs along, with their height.
    pub molding: (f64, Option<String>),
    pub paths: Vec<(Vec<Vec2>, f64)>,
}

/// The boards of the walls, then of the rooms, of `model` with the frame `house`.
pub(crate) fn inputs(model: &ArchModel, house: &HouseFrame) -> Vec<(ArchId, BoardsIn)> {
    let mut out = Vec::new();
    for (id, boards) in cadcraft_arch::wall_trim::wall_boards(model) {
        // A wall that shows its studs has no face to trim.
        if model.wall(id).is_some_and(|w| house.shows(model, w)) {
            continue;
        }
        let level = model.wall(id).map_or(0.0, |w| crate::level_for(model, w.base_level).elevation);
        out.push((id, BoardsIn { base: "wall-trim", object: id, level, boards, ..Default::default() }));
    }
    for room in &model.rooms {
        let level = || crate::level_for(model, room.level).elevation;
        if room.wainscot.is_some() {
            let boards = cadcraft_arch::panelling::wainscot_boards(model, room, house);
            out.push((room.id, BoardsIn { base: "wainscot", object: room.id, level: level(), boards, ..Default::default() }));
        }
        // The ceiling goes with the floor's finish, the panels with their walls'.
        if let Some(c) = room.ceiling_beams.as_ref().filter(|_| !cadcraft_arch::frame::room_open(model, room) || house.keeps_ceiling(model, room)) {
            let (boards, paths) = cadcraft_arch::panelling::ceiling_boards(model, room);
            let molding = (c.molding, c.material.clone());
            out.push((room.id, BoardsIn { base: "ceiling-beam", object: room.id, level: level(), boards, molding, paths }));
        }
    }
    out
}

/// The floor frames of the levels without rooms that show them.
pub(crate) fn loose_floors(model: &ArchModel, house: &HouseFrame) -> Vec<(ArchId, BoardsIn)> {
    let mut out = Vec::new();
    for l in &model.levels {
        let Some(members) = house.loose_floor(l.index) else { continue };
        let shown = |m: &&Member| cadcraft_arch::frame::level_shows(model, l.index, cadcraft_arch::poly::centre(&m.board.ring));
        let boards: Vec<Board> = members.iter().filter(shown).map(|m| m.board.clone()).collect();
        let object = ArchId(l.index);
        out.push((object, BoardsIn { base: "frame", object, level: l.elevation, boards, ..Default::default() }));
    }
    out
}

/// The joists over the ceilings under roofs of the rooms that show the frame over them.
pub(crate) fn ceilings(model: &ArchModel, house: &HouseFrame) -> Vec<(ArchId, BoardsIn)> {
    let open = model.rooms.iter().filter(|r| cadcraft_arch::frame::room_open(model, r));
    let one = |room: &cadcraft_doc::arch::Room| {
        let boards = house.ceiling(room.id)?.iter().map(|m| m.board.clone()).collect();
        let level = crate::level_for(model, room.level).elevation;
        Some((room.id, BoardsIn { base: "frame", object: room.id, level, boards, ..Default::default() }))
    };
    open.filter_map(one).collect()
}

/// The concrete round the garages of framed levels, all of it or only where the frame is `shown`.
pub(crate) fn concrete(model: &ArchModel, house: &HouseFrame, shown: bool) -> Vec<(ArchId, BoardsIn)> {
    let shows = |level: u32, c: &Concrete| match c.part {
        ConcretePart::Edge => model.room(c.of).is_some_and(|r| cadcraft_arch::frame::room_open(model, r)),
        ConcretePart::Stem | ConcretePart::Footing => cadcraft_arch::frame::level_shows(model, level, cadcraft_arch::poly::centre(&c.ring)),
    };
    let mut out: Vec<(ArchId, BoardsIn)> = Vec::new();
    for (level, c) in house.concrete().filter(|(level, c)| !shown || shows(*level, c)) {
        let base = match c.part {
            ConcretePart::Edge => "slab",
            ConcretePart::Stem => "foundation",
            ConcretePart::Footing => "footing",
        };
        let board = Board { ring: c.ring.clone(), z: c.z, ..Default::default() };
        match out.iter_mut().find(|(id, i)| *id == c.of && i.base == base) {
            Some((_, i)) => i.boards.push(board),
            None => {
                let level = cadcraft_arch::floor::level_floor(model, level);
                out.push((c.of, BoardsIn { base, object: c.of, level, boards: vec![board], ..Default::default() }));
            }
        }
    }
    out
}

/// One mesh per part and material.
pub(crate) fn meshes(i: &BoardsIn) -> Vec<Mesh> {
    let mut by: BTreeMap<String, Mesh> = BTreeMap::new();
    for b in &i.boards {
        // A ceiling's beams are its only part, and concrete has none.
        let base = if b.part.is_empty() || b.part == "beam" { i.base.to_string() } else { format!("{}-{}", i.base, b.part) };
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

/// The framing `members` of the wall, room or roof `object`, whose level stands at `level`.
pub(crate) fn frame_meshes(object: ArchId, level: f64, members: &[Member]) -> Vec<Mesh> {
    let boards = members.iter().map(|m| m.board.clone()).collect();
    meshes(&BoardsIn { base: "frame", object, level, boards, ..Default::default() })
}

/// One member's mesh, at `level`, named and laid out exactly as the merged frame mesh names it.
///
/// A mesh with no triangle is returned empty; the object number is temporary because IFC pieces
/// know their host object from the frame and do not rely on this placeholder.
pub fn member_mesh(level: f64, m: &Member) -> Mesh {
    frame_meshes(ArchId(0), level, std::slice::from_ref(m)).into_iter().next().unwrap_or_default()
}

/// The way a member runs, for whoever lays its geometry out on its own: along its grain, or up where it
/// stands upright.
pub fn member_run(m: &Member) -> [f64; 3] {
    let b = &m.board;
    let rise = b.tilt.map_or(0.0, |[_, top]| top[0] * b.along.x + top[1] * b.along.y);
    let long = rise.hypot(1.0);
    if b.along == Vec2::ZERO { [0.0, 0.0, 1.0] } else { [b.along.x / long, b.along.y / long, rise / long] }
}

fn board(b: &Board, object: ArchId) -> Mesh {
    let mut mesh = Mesh::new("", object);
    let mut rise = 0.0;
    if let Some([foot, top]) = b.tilt {
        let plane = |[a, b, c]: [f64; 3]| PlaneZ::new(a, b, c);
        if is_cut(b) {
            push_cut(&mut mesh, b, plane(foot), plane(top));
        } else {
            push_between(&mut mesh, &b.ring, &[], plane(foot), plane(top));
        }
        rise = top[0] * b.along.x + top[1] * b.along.y;
    } else if b.bevel > 0.0 {
        push_field(&mut mesh, b);
    } else if is_cut(b) {
        push_cut(&mut mesh, b, PlaneZ::flat(b.z.0), PlaneZ::flat(b.z.1));
    } else {
        push_stack(&mut mesh, &[(b.ring.clone(), b.z.0), (b.ring.clone(), b.z.1)], false, false);
    }
    let long = rise.hypot(1.0);
    along_axis(&mut mesh, if b.along == Vec2::ZERO { [0.0, 0.0, 1.0] } else { [b.along.x / long, b.along.y / long, rise / long] });
    mesh
}

/// Whether something is cut out of the foot or off the top of `b`.
fn is_cut(b: &Board) -> bool {
    !(b.seats.is_empty() && b.trims.is_empty())
}

/// The board `b` with a convex outline, without what is cut out of its foot and off its top.
fn push_cut(mesh: &mut Mesh, b: &Board, foot: PlaneZ, top: PlaneZ) {
    let d = b.along;
    let (lo, hi) = b.ring.iter().map(|p| p.dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), u| (a.min(u), b.max(u)));
    let ends = b.seats.iter().flat_map(|s| [s.from, s.to]).chain(b.trims.iter().flat_map(|t| [t.from, t.to]));
    let mut cuts: Vec<f64> = ends.filter(|u| *u > lo + 1e-5 && *u < hi - 1e-5).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|b, a| *b - *a < 1e-5);
    // The outline with a corner wherever a cut crosses it.
    let mut ring: Vec<Vec2> = Vec::with_capacity(b.ring.len() + 2 * cuts.len());
    for (p, q) in b.ring.iter().zip(b.ring.iter().cycle().skip(1)) {
        ring.push(*p);
        let (u, v) = (p.dot(d), q.dot(d));
        let mut on: Vec<f64> = cuts.iter().map(|c| (c - u) / (v - u)).filter(|t| *t > 1e-9 && *t < 1.0 - 1e-9).collect();
        on.sort_by(f64::total_cmp);
        ring.extend(on.into_iter().map(|t| p.lerp(*q, t)));
    }
    let ends: Vec<f64> = [lo].into_iter().chain(cuts).chain([hi]).collect();
    // The foot and the top between two cuts.
    let slabs: Vec<(PlaneZ, PlaneZ)> = ends
        .windows(2)
        .map(|w| {
            let mid = (w[0] + w[1]) / 2.0;
            let seat = b.seats.iter().filter(|s| s.from <= mid && s.to >= mid).map(|s| s.z).fold(f64::NEG_INFINITY, f64::max);
            let trim = b.trims.iter().find(|t| t.from <= mid && t.to >= mid).map(|t| PlaneZ::new(t.plane[0], t.plane[1], t.plane[2]));
            (if seat.is_finite() { PlaneZ::flat(seat) } else { foot }, trim.unwrap_or(top))
        })
        .collect();
    let at = |p: Vec2, z: f64| [p.x, p.y, z];
    for (k, (foot, top)) in slabs.iter().enumerate() {
        let part: Vec<Vec2> = ring.iter().filter(|p| (ends[k] - 1e-6..=ends[k + 1] + 1e-6).contains(&p.dot(d))).copied().collect();
        for w in part.get(1..).unwrap_or_default().windows(2) {
            let c = [part[0], w[0], w[1]];
            push_triangle(mesh, c.map(|p| at(p, top.z_at(p))));
            push_triangle(mesh, [c[0], c[2], c[1]].map(|p| at(p, foot.z_at(p))));
        }
    }
    // Every height a corner has on the line through it, from `from` to `to`.
    let heights = |p: Vec2, (from, to): (f64, f64)| {
        let u = p.dot(d);
        let beside = ends.iter().position(|c| (c - u).abs() < 1e-6);
        let slabs = beside.into_iter().flat_map(|k| [k.checked_sub(1), Some(k)]).flatten().filter_map(|k| slabs.get(k));
        let own = slabs.flat_map(|(f, t)| [f.z_at(p), t.z_at(p)]).filter(|z| *z > from + 1e-6 && *z < to - 1e-6);
        let mut z: Vec<f64> = own.chain([from, to]).collect();
        z.sort_by(f64::total_cmp);
        z.dedup_by(|b, a| *b - *a < 1e-6);
        z
    };
    for (p, q) in ring.iter().copied().zip(ring.iter().copied().cycle().skip(1)) {
        let u = p.mid(q).dot(d).clamp(lo + 1e-7, hi - 1e-7);
        let Some((foot, top)) = ends.windows(2).position(|w| u > w[0] && u < w[1]).and_then(|k| slabs.get(k)) else { continue };
        let on = |p: Vec2| heights(p, (foot.z_at(p), top.z_at(p)));
        zip(mesh, (p, &on(p)), (q, &on(q)));
    }
    for (k, w) in slabs.windows(2).enumerate() {
        let on: Vec<Vec2> = ring.iter().filter(|p| (p.dot(d) - ends[k + 1]).abs() < 1e-6).copied().collect();
        let [p, q] = on.as_slice() else { continue };
        let (p, q) = if (*q - *p).dot(d.perp()) > 0.0 { (*p, *q) } else { (*q, *p) };
        // From the right side to the left one: such a face looks back along the board, as where its foot goes up or its
        // top does.
        for (a, b, foot) in [(w[0].0, w[1].0, true), (w[0].1, w[1].1, false)] {
            let step = |p: Vec2| (a.z_at(p), b.z_at(p));
            let line = |p: Vec2| {
                let (a, b) = step(p);
                if (a - b).abs() < 1e-6 { vec![a] } else { vec![a.min(b), a.max(b)] }
            };
            let (left, right) = (line(p), line(q));
            let mid = step(p.mid(q));
            if (mid.1 > mid.0) == foot { zip(mesh, (p, &left), (q, &right)) } else { zip(mesh, (q, &right), (p, &left)) }
        }
    }
}

/// The upright face between the heights over `p` and those over `q`, seen from outside with `p` on its left.
fn zip(mesh: &mut Mesh, (p, left): (Vec2, &[f64]), (q, right): (Vec2, &[f64])) {
    let at = |p: Vec2, z: f64| [p.x, p.y, z];
    let (mut i, mut k) = (0, 0);
    while i + 1 < left.len() || k + 1 < right.len() {
        let (a, b) = (at(p, left[i]), at(q, right[k]));
        // The shorter step first, so that no piece is thin.
        let go_left = i + 1 < left.len() && (k + 1 >= right.len() || left[i + 1] - left[0] <= right[k + 1] - right[0]);
        if go_left {
            i += 1;
            push_triangle(mesh, [a, b, at(p, left[i])]);
        } else {
            k += 1;
            push_triangle(mesh, [a, b, at(q, right[k])]);
        }
    }
}

/// Append the triangle `c`, counter-clockwise seen from outside.
fn push_triangle(mesh: &mut Mesh, c: [[f64; 3]; 3]) {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let (e, f) = (sub(c[1], c[0]), sub(c[2], c[0]));
    let n = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if !(len > 1e-14) {
        return;
    }
    let base = mesh.positions.len() as u32;
    for p in c {
        mesh.positions.push(p.map(|v| v as f32));
        mesh.normals.push(n.map(|v| (v / len) as f32));
        mesh.uvs.push([0.0, 0.0]);
    }
    mesh.indices.extend([base, base + 1, base + 2]);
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
const OURS: [&str; 11] =
    ["column", "girder", "frame-", "wall-cast", "wall-face", "window-", "door-", "garage-", "wall-trim", "wainscot", "ceiling-beam"];

/// Whether `part`, the name of a mesh up to its material, has UVs along its grain. The plain post, beam and
/// window frame are laid out by `paint`, and so is the face of a wall's layer.
pub(crate) fn is_ours(part: &str) -> bool {
    !matches!(part, "column" | "girder" | crate::wall_faces::FACE)
        && (part.contains("-trim-") || OURS.iter().filter(|p| !p.ends_with('-') || **p == "frame-").any(|p| part.starts_with(p)))
}

/// The look of a part with no material of its own; `None` for the timber parts, which the renderers
/// know by name.
fn plain_def(base: &str) -> Option<MaterialDef> {
    let (c, roughness) = match base {
        "column-pier" | "wall-trim-base" => ([0.32, 0.29, 0.26, 1.0], 0.9),
        "column-cap" | "wall-trim-cap" => ([0.5, 0.49, 0.46, 1.0], 0.9),
        b if b.starts_with("column") || b.starts_with("girder") => return None,
        // A door's or a window's own parts keep the looks the renderers give them by name.
        b if ["window-", "door-", "garage-"].iter().any(|p| b.starts_with(p)) && !b.contains("-trim-") => return None,
        b if b.starts_with("frame-") => ([0.62, 0.42, 0.22, 1.0], 0.7),
        b if b.starts_with("ceiling-beam") => ([0.46, 0.26, 0.12, 1.0], 0.6),
        _ => ([0.84, 0.83, 0.79, 1.0], 0.5),
    };
    Some(MaterialDef { base_color: c, roughness, ..Default::default() })
}

/// The timber of a new wall's frame: lighter than the existing timber (`plain_def`), so the
/// two read apart in the 3D view and in greyscale. The mesh keeps its name; only the material
/// carries the status, through the `:new` suffix `materials` writes below.
const NEW_FRAME: [f32; 4] = [0.85, 0.66, 0.38, 1.0];

/// Add the definitions, with their pictures, of the materials of these parts to `scene`.
pub(crate) fn materials(model: &ArchModel, scene: &mut Scene3d) {
    // A frame mesh of a host that reads new carries the status in its material, so the
    // definition below can colour it apart from the existing timber. A drawing without
    // marks renames nothing and writes the same materials as before.
    for mesh in &mut scene.meshes {
        if mesh.material.starts_with("frame-") && !mesh.material.contains(':') {
            let kind = match crate::incremental::object_kind_of(mesh) {
                crate::ObjectKind::Wall => "wall",
                crate::ObjectKind::Room => "room",
                crate::ObjectKind::Roof => "roof",
                _ => "",
            };
            if !kind.is_empty() && model.effective_status(kind, mesh.object) == Some(cadcraft_doc::arch::ObjectStatus::New) {
                mesh.material.push_str(":new");
            }
        }
    }
    let ours = |n: &&String| OURS.iter().any(|p| n.starts_with(p));
    let names: std::collections::BTreeSet<String> = scene.meshes.iter().map(|m| &m.material).filter(ours).cloned().collect();
    for name in names {
        let (base, key) = name.split_once(':').unwrap_or((&name, ""));
        let def = if base.starts_with("frame-") && key == "new" {
            Some(MaterialDef { base_color: NEW_FRAME, roughness: 0.7, ..Default::default() })
        } else {
            MaterialRef::parse(key).map(|m| crate::paint::ref_def(model, &m)).or_else(|| plain_def(base))
        };
        let Some(def) = def else { continue };
        crate::paint::add_images(model, scene, &def);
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
    fn a_board_with_a_seat_is_one_closed_solid_without_what_is_cut_out() {
        let at = |x: f64, y: f64| Vec2::new(x, y);
        let square = vec![at(0.0, 0.0), at(3.0, 0.0), at(3.0, 0.04), at(0.0, 0.04)];
        let slanted = vec![at(0.0, 0.0), at(3.0, 0.0), at(3.1, 0.02), at(3.0, 0.04), at(0.05, 0.04)];
        // Rises 0.5 for each metre; the plate's top is 0.25 up, from 0.4 on.
        for (ring, area) in [(square, 0.12), (slanted, 0.12 - 0.001 + 0.002)] {
            for seats in [vec![(0.4, 0.5)], vec![(0.4, 0.5), (2.0, 2.05)], vec![(0.0, 0.1)], vec![(2.9, 3.2)]] {
                let foot = [0.5, 0.0, 0.0];
                let seat = |(from, to): &(f64, f64)| cadcraft_arch::boards::Seat::new((*from, *to), 0.5 * to);
                let seats: Vec<_> = seats.iter().map(seat).collect();
                let b = Board { ring: ring.clone(), z: (0.0, 0.2), along: Vec2::X, tilt: Some([foot, [0.5, 0.0, 0.2]]), seats, ..Default::default() };
                let mesh = board(&b, ArchId(0));
                assert!(mesh.is_manifold() && normals_agree(&mesh), "{:?} {:?}", b.ring, b.seats);
                let gone = area * 0.2 - volume(&mesh);
                let within = |s: &cadcraft_arch::boards::Seat| 0.5 * 0.5 * (s.to - s.from).powi(2) * 0.04;
                let want: f64 = b.seats.iter().map(within).sum();
                let most = if b.seats.iter().any(|s| s.from < 0.1 || s.to > 2.9) { want } else { 0.0 };
                assert!((gone - want).abs() < 1e-6 + most, "{gone} {want}");
            }
        }
    }

    /// The house with a gable roof on it, its framing shown.
    fn framed() -> ArchModel {
        let mut m = house();
        m.walls[1].roof_directive = cadcraft_doc::arch::RoofDirective::Gable;
        m.walls[3].roof_directive = cadcraft_doc::arch::RoofDirective::Gable;
        m.push_opening(cadcraft_doc::arch::Opening { offset: 2.5, ..Default::default() });
        let roof = cadcraft_arch::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
        m.roofs.push(roof);
        m.frame = Some(cadcraft_doc::arch::FrameSettings { enabled: true, whole: true, ..Default::default() });
        m
    }

    #[test]
    fn framing_takes_the_place_of_the_finish_and_every_member_is_a_closed_solid() {
        let m = framed();
        let scene = Scene3d::build(&m);
        let frame: Vec<&Mesh> = scene.meshes.iter().filter(|m| m.material.starts_with("frame-")).collect();
        for m in &frame {
            assert!(m.is_manifold() && normals_agree(m) && volume(m) > 0.0, "{}", m.material);
        }
        let kind = |name: &str| frame.iter().find(|m| m.material == name).map(|m| crate::object_key(m).kind);
        use crate::ObjectKind::{Roof, Room, Wall};
        for (name, want) in [("frame-stud", Wall), ("frame-header", Wall), ("frame-joist", Room), ("frame-rafter", Roof), ("frame-ridge", Roof)] {
            assert_eq!(kind(name), Some(want), "{name}");
        }
        assert_eq!(crate::object_key(&Mesh::new("frame-roof-trimmer", ArchId(0))).kind, Roof, "beside a skylight");
        let finish = |m: &&Mesh| ["wall", "floor", "roof", "wainscot", "ceiling"].iter().any(|p| m.material.starts_with(p));
        assert_eq!(scene.meshes.iter().find(finish).map(|m| m.material.as_str()), None);
        // The piece that stands for a lintel in a finished wall gives way to the header.
        assert!(!scene.meshes.iter().any(|m| m.material.ends_with("-header") && !m.material.starts_with("frame-")));
        assert!(scene.meshes.iter().any(|m| m.material.starts_with("door-")), "the door stays");
        // The gable studs go up under the roof; the rafters lie inside its thickness.
        let top = |name: &str| frame.iter().filter(|m| m.material == name).map(|m| m.bounds().max[2]).fold(0.0, f64::max);
        assert!(top("frame-stud") > 2.6 && top("frame-stud") < top("frame-rafter"), "{} {}", top("frame-stud"), top("frame-rafter"));
        let bare = Scene3d::build(&ArchModel { frame: None, ..m.clone() });
        let roof = bare.meshes.iter().filter(|m| m.material.starts_with("roof")).map(|m| m.bounds().max[2]).fold(0.0, f64::max);
        assert!(top("frame-rafter") <= roof + 1e-4, "{} {roof}", top("frame-rafter"));
    }

    #[test]
    fn a_new_walls_frame_is_coloured_apart_through_its_material() {
        let m = framed();
        let bare = Scene3d::build(&m);
        assert!(!bare.materials.keys().any(|k| k.contains(":new")), "no marks: no new-work material");
        let mut marked = m.clone();
        marked.set_status("wall", ArchId(1), Some(cadcraft_doc::arch::ObjectStatus::New));
        let scene = Scene3d::build(&marked);
        let (existing, fresh) =
            (scene.materials.get("frame-stud").expect("existing timber"), scene.materials.get("frame-stud:new").expect("new-work timber"));
        assert!(
            fresh.base_color[..3].iter().zip(existing.base_color[..3].iter()).all(|(a, b)| a > b),
            "new studs are lighter: {fresh:?} vs {existing:?}"
        );
        let fresh_mesh = scene.meshes.iter().find(|m| m.material == "frame-stud:new").expect("a new-work stud mesh");
        assert_eq!(crate::object_key(fresh_mesh).kind, crate::ObjectKind::Wall, "the mesh is still found as its wall's");
        assert_eq!(
            scene.meshes.iter().filter(|m| m.material.starts_with("frame-stud")).count(),
            bare.meshes.iter().filter(|m| m.material.starts_with("frame-stud")).count(),
            "colouring adds no stud"
        );
    }

    /// What stands on a wall goes with the wall's finish, not with the floor's.
    #[test]
    fn wainscot_and_moldings_show_on_finished_walls_only() {
        use cadcraft_doc::arch::{FrameArea, FrameSettings, MoldingKind, RoomMolding};
        let mut m = framed();
        let profile = cadcraft_arch::molding_profile::default_profile(MoldingKind::Base);
        m.rooms[0].moldings = vec![RoomMolding { kind: MoldingKind::Base, profile, ..Default::default() }];
        let shown = |f: FrameSettings| {
            let mut m = m.clone();
            m.frame = Some(f);
            let scene = Scene3d::build(&m);
            let count = |p: &str| scene.meshes.iter().filter(|x| x.material.starts_with(p)).count() > 0;
            (count("wainscot"), count("molding-"), count("frame-stud"), count("frame-joist"))
        };
        let house = || FrameSettings { enabled: true, whole: true, ..Default::default() };
        assert_eq!(shown(house()), (false, false, true, true));
        assert_eq!(shown(FrameSettings { floors: false, ..house() }), (false, false, true, false), "nothing floats before the studs");
        assert_eq!(shown(FrameSettings { walls: false, ..house() }), (true, true, false, true), "the walls are finished");
        // One wall shows its studs: the other three keep their panels.
        let ring = [(-1.0, -1.0), (7.0, -1.0), (7.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.frame = Some(FrameSettings { enabled: true, areas: vec![FrameArea { ring, ..Default::default() }], ..Default::default() });
        let scene = Scene3d::build(&m);
        let low = |p: &str| scene.meshes.iter().filter(|x| x.material.starts_with(p)).map(|x| x.bounds().min[1]).fold(f64::INFINITY, f64::min);
        assert!(low("frame-stud") < 0.1 && low("wainscot") >= -1e-6 && low("molding-") >= -1e-6, "{} {}", low("wainscot"), low("molding-"));
        let on_south = |p: &str| {
            let flat = |x: &Mesh| x.material.starts_with(p) && x.positions.iter().any(|q| q[1] < 0.105 && q[0] > 1.0 && q[0] < 4.0);
            scene.meshes.iter().filter(|x| flat(x)).count()
        };
        assert_eq!((on_south("wainscot"), on_south("molding-")), (0, 0));
        assert!(!cadcraft_arch::molding_runs::room_runs(&m, &m.rooms[0]).is_empty(), "the schedule still counts them");
    }

    /// A jog too short for studs keeps its finish: its trim, its panels and its molding stay with it.
    #[test]
    fn a_wall_without_room_for_studs_keeps_what_is_on_its_finish() {
        use cadcraft_doc::arch::{FrameSettings, MoldingKind, RoomMolding};
        let points = |c: &[(f64, f64)]| c.iter().map(|(x, y)| Vec2::new(*x, *y)).collect::<Vec<_>>();
        let mut m = ArchModel { rooms: house().rooms, ..Default::default() };
        let c = points(&[(-0.1, -0.1), (2.4, -0.1), (2.4, 0.0), (5.1, 0.0), (5.1, 4.1), (-0.1, 4.1)]);
        for i in 0..6 {
            m.push_wall(Wall { trim: house().walls[0].trim.clone(), ..Wall::new(c[i], c[(i + 1) % 6], 0.2) });
        }
        m.rooms[0].polygon = points(&[(0.0, 0.0), (2.3, 0.0), (2.3, 0.1), (5.0, 0.1), (5.0, 4.0), (0.0, 4.0)]);
        let profile = cadcraft_arch::molding_profile::default_profile(MoldingKind::Base);
        m.rooms[0].moldings = vec![RoomMolding { kind: MoldingKind::Base, profile, ..Default::default() }];
        // What is within the jog, and what is beside another wall.
        let on = |m: &ArchModel, p: &str| {
            let scene = Scene3d::build(m);
            let points = scene.meshes.iter().filter(|x| x.material.starts_with(p)).flat_map(|x| x.positions.clone()).collect::<Vec<_>>();
            let jog = points.iter().filter(|q| (q[0] - 2.4).abs() < 0.25 && q[1] > -0.25 && q[1] < 0.15).count();
            (jog > 0, points.len() > jog)
        };
        let parts = ["wall-trim-corner", "wainscot", "molding-"];
        for p in parts {
            assert_eq!(on(&m, p), (true, true), "{p}");
        }
        m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
        for p in parts {
            assert_eq!(on(&m, p), (true, false), "{p}");
        }
        let mut cache = SceneCache::new(&m).0;
        m.walls[1].thickness = 0.15;
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest());
    }

    #[test]
    fn one_area_shows_one_roof_slope_and_the_cache_follows_the_switch() {
        let mut m = framed();
        let mut cache = SceneCache::new(&m).0;
        let ring = [(-2.0, -2.0), (8.0, -2.0), (8.0, 1.5), (-2.0, 1.5)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        let area = cadcraft_doc::arch::FrameArea { ring, ..Default::default() };
        m.frame = Some(cadcraft_doc::arch::FrameSettings { enabled: true, areas: vec![area], walls: false, floors: false, ..Default::default() });
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest());
        let count = |p: &str| cache.scene().meshes.iter().filter(|m| m.material.starts_with(p)).count();
        assert_eq!((count("roof"), count("frame-rafter"), count("frame-stud")), (1, 1, 0), "one slope is open, the other covered");
        m.frame = None;
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest());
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
