//! Finished faces in the 3D build (phase 13): a wall's exterior face, a roof's covering, a wood
//! floor. An object without a finish is built exactly as before.

use crate::mesh::Mesh;
use crate::texture::texture;
use crate::uv::face_uvs;
use cadcraft_doc::Wall;
use cadcraft_doc::arch::Finish;
use cadcraft_doc::arch::paint::Side;

/// Maximum angle (degrees) between a triangle's plan normal and the wall's side normal.
pub(crate) const FACE_ANGLE_DEG: f64 = 5.0;
/// How far (metres) a triangle's centroid may lie off the side plane.
pub(crate) const PLANE_TOL: f64 = 0.002;

/// The mesh with only the triangles whose `keep` flag equals `want` (all vertices kept, so vertex
/// order is unchanged).
pub(crate) fn pick(mesh: &Mesh, keep: &[bool], want: bool) -> Mesh {
    let mut out = Mesh { indices: Vec::new().into(), ..mesh.clone() };
    for (tri, k) in mesh.indices.chunks_exact(3).zip(keep) {
        if *k == want {
            out.indices.extend_from_slice(tri);
        }
    }
    out
}

/// Split a wall mesh into the triangles facing `side` (left or right of start -> end, at
/// ±thickness/2) and the rest. Every triangle lands in exactly one of the two meshes. If no triangle
/// faces `side` the side mesh is empty and the rest is the original mesh.
pub(crate) fn split_side(wall: &Wall, mesh: &Mesh, side: Side) -> (Mesh, Mesh) {
    let (dx, dy) = (wall.end.x - wall.start.x, wall.end.y - wall.start.y);
    let len = (dx * dx + dy * dy).sqrt();
    if !(len.is_finite() && len > 1e-9 && wall.thickness.is_finite()) {
        return (Mesh { indices: Vec::new().into(), ..mesh.clone() }, mesh.clone());
    }
    let (rx, ry) = match side {
        Side::Right => (dy / len, -dx / len),
        Side::Left => (-dy / len, dx / len),
    };
    // Each face lies half a thickness out along its own side normal.
    let target = wall.thickness / 2.0;
    let cos_max = FACE_ANGLE_DEG.to_radians().cos();
    let pos = |i: u32| mesh.positions.get(i as usize).map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
    let mut keep = Vec::with_capacity(mesh.indices.len() / 3);
    for tri in mesh.indices.chunks_exact(3) {
        let (Some(&i0), Some(&i1), Some(&i2)) = (tri.first(), tri.get(1), tri.get(2)) else {
            keep.push(false);
            continue;
        };
        let (Some(a), Some(b), Some(c)) = (pos(i0), pos(i1), pos(i2)) else {
            keep.push(false);
            continue;
        };
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let nx = e1[1] * e2[2] - e1[2] * e2[1];
        let ny = e1[2] * e2[0] - e1[0] * e2[2];
        let plan = (nx * nx + ny * ny).sqrt();
        let facing = plan.is_finite() && plan > 1e-18 && (nx * rx + ny * ry) / plan >= cos_max;
        let (cx, cy) = ((a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0);
        let dist = (cx - wall.start.x) * rx + (cy - wall.start.y) * ry;
        keep.push(facing && (dist - target).abs() <= PLANE_TOL);
    }
    if !keep.iter().any(|&k| k) {
        return (Mesh { indices: Vec::new().into(), ..mesh.clone() }, mesh.clone());
    }
    let side = pick(mesh, &keep, true);
    let rest = pick(mesh, &keep, false);
    (side, rest)
}

/// Split a wall's mesh in two when the wall has a finish: the triangles of the exterior face (right
/// of start -> end, at +thickness/2, facing the right normal) go to a second mesh with material
/// `wall-<finish>` and face-aligned UVs; everything else keeps the mesh's material. Without a finish
/// (or a finish that is not a wall finish) the mesh comes back unchanged. Every triangle lands in
/// exactly one of the two meshes.
pub fn split_exterior_face(wall: &Wall, outer: Side, mesh: Mesh) -> (Mesh, Option<Mesh>) {
    let Some(finish) = wall.finish.filter(|f| f.for_walls()) else {
        return (mesh, None);
    };
    let (side, rest) = split_side(wall, &mesh, outer);
    if side.indices.is_empty() {
        return (mesh, None);
    }
    let mut outer = face_uvs(&side, texture(finish).tile);
    outer.material = format!("wall-{}", finish.name());
    (rest, Some(outer))
}

/// A roof plane's mesh under `covering`: material `roof-<finish>` and face-aligned UVs.
pub fn cover_roof(mesh: Mesh, covering: Option<Finish>) -> Mesh {
    restyle(mesh, covering.filter(|f| f.for_roofs()), "roof")
}

/// A room's floor mesh under `floor_finish`: material `floor-<finish>` and face-aligned UVs.
pub fn finish_floor(mesh: Mesh, finish: Option<Finish>) -> Mesh {
    restyle(mesh, finish.filter(|f| f.for_floors()), "floor")
}

/// A room's floor mesh: its own floor finish if it fits floors, else the floor of its room type's
/// template ([`cadcraft_arch::room_finish::template`]). A structural slab (material `slab`) takes
/// only an explicit finish, never the template. A deck's boards keep their own material: a deck
/// room takes no floor finish, so nothing renames its `deck` mesh.
pub fn room_floor(mesh: Mesh, room: &cadcraft_doc::arch::Room) -> Mesh {
    if mesh.material.starts_with("deck") {
        return mesh;
    }
    let template = (mesh.material == "floor").then(|| cadcraft_arch::room_finish::template(room.room_type).floor);
    finish_floor(mesh, room.floor_finish.filter(|f| f.for_floors()).or(template))
}

fn restyle(mesh: Mesh, finish: Option<Finish>, prefix: &str) -> Mesh {
    let Some(f) = finish else {
        return mesh;
    };
    let mut out = face_uvs(&mesh, texture(f).tile);
    out.material = format!("{prefix}-{}", f.name());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scene3d, SceneCache};
    use cadcraft_doc::arch::{Roof, RoofPlane, Room};
    use cadcraft_doc::{ArchId, ArchModel};
    use cadcraft_geom::Vec2;

    fn ring(finish: Option<Finish>) -> ArchModel {
        let pts = [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
        let mut model = ArchModel::default();
        for i in 0..4usize {
            let (a, b) = (pts[i], pts[(i + 1) % 4]);
            model.walls.push(Wall {
                id: ArchId(i as u32),
                start: Vec2::new(a.0, a.1),
                end: Vec2::new(b.0, b.1),
                thickness: 0.2,
                height: 2.4,
                finish,
                ..Default::default()
            });
        }
        model
    }

    fn tris(scene: &Scene3d, id: ArchId, material: &str) -> usize {
        scene.meshes.iter().filter(|m| m.object == id && m.material == material).map(|m| m.indices.len() / 3).sum()
    }

    /// Each triangle as its sorted vertex positions (as bits), for comparing across meshes.
    fn keys(m: &Mesh) -> Vec<Vec<[u32; 3]>> {
        m.indices
            .chunks_exact(3)
            .map(|t| {
                let mut v: Vec<[u32; 3]> = t.iter().filter_map(|&i| m.positions.get(i as usize)).map(|p| p.map(f32::to_bits)).collect();
                v.sort();
                v
            })
            .collect()
    }

    #[test]
    fn exterior_face_split_keeps_every_triangle_once() {
        let model = ring(None);
        let whole = Scene3d::build(&model);
        let wall = &model.walls[0];
        let mesh = whole.meshes.iter().find(|m| m.object == wall.id && m.material == "wall").cloned();
        let mesh = mesh.expect("wall mesh");
        let total = mesh.indices.len() / 3;
        assert!(total > 0);
        let mut finished = wall.clone();
        finished.finish = Some(Finish::Brick);
        let (rest, outer) = split_exterior_face(&finished, Side::Right, mesh.clone());
        let outer = outer.expect("exterior face");
        assert_eq!(rest.indices.len() / 3 + outer.indices.len() / 3, total);
        assert!(!outer.indices.is_empty());
        let mut all = keys(&mesh);
        let mut got = keys(&rest);
        got.extend(keys(&outer));
        all.sort();
        got.sort();
        assert_eq!(all, got);
        // No finish, or a roof-only finish: the mesh comes back untouched.
        let (same, none) = split_exterior_face(wall, Side::Right, mesh.clone());
        assert!(none.is_none() && same.indices == mesh.indices && same.material == mesh.material);
        finished.finish = Some(Finish::Shingles);
        assert!(split_exterior_face(&finished, Side::Right, mesh).1.is_none());
    }

    #[test]
    fn a_ccw_ring_with_brick_faces_outwards() {
        let model = ring(Some(Finish::Brick));
        let scene = Scene3d::build(&model);
        let bricks: Vec<&Mesh> = scene.meshes.iter().filter(|m| m.material == "wall-brick").collect();
        assert_eq!(bricks.len(), 4);
        for m in bricks {
            assert_eq!(m.uvs.len(), m.positions.len());
            for tri in m.indices.chunks_exact(3) {
                let p = |k: usize| tri.get(k).and_then(|&i| m.positions.get(i as usize)).copied().unwrap_or([0.0; 3]);
                let c = [(p(0)[0] + p(1)[0] + p(2)[0]) / 3.0, (p(0)[1] + p(1)[1] + p(2)[1]) / 3.0];
                let n = tri.first().and_then(|&i| m.normals.get(i as usize)).copied().unwrap_or([0.0; 3]);
                // Outward: the normal points away from the ring centre (3, 2).
                assert!(n[0] * (c[0] - 3.0) + n[1] * (c[1] - 2.0) > 0.0, "normal {n:?} at {c:?}");
            }
        }
        // The inside faces stay "wall".
        for w in &model.walls {
            assert!(tris(&scene, w.id, "wall") > 0);
        }
        assert!(scene.meshes.iter().all(|m| crate::probe::part_of(m) == "wall"));
    }

    #[test]
    fn unfinished_walls_are_unchanged() {
        let model = ring(None);
        let scene = Scene3d::build(&model);
        assert_eq!(scene.meshes.len(), 4);
        assert!(scene.meshes.iter().all(|m| m.material == "wall"));
        // Toggling a finish on and off returns the very same digest.
        let mut on = model.clone();
        on.walls[1].finish = Some(Finish::Siding);
        assert_ne!(Scene3d::build(&on).digest(), scene.digest());
        on.walls[1].finish = None;
        assert_eq!(Scene3d::build(&on).digest(), scene.digest());
    }

    #[test]
    fn roof_covering_takes_the_roof_planes() {
        let plane = RoofPlane {
            ring: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 3.0), Vec2::new(0.0, 3.0)],
            slope: 0.5,
            thickness: 0.2,
            eave_z: 2.4,
            fascia_depth: 0.1,
            soffit_depth: 0.1,
            base_edge: [0.0, 0.0, 6.0, 0.0],
            ..Default::default()
        };
        let mut roof = Roof { fascia: true, soffit: true, planes: vec![plane], ..Default::default() };
        let plain = crate::roof::roof_meshes(&roof, 2.4);
        assert!(plain.iter().any(|m| m.material == "roof"));
        roof.covering = Some(Finish::Shingles);
        let covered = crate::roof::roof_meshes(&roof, 2.4);
        assert_eq!(plain.len(), covered.len());
        let planes: Vec<&Mesh> = covered.iter().filter(|m| m.material == "roof-shingles").collect();
        assert_eq!(planes.len(), plain.iter().filter(|m| m.material == "roof").count());
        assert!(planes.iter().all(|m| m.uvs.len() == m.positions.len() && crate::probe::part_of(m) == "roof"));
        // Fascia and soffit are unchanged.
        let rest = |v: &[Mesh]| {
            v.iter().filter(|m| m.material != "roof" && !m.material.starts_with("roof-")).map(|m| (m.material.clone(), keys(m))).collect::<Vec<_>>()
        };
        assert!(!rest(&plain).is_empty());
        assert_eq!(rest(&plain), rest(&covered));
        // A wall-only finish does not cover a roof.
        roof.covering = Some(Finish::Brick);
        assert!(crate::roof::roof_meshes(&roof, 2.4).iter().all(|m| m.material != "roof-brick"));
    }

    #[test]
    fn wood_floor_takes_the_room_floor() {
        let mut model = ArchModel::default();
        model.rooms.push(Room {
            id: ArchId(1),
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            ..Default::default()
        });
        // A room of type Other takes the wood template, so the floor is wood with or without the field.
        let plain = Scene3d::build(&model);
        assert!(plain.meshes.iter().any(|m| m.material == "floor-wood"));
        model.rooms[0].floor_finish = Some(Finish::Wood);
        let wood = Scene3d::build(&model);
        assert!(wood.meshes.iter().all(|m| m.material != "floor"));
        let floor = wood.meshes.iter().find(|m| m.material == "floor-wood").expect("wood floor");
        assert_eq!(floor.uvs.len(), floor.positions.len());
        assert_eq!(crate::probe::part_of(floor), "floor");
        assert_eq!(crate::probe::mesh_label(floor), cadcraft_doc::arch::room_label(ArchId(1)));
        assert_eq!(wood.floors, plain.floors);
        assert_eq!(wood.ceilings, plain.ceilings);
        assert_eq!(crate::object_key(floor).kind, crate::ObjectKind::Room);
        // A brick floor is not a floor finish: the type's template floor shows instead.
        model.rooms[0].floor_finish = Some(Finish::Brick);
        assert!(Scene3d::build(&model).meshes.iter().any(|m| m.material == "floor-wood"));
    }

    fn typed_room(t: cadcraft_doc::arch::RoomType) -> ArchModel {
        let mut model = ArchModel::default();
        model.rooms.push(Room {
            id: ArchId(1),
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            room_type: t,
            ..Default::default()
        });
        model
    }

    fn floor_materials(scene: &Scene3d) -> Vec<String> {
        scene.meshes.iter().filter(|m| crate::probe::part_of(m) == "floor").map(|m| m.material.clone()).collect()
    }

    #[test]
    fn a_typed_room_floor_is_its_template_finish() {
        use cadcraft_doc::arch::RoomType;
        for (t, want) in [
            (RoomType::Garage, "floor-concrete"),
            (RoomType::Bath, "floor-tile"),
            (RoomType::Bedroom, "floor-carpet"),
            (RoomType::Living, "floor-wood"),
        ] {
            let scene = Scene3d::build(&typed_room(t));
            assert!(floor_materials(&scene).iter().any(|m| m == want), "{t:?} {:?}", floor_materials(&scene));
        }
        // Retyping rebuilds the floor incrementally and matches a fresh build.
        let model = typed_room(RoomType::Bath);
        let (mut cache, _) = SceneCache::new(&model);
        let mut next = model.clone();
        next.rooms[0].room_type = RoomType::Garage;
        cache.update(&next);
        assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest());
        assert!(floor_materials(cache.scene()).iter().any(|m| m == "floor-concrete"));
    }

    #[test]
    fn explicit_floor_finish_wins() {
        use cadcraft_doc::arch::RoomType;
        let mut model = typed_room(RoomType::Garage);
        model.rooms[0].floor_finish = Some(Finish::Carpet);
        let scene = Scene3d::build(&model);
        assert!(floor_materials(&scene).iter().any(|m| m == "floor-carpet"));
        assert!(floor_materials(&scene).iter().all(|m| m != "floor-concrete"));
    }

    #[test]
    fn paint_still_wins() {
        use cadcraft_doc::arch::{MaterialRef, Paint, RoomType, Surface};
        let mut model = typed_room(RoomType::Bath);
        let key = Surface::RoomFloor(ArchId(1)).key();
        model.paints.insert(key.clone(), Paint { material: Some(MaterialRef::Colour([200, 30, 30])), ..Default::default() });
        let scene = Scene3d::build(&model);
        assert!(scene.meshes.iter().any(|m| m.material == format!("paint:{key}")));
        assert!(floor_materials(&scene).iter().all(|m| m != "floor-tile"));
    }

    #[test]
    fn wall_and_ceiling_meshes_unchanged_by_the_template() {
        use cadcraft_doc::arch::RoomType;
        // Wall and ceiling meshes are identical whatever the room's type; only the floor differs.
        let mut a = ring(None);
        a.rooms.push(Room {
            id: ArchId(10),
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
            ..Default::default()
        });
        let mut b = a.clone();
        b.rooms[0].room_type = RoomType::Garage;
        let (sa, sb) = (Scene3d::build(&a), Scene3d::build(&b));
        let rest =
            |s: &Scene3d| s.meshes.iter().filter(|m| crate::probe::part_of(m) != "floor").map(|m| (m.material.clone(), keys(m))).collect::<Vec<_>>();
        assert_eq!(rest(&sa), rest(&sb));
        assert!(
            sa.meshes
                .iter()
                .filter(|m| m.material.starts_with("wall") || m.material.starts_with("ceiling"))
                .all(|m| !m.material.contains("drywall") && !m.material.contains("plaster"))
        );
        assert_ne!(floor_materials(&sa), floor_materials(&sb));
    }

    #[test]
    fn finish_change_rebuilds_only_that_wall() {
        let model = ring(None);
        let (mut cache, _) = SceneCache::new(&model);
        let mut next = model.clone();
        next.walls[2].finish = Some(Finish::Wood);
        let stats = cache.update(&next);
        assert!(stats.incremental);
        assert_eq!(stats.rebuilt, 1);
        assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest());
        assert!(cache.scene().meshes.iter().any(|m| m.material == "wall-wood" && m.object == ArchId(2)));
        next.walls[2].finish = None;
        let back = cache.update(&next);
        assert_eq!(back.rebuilt, 1);
        assert_eq!(cache.scene().digest(), Scene3d::build(&model).digest());
    }

    /// A wall the splitter cannot read — zero length, a NaN coordinate, no thickness, a huge
    /// thickness — leaves its mesh exactly as it was rather than guessing at a face. So does an
    /// empty mesh, which has no triangle to face outwards.
    #[test]
    fn split_exterior_face_survives_hostile_walls() {
        let good = Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(6.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            finish: Some(Finish::Brick),
            ..Default::default()
        };
        let ring = vec![Vec2::new(0.0, -0.1), Vec2::new(6.0, -0.1), Vec2::new(6.0, 0.1), Vec2::new(0.0, 0.1)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, 2.4);
        assert!(!mesh.positions.is_empty(), "the test mesh has triangles");

        let hostile = [
            Wall { end: good.start, ..good.clone() },
            Wall { start: Vec2::new(f64::NAN, 0.0), ..good.clone() },
            Wall { end: Vec2::new(f64::NAN, 1.0), ..good.clone() },
            Wall { thickness: 0.0, ..good.clone() },
            Wall { thickness: f64::NAN, ..good.clone() },
            Wall { thickness: 1e300, ..good.clone() },
        ];
        for wall in hostile {
            let (rest, outer) = split_exterior_face(&wall, Side::Right, mesh.clone());
            assert!(outer.is_none(), "a wall the splitter cannot read splits nothing");
            assert_eq!(rest.indices, mesh.indices, "the whole mesh comes back");
            assert_eq!(rest.material, mesh.material);
            assert_eq!(rest.object, mesh.object);
        }

        let (rest, outer) = split_exterior_face(&good, Side::Right, Mesh::new("wall", ArchId(1)));
        assert!(outer.is_none(), "an empty mesh has no exterior face");
        assert!(rest.indices.is_empty());
    }

    /// The split conserves every triangle for each wall finish, and the exterior mesh takes the
    /// finish's own material name, its object id and face-aligned UVs; its part and owner are the
    /// wall's.
    #[test]
    fn split_exterior_face_keeps_every_triangle_for_every_wall_finish() {
        let model = ring(None);
        let scene = Scene3d::build(&model);
        let mesh = scene.meshes.iter().find(|m| m.object == ArchId(0) && m.material == "wall").cloned().expect("wall mesh");
        let total = mesh.indices.len() / 3;
        assert!(total > 0);
        let mut all = keys(&mesh);
        for finish in [Finish::Brick, Finish::Siding, Finish::Wood] {
            let mut wall = model.walls[0].clone();
            wall.finish = Some(finish);
            let (rest, outer) = split_exterior_face(&wall, Side::Right, mesh.clone());
            let outer = outer.expect("a wall finish faces a wall");
            assert_eq!(rest.indices.len() / 3 + outer.indices.len() / 3, total, "{}", finish.name());
            assert!(!outer.indices.is_empty());
            assert_eq!(outer.material, format!("wall-{}", finish.name()));
            assert_eq!(outer.object, ArchId(0));
            assert_eq!(outer.uvs.len(), outer.positions.len(), "{}", finish.name());
            let mut got = keys(&rest);
            got.extend(keys(&outer));
            all.sort();
            got.sort();
            assert_eq!(all, got, "{}", finish.name());
            assert_eq!(crate::probe::part_of(&outer), "wall");
            assert_eq!(crate::object_key(&outer), crate::ObjectKey::new(crate::ObjectKind::Wall, ArchId(0)));
        }
    }

    /// A finished face keeps its part and its owner whatever finish gave the name, so the scene
    /// counts and the incremental rebuild put it back with its wall, roof or room.
    #[test]
    fn finished_materials_keep_their_part_and_owner() {
        let cases: [(&str, &str, crate::ObjectKind); 7] = [
            ("wall-brick", "wall", crate::ObjectKind::Wall),
            ("wall-siding", "wall", crate::ObjectKind::Wall),
            ("wall-wood", "wall", crate::ObjectKind::Wall),
            ("roof-shingles", "roof", crate::ObjectKind::Roof),
            ("roof-wood", "roof", crate::ObjectKind::Roof),
            ("floor-wood", "floor", crate::ObjectKind::Room),
            ("floor-tile", "floor", crate::ObjectKind::Room),
        ];
        for (material, part, kind) in cases {
            let m = Mesh::new(material, ArchId(5));
            assert_eq!(crate::probe::part_of(&m), part, "{material}");
            assert_eq!(crate::object_key(&m), crate::ObjectKey::new(kind, ArchId(5)), "{material}");
        }
    }

    /// A deck room's boards keep their material: a deck takes no floor finish, and a deck's own
    /// mesh is not a floor.
    #[test]
    fn a_deck_room_takes_no_floor_finish() {
        use cadcraft_doc::arch::RoomType;
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)];
        let mut boards = Mesh::new("deck", ArchId(2));
        boards.push_prism(&ring, 0.85, 0.9);
        for finish in [Some(Finish::Wood), Some(Finish::Tile), None] {
            let room = Room {
                id: ArchId(2),
                polygon: ring.clone(),
                room_type: RoomType::Deck,
                deck_height: Some(0.9),
                floor_finish: finish,
                ..Default::default()
            };
            let out = room_floor(boards.clone(), &room);
            assert_eq!(out.material, "deck", "a deck keeps its boards");
            assert_eq!(out.object, ArchId(2));
            assert_eq!(out.indices, boards.indices);
        }
        // A structural slab takes an explicit finish and never the type's template.
        let mut slab = Mesh::new("slab", ArchId(3));
        slab.push_prism(&ring, -0.3, 0.0);
        let living = Room { id: ArchId(3), polygon: ring.clone(), room_type: cadcraft_doc::arch::RoomType::Living, ..Default::default() };
        assert_eq!(room_floor(slab.clone(), &living).material, "slab", "no template on a slab");
        let painted = Room { floor_finish: Some(Finish::Tile), ..living };
        assert_eq!(room_floor(slab, &painted).material, "floor-tile", "an explicit finish still takes the slab");
    }

    /// A roof covering and a room floor finish are inputs of their own object's part, so each
    /// rebuilds that object alone and the cached scene still equals a full build.
    #[test]
    fn covering_and_floor_finish_rebuild_only_their_object() {
        use cadcraft_doc::arch::Level;
        // A roof on its own, with no room beside it: a room's ceiling is made from the roofs on its
        // level, so a room in this model would rebuild with the roof whatever the covering said.
        let mut roofs = ring(None);
        roofs.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        roofs.roofs.push(shingle_roof());

        let (mut cache, _) = SceneCache::new(&roofs);
        assert_eq!(cache.scene().digest(), Scene3d::build(&roofs).digest());
        let mut next = roofs.clone();
        next.roofs[0].covering = Some(Finish::Shingles);
        let stats = cache.update(&next);
        assert_eq!(stats.rebuilt, 1, "only the roof is rebuilt: {stats:?}");
        assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest());
        assert!(cache.scene().meshes.iter().any(|m| m.material == "roof-shingles"));

        // A room on its own: its floor finish rebuilds that room only.
        let mut rooms = ring(None);
        rooms.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        rooms.rooms.push(Room {
            id: ArchId(9),
            level: 0,
            polygon: vec![Vec2::new(0.5, 0.5), Vec2::new(5.5, 0.5), Vec2::new(5.5, 3.5), Vec2::new(0.5, 3.5)],
            ..Default::default()
        });
        let (mut cache, _) = SceneCache::new(&rooms);
        let mut next = rooms.clone();
        next.rooms[0].floor_finish = Some(Finish::Wood);
        let stats = cache.update(&next);
        assert_eq!(stats.rebuilt, 1, "only the room is rebuilt: {stats:?}");
        assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest());
        assert!(cache.scene().meshes.iter().any(|m| m.material == "floor-wood"));
    }

    /// A gable roof over the 6 × 4 ring the other tests use.
    fn shingle_roof() -> Roof {
        let mut roof = Roof::default();
        roof.id = ArchId(20);
        roof.level = 0;
        roof.planes.push(RoofPlane {
            ring: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
            base_edge: [0.0, 0.0, 6.0, 0.0],
            slope: 0.5,
            eave_z: 2.4,
            ..Default::default()
        });
        roof
    }

    /// A closed prism ring around a wall's centre line: the two faces are `thickness / 2` either
    /// side of it, along the wall's right normal `(dy, -dx) / len`.
    fn wall_ring(start: Vec2, end: Vec2, thickness: f64) -> Vec<Vec2> {
        let (dx, dy) = (end.x - start.x, end.y - start.y);
        let len = (dx * dx + dy * dy).sqrt();
        let h = Vec2::new(dy / len, -dx / len) * (thickness / 2.0);
        vec![start + h, end + h, end - h, start - h]
    }

    /// A vertical wall (right normal +x) and a diagonal one split like a horizontal one: every
    /// triangle lands in exactly one mesh, the face facing the right normal is the finished one, and
    /// it carries the finish's material, the wall's id and one UV per vertex.
    #[test]
    fn a_vertical_and_a_diagonal_wall_split_the_same_way() {
        // The ring closes around the wall's own centre line: a face can only face outwards when it
        // lies on the wall the splitter is asked about.
        for (start, end) in [(Vec2::new(1.0, 1.0), Vec2::new(1.0, 5.0)), (Vec2::new(0.0, 0.0), Vec2::new(4.0, 3.0))] {
            let ring = wall_ring(start, end, 0.2);
            let wall = Wall { start, end, thickness: 0.2, height: 2.4, finish: Some(Finish::Brick), ..Default::default() };
            let mut mesh = Mesh::new("wall", ArchId(3));
            mesh.push_prism(&ring, 0.0, 2.4);
            let total = mesh.indices.len() / 3;
            let (rest, outer) = split_exterior_face(&wall, Side::Right, mesh.clone());
            let outer = outer.expect("a vertical and a diagonal wall face outwards");
            assert_eq!(rest.indices.len() / 3 + outer.indices.len() / 3, total);
            assert!(!outer.indices.is_empty());
            assert_eq!(outer.material, "wall-brick");
            assert_eq!(outer.object, ArchId(3));
            assert_eq!(outer.uvs.len(), outer.positions.len());
            let mut all = keys(&mesh);
            let mut got = keys(&rest);
            got.extend(keys(&outer));
            all.sort();
            got.sort();
            assert_eq!(all, got);
        }
    }

    /// A mesh the splitter cannot read — a ring collapsed to one point, a vertex sent to NaN — loses
    /// no triangle and panics on nothing: whatever it can read it splits, the rest comes back whole.
    #[test]
    fn split_exterior_face_survives_a_collapsed_ring_and_a_nan_vertex() {
        let wall = Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(4.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            finish: Some(Finish::Brick),
            ..Default::default()
        };
        // Four coincident points: no triangle can face outwards.
        let mut collapsed = Mesh::new("wall", ArchId(4));
        collapsed.push_prism(&vec![Vec2::new(1.0, 1.0); 4], 0.0, 2.4);
        let (rest, outer) = split_exterior_face(&wall, Side::Right, collapsed.clone());
        assert!(outer.is_none(), "a collapsed ring has no exterior face");
        assert_eq!(rest.indices, collapsed.indices);
        assert_eq!(rest.material, collapsed.material);
        assert_eq!(rest.object, collapsed.object);

        // A whole box with one vertex sent to NaN: that triangle cannot be read, so it stays in the
        // rest, and every other triangle still lands in exactly one of the two meshes.
        let mut mesh = Mesh::new("wall", ArchId(4));
        mesh.push_prism(&wall_ring(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2), 0.0, 2.4);
        if let Some(p) = mesh.positions.first_mut() {
            *p = [f64::NAN as f32, 0.0, 0.0];
        }
        let total = mesh.indices.len() / 3;
        let (rest, outer) = split_exterior_face(&wall, Side::Right, mesh.clone());
        let outer = outer.expect("the rest of the box still faces outwards");
        assert_eq!(rest.indices.len() / 3 + outer.indices.len() / 3, total);
        assert_eq!(outer.object, ArchId(4));
        assert_eq!(outer.material, "wall-brick");
    }

    /// Nothing changes for an object without a finish: turning each wall finish on and off again
    /// returns the very same scene digest, and while it is on only that wall carries the finished
    /// material.
    #[test]
    fn toggling_every_wall_finish_returns_the_unchanged_scene() {
        let plain = ring(None);
        let before = Scene3d::build(&plain).digest();
        for finish in [Finish::Brick, Finish::Siding, Finish::Wood] {
            let mut on = plain.clone();
            on.walls[1].finish = Some(finish);
            let scene = Scene3d::build(&on);
            let finished: Vec<&Mesh> = scene.meshes.iter().filter(|m| m.material == format!("wall-{}", finish.name())).collect();
            assert_eq!(finished.len(), 1, "{}", finish.name());
            assert_eq!(finished[0].object, ArchId(1));
            assert_ne!(scene.digest(), before, "{}", finish.name());
            on.walls[1].finish = None;
            assert_eq!(Scene3d::build(&on).digest(), before, "{}", finish.name());
        }
    }

    /// A ring with a collinear vertex on the finished face: both of that face's segments go to the
    /// exterior mesh, every triangle lands in exactly one of the two meshes, and the exterior keeps
    /// its part and its finish's material.
    #[test]
    fn split_exterior_face_keeps_a_collinear_ring_whole() {
        let wall = Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(4.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            finish: Some(Finish::Brick),
            ..Default::default()
        };
        // The right face (y = -thickness/2) carries two collinear segments.
        let ring = vec![Vec2::new(0.0, -0.1), Vec2::new(2.0, -0.1), Vec2::new(4.0, -0.1), Vec2::new(4.0, 0.1), Vec2::new(0.0, 0.1)];
        let mut mesh = Mesh::new("wall", ArchId(3));
        mesh.push_prism(&ring, 0.0, 2.4);
        let total = mesh.indices.len() / 3;
        assert!(total > 0);

        let (rest, outer) = split_exterior_face(&wall, Side::Right, mesh.clone());
        let outer = outer.expect("the collinear face still faces outwards");
        assert_eq!(rest.indices.len() / 3 + outer.indices.len() / 3, total);
        assert_eq!(outer.material, "wall-brick");
        assert_eq!(outer.object, ArchId(3));
        assert_eq!(crate::probe::part_of(&outer), "wall");
        assert!(outer.indices.len() / 3 > 2, "both segments of the face split: {}", outer.indices.len() / 3);
        // The exterior mesh carries its own vertices (one per triangle corner), so the ones to read
        // are its own: every one of them lies on the right face.
        assert!(!outer.positions.is_empty(), "the exterior face has vertices");
        for p in &outer.positions {
            let y = f64::from(p[1]);
            assert!((y + 0.1).abs() < 1e-4, "every exterior vertex lies on the right face, got y = {y}");
        }
        let mut all = keys(&mesh);
        let mut got = keys(&rest);
        got.extend(keys(&outer));
        all.sort();
        got.sort();
        assert_eq!(all, got);
    }

    /// A collapsed triangle (its three indices are one vertex) has no face normal to read: it stays
    /// in the rest, and no triangle is lost or counted twice.
    #[test]
    fn split_exterior_face_leaves_a_degenerate_triangle_in_the_rest() {
        let wall = Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(4.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            finish: Some(Finish::Siding),
            ..Default::default()
        };
        let ring = vec![Vec2::new(0.0, -0.1), Vec2::new(4.0, -0.1), Vec2::new(4.0, 0.1), Vec2::new(0.0, 0.1)];
        let mut mesh = Mesh::new("wall", ArchId(4));
        mesh.push_prism(&ring, 0.0, 2.4);
        let (clean_rest, clean_outer) = split_exterior_face(&wall, Side::Right, mesh.clone());
        let clean_outer = clean_outer.expect("the box faces outwards");
        assert_eq!(clean_rest.indices.len() / 3 + clean_outer.indices.len() / 3, mesh.indices.len() / 3);

        mesh.indices.extend_from_slice(&[0, 0, 0]);
        let (rest, outer) = split_exterior_face(&wall, Side::Right, mesh.clone());
        let outer = outer.expect("the box still faces outwards beside the collapsed triangle");
        assert_eq!(rest.indices.len() / 3 + outer.indices.len() / 3, mesh.indices.len() / 3, "every triangle lands once");
        assert_eq!(rest.indices.len(), clean_rest.indices.len() + 3, "the collapsed triangle stays in the rest");
        assert_eq!(outer.indices, clean_outer.indices);
        assert_eq!(outer.material, "wall-siding");
    }

    /// A roof or a room floor without a finish comes back byte-identical, and with one it keeps its
    /// object id, its triangles and its part while taking the finish's material and face UVs.
    #[test]
    fn cover_roof_and_finish_floor_with_and_without_a_finish() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)];
        let mut roof = Mesh::new("roof", ArchId(4));
        roof.push_prism(&ring, 2.4, 2.6);
        let mut floor = Mesh::new("floor", ArchId(5));
        floor.push_prism(&ring, -0.3, 0.0);

        let plain_roof = cover_roof(roof.clone(), None);
        let plain_floor = finish_floor(floor.clone(), None);
        for (a, b) in [(&plain_roof, &roof), (&plain_floor, &floor)] {
            assert_eq!(a.material, b.material);
            assert_eq!(a.object, b.object);
            assert_eq!(a.positions, b.positions);
            assert_eq!(a.uvs, b.uvs);
            assert_eq!(a.indices, b.indices);
        }

        // A finish restyles a mesh: its UVs are face-aligned, so its vertices are one per triangle
        // corner. What must not move is its triangles, its owner and its part.
        let covered = cover_roof(roof.clone(), Some(Finish::Shingles));
        let wood = finish_floor(floor.clone(), Some(Finish::Wood));
        for (m, base, want) in [(&covered, &roof, "roof-shingles"), (&wood, &floor, "floor-wood")] {
            assert_eq!(m.material, want);
            assert_eq!(m.object, base.object);
            assert_eq!(m.triangle_count(), base.triangle_count(), "{want}");
            let (mut all, mut got) = (keys(base), keys(m));
            all.sort();
            got.sort();
            assert_eq!(all, got, "{want} keeps every triangle of the {}", base.material);
            assert_eq!(m.uvs.len(), m.positions.len());
        }
        assert_eq!(crate::probe::part_of(&covered), "roof");
        assert_eq!(crate::probe::part_of(&wood), "floor");
    }

    /// `pick` moves the triangles whose flag matches, in their own order, and moves the rest of the
    /// mesh over unchanged: the two outputs together are every triangle of the input, and the input
    /// itself is untouched. A flag list shorter than the mesh keeps only what it covers.
    #[test]
    fn pick_moves_every_triangle_once_and_keeps_the_rest_of_the_mesh() {
        let ring = vec![Vec2::new(0.0, -0.1), Vec2::new(4.0, -0.1), Vec2::new(4.0, 0.1), Vec2::new(0.0, 0.1)];
        let mut mesh = Mesh::new("wall", ArchId(3));
        mesh.push_prism(&ring, 0.0, 2.4);
        let total = mesh.indices.len() / 3;
        assert!(total > 0);
        let keep: Vec<bool> = mesh.indices.chunks_exact(3).enumerate().map(|(i, _)| i % 2 == 0).collect();
        let before = mesh.clone();

        let yes = pick(&mesh, &keep, true);
        let no = pick(&mesh, &keep, false);
        assert_eq!(yes.triangle_count(), keep.iter().filter(|&&k| k).count());
        assert_eq!(no.triangle_count(), total - yes.triangle_count());
        assert_eq!(yes.indices.len() % 3, 0);
        assert_eq!(no.indices.len() % 3, 0);
        let mut all = keys(&mesh);
        let mut got = keys(&yes);
        got.extend(keys(&no));
        all.sort();
        got.sort();
        assert_eq!(all, got, "the two halves are every triangle of the input");

        // Everything the split does not own travels with the mesh.
        assert_eq!(mesh.positions, before.positions);
        assert_eq!(mesh.indices, before.indices);
        assert_eq!(mesh.uvs, before.uvs);
        for part in [&yes, &no] {
            assert_eq!(part.material, "wall");
            assert_eq!(part.object, ArchId(3));
            // `Mesh::new` leaves `level_elevation` NaN, and NaN is not equal to itself: compare the
            // two as they are, so the field is checked whether it is set or not.
            match (part.level_elevation, mesh.level_elevation) {
                (a, b) if a.is_nan() && b.is_nan() => {}
                (a, b) => assert_eq!(a, b, "level_elevation travels with the mesh"),
            }
        }

        // An empty flag list takes nothing; a short one is capped by the mesh, never past it.
        let empty = pick(&mesh, &[], true);
        assert!(empty.indices.is_empty(), "no flag, no triangle");
        let short = pick(&mesh, &keep.iter().take(1).cloned().collect::<Vec<bool>>(), false);
        assert_eq!(short.triangle_count(), 0, "the one covered triangle is a `true`");
    }

    /// A wall-only finish does not cover a roof: the mesh comes back exactly as it was, while the
    /// roof's own covering restyles it and keeps its triangle count.
    #[test]
    fn cover_roof_ignores_a_finish_that_is_not_for_roofs() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)];
        let mut roof = Mesh::new("roof", ArchId(4));
        roof.push_prism(&ring, 2.4, 2.6);

        let plain = cover_roof(roof.clone(), Some(Finish::Brick));
        assert_eq!(plain.material, "roof");
        assert_eq!(plain.object, roof.object);
        assert_eq!(plain.positions, roof.positions);
        assert_eq!(plain.indices, roof.indices);
        assert_eq!(plain.uvs, roof.uvs);

        let covered = cover_roof(roof, Some(Finish::Shingles));
        assert_eq!(covered.material, "roof-shingles");
        assert_eq!(covered.triangle_count(), 12, "a 4-vertex ring still gives 12 triangles");
    }

    /// A brick wall, a siding wall, a shingled roof and a wood floor at once: each object rebuilds
    /// with its own finish and the cached scene still equals a full build.
    #[test]
    fn several_finishes_at_once_keep_the_cache_equal_to_the_full_build() {
        use cadcraft_doc::arch::Level;

        let mut model = ring(None);
        model.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        model.roofs.push(shingle_roof());
        model.rooms.push(Room {
            id: ArchId(9),
            level: 0,
            polygon: vec![Vec2::new(0.5, 0.5), Vec2::new(5.5, 0.5), Vec2::new(5.5, 3.5), Vec2::new(0.5, 3.5)],
            ..Default::default()
        });

        let (mut cache, _) = SceneCache::new(&model);
        assert_eq!(cache.scene().digest(), Scene3d::build(&model).digest());

        let mut next = model.clone();
        next.walls[1].finish = Some(Finish::Brick);
        next.walls[3].finish = Some(Finish::Siding);
        next.roofs[0].covering = Some(Finish::Shingles);
        next.rooms[0].floor_finish = Some(Finish::Wood);
        let stats = cache.update(&next);
        assert!(stats.incremental);
        assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest());

        let scene = cache.scene();
        for (material, object) in [("wall-brick", ArchId(1)), ("wall-siding", ArchId(3)), ("roof-shingles", ArchId(20)), ("floor-wood", ArchId(9))] {
            assert!(scene.meshes.iter().any(|m| m.material == material && m.object == object), "no {material} for object {}", object.0);
        }
    }
}
