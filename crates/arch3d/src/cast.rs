//! The mesh of a cast concrete wall's skin ([`cadcraft_arch::cast`]): plates with round holes on its
//! faces and free ends, and a lid. One closed solid per plate, all in the mesh `wall-cast`.

use cadcraft_arch::boards::{Face, height_on};
use cadcraft_arch::cast::{CastSide, CastWall, Plate, SKIN, one_hole_each};
use cadcraft_doc::arch::{ArchId, Side};
use cadcraft_geom::Vec2;

use crate::boards::named;
use crate::mesh::Mesh;
use crate::planar::region_triangles;
use crate::timber::{along_axis, push_stack};

/// Sides of a tie hole.
const ROUND: usize = 12;

/// The skin of a wall whose own meshes are `wall`: it goes up as far as they do. A side that `paint` names a
/// material for wears that one.
pub(crate) fn meshes(id: ArchId, level: f64, cast: &CastWall, wall: &[Mesh], paint: &dyn Fn(Side) -> Option<String>) -> Vec<Mesh> {
    let new = |name: &str| Mesh { level_elevation: level, ..Mesh::new(name, id) };
    let mut mesh = new(&named("wall-cast", Some(cast.material.as_deref().unwrap_or("finish:concrete"))));
    let mut out = Vec::new();
    let tops: Vec<(&CastSide, Vec<Vec2>)> = cast.sides.iter().filter(|s| s.side.is_some()).map(|s| (s, top_line(wall, &s.face))).collect();
    for side in &cast.sides {
        let own = tops.iter().find(|(s, _)| s.side == side.side).map(|(_, line)| line.clone());
        let line = own.or_else(|| end_line(&side.face, tops.first()?)).unwrap_or_default();
        let mut one = Mesh::new("", id);
        for p in side.under(&line).into_iter().flat_map(one_hole_each) {
            push_plate(&mut one, &side.face, &p, side.hole);
        }
        let dir = side.face.dir();
        along_axis(&mut one, [dir.x, dir.y, 0.0]);
        match side.side.and_then(paint) {
            Some(name) => {
                // As the paint on the wall lies.
                let one = crate::uv::face_uvs(&one, [1.0, 1.0]);
                out.push(Mesh { positions: one.positions, normals: one.normals, uvs: one.uvs, indices: one.indices, ..new(&name) });
            }
            None => crate::boards::append(&mut mesh, one),
        }
    }
    if let Some((ring, z)) = &cast.lid {
        push_stack(&mut mesh, &[(ring.clone(), *z), (ring.clone(), z + SKIN)], false, false);
    }
    out.push(mesh);
    out.retain(|m| !m.indices.is_empty() && crate::mesh_is_finite(m));
    out
}

/// How high the end `face` of a wall goes, as a level line: as high as the wall's side beside it is there.
fn end_line(face: &Face, (side, line): &(&CastSide, Vec<Vec2>)) -> Option<Vec<Vec2>> {
    let u = (face.a - side.face.a).dot(side.face.dir()).clamp(0.0, side.face.len());
    let mid = u.clamp(1e-6, (side.face.len() - 1e-6).max(1e-6));
    height_on(line, mid, mid).map(|h| vec![Vec2::new(0.0, h), Vec2::new(face.len(), h)])
}

/// The highest line of `wall` on `face`, along it and up, from left to right. Empty when nothing of the wall lies on
/// the face.
fn top_line(wall: &[Mesh], face: &Face) -> Vec<Vec2> {
    let dir = face.dir();
    let mut tris: Vec<[Vec2; 3]> = Vec::new();
    for m in wall {
        for t in m.indices.chunks_exact(3) {
            let at = |i: u32| m.positions.get(i as usize).map(|p| (Vec2::new(f64::from(p[0]), f64::from(p[1])) - face.a, f64::from(p[2])));
            let (Some(a), Some(b), Some(c)) = (at(t[0]), at(t[1]), at(t[2])) else { continue };
            if [a, b, c].iter().all(|(p, _)| p.dot(face.out).abs() < 1e-3) {
                tris.push([a, b, c].map(|(p, z)| Vec2::new(p.dot(dir), z)));
            }
        }
    }
    let mut at: Vec<f64> = tris.iter().flatten().map(|p| p.x).collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let mut line: Vec<Vec2> = Vec::new();
    for w in at.windows(2) {
        let mid = (w[0] + w[1]) / 2.0;
        // The highest edge over the middle of the stretch runs on to both its ends.
        let edges = tris.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]);
        let over = edges.map(|(a, b)| if a.x < b.x { (a, b) } else { (b, a) }).filter(|(a, b)| a.x < mid && b.x > mid);
        let on = |(a, b): (Vec2, Vec2), u: f64| a.y + (b.y - a.y) * (u - a.x) / (b.x - a.x);
        if let Some(top) = over.max_by(|p, q| on(*p, mid).total_cmp(&on(*q, mid))) {
            line.extend([Vec2::new(w[0], on(top, w[0])), Vec2::new(w[1], on(top, w[1]))]);
        }
    }
    // Where the wall stops at the middle of a corner, a falling top falls on to the end of the face.
    let on_from = |p: Vec2, q: Vec2, u: f64| Vec2::new(u, p.y + ((q.y - p.y) / (q.x - p.x).abs().max(1e-9) * (u - p.x).abs()).min(0.0));
    if let [p, q, ..] = line.as_slice()
        && p.x > 1e-3
    {
        line.insert(0, on_from(*p, *p + (*p - *q), 0.0));
    }
    if let [.., q, p] = line.as_slice()
        && p.x < face.len() - 1e-3
    {
        line.push(on_from(*p, *p + (*p - *q), face.len()));
    }
    line
}

/// The corners of a circle of radius `r` round `c`, clockwise.
fn hole(c: Vec2, r: f64) -> Vec<Vec2> {
    (0..ROUND).map(|k| Vec2::polar(c, r, -std::f64::consts::TAU * k as f64 / ROUND as f64)).collect()
}

fn push_plate(mesh: &mut Mesh, face: &Face, p: &Plate, radius: f64) {
    let (q, len, dir) = (p.patch, face.len(), face.dir());
    if !(p.depth.1 - p.depth.0 > 1e-6 && q.u1 - q.u0 > 1e-6 && q.z1 - q.z0 > 1e-6) {
        return;
    }
    let square = || vec![Vec2::new(q.u0, q.z0), Vec2::new(q.u1, q.z0), Vec2::new(q.u1, q.z1), Vec2::new(q.u0, q.z1)];
    let outer = if p.outline.is_empty() { square() } else { p.outline.clone() };
    let holes: Vec<Vec<Vec2>> = if radius > 0.0 { p.holes.iter().map(|c| hole(*c, radius)).collect() } else { Vec::new() };
    // Seen from outside, does the way along the face run to the right?
    let right = face.out.dot(dir.perp()) < 0.0;
    let at = |v: Vec2, t: f64| {
        let u = if v.x < 1e-6 {
            v.x - face.mitre[0] * t
        } else if v.x > len - 1e-6 {
            v.x + face.mitre[1] * t
        } else {
            v.x
        };
        let w = face.a + dir * u + face.out * t;
        [w.x as f32, w.y as f32, v.y as f32]
    };
    let mut push = |corners: &[[f32; 3]], normal: [f64; 3], turned: bool| {
        let base = mesh.positions.len() as u32;
        for c in corners {
            mesh.positions.push(*c);
            mesh.normals.push(normal.map(|v| v as f32));
            mesh.uvs.push([0.0, 0.0]);
        }
        for k in 1..corners.len() as u32 - 1 {
            mesh.indices.extend(if turned { [base, base + k + 1, base + k] } else { [base, base + k, base + k + 1] });
        }
    };
    let out = [face.out.x, face.out.y, 0.0];
    for tri in region_triangles(&outer, &holes) {
        push(&tri.map(|v| at(v, p.depth.1)), out, !right);
        push(&tri.map(|v| at(v, p.depth.0)), out.map(|v| -v), right);
    }
    for ring in std::iter::once(&outer).chain(&holes) {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            // The outline runs counter-clockwise, a hole the other way: out of the solid is to the right.
            let e = (*b - *a).normalized();
            let mut n = [dir.x * e.y, dir.y * e.y, -e.x];
            let slant = if a.x < 1e-6 && b.x < 1e-6 {
                face.mitre[0]
            } else if a.x > len - 1e-6 && b.x > len - 1e-6 {
                face.mitre[1]
            } else {
                0.0
            };
            if slant != 0.0 {
                let l = slant.hypot(1.0);
                n = [(n[0] - out[0] * slant) / l, (n[1] - out[1] * slant) / l, 0.0];
            }
            push(&[at(*a, p.depth.0), at(*b, p.depth.0), at(*b, p.depth.1), at(*a, p.depth.1)], n, !right);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timber::tests::{normals_agree, volume};
    use crate::{Scene3d, SceneCache};
    use cadcraft_doc::arch::{ArchModel, CastFace, CastForm, Opening, OpeningKind, OpeningSides, Wall};

    fn house(form: CastForm) -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            let mut w = Wall::new(c[i], c[(i + 1) % 4], 0.2);
            w.cast = Some(CastFace { form, sides: OpeningSides::RIGHT, ..Default::default() });
            m.push_wall(w);
        }
        m.push_opening(Opening { offset: 3.0, width: 2.0, height: 1.2, sill: 0.8, kind: OpeningKind::Window, ..Default::default() });
        m
    }

    #[test]
    fn the_cast_skin_is_closed_and_goes_round_the_corners() {
        for form in [CastForm::Smooth, CastForm::Boards] {
            let m = house(form);
            let scene = Scene3d::build(&m);
            let cast: Vec<&Mesh> = scene.meshes.iter().filter(|m| m.material.starts_with("wall-cast")).collect();
            assert_eq!(cast.len(), 4);
            for c in &cast {
                assert!(c.is_manifold(), "{form:?}");
                assert!(normals_agree(c) && volume(c) > 0.0, "{form:?}");
                assert_eq!((crate::object_key(c).kind, c.material.as_str()), (crate::ObjectKind::Wall, "wall-cast:finish:concrete"));
            }
            let b = cast[0].bounds();
            let out = 0.1 + SKIN + CastFace::default().depth;
            // The deepest form board takes a few millimetres off the thickest plate.
            let give = if form == CastForm::Boards { 0.005 } else { 1e-5 };
            assert!((b.min[0] + out).abs() < give && (b.max[0] - 6.0 - out).abs() < give && b.min[0] > -out - 1e-5, "{b:?}");
            // A tie hole is as deep as the panel: the skin behind it shows.
            let front = cast[0].positions.iter().filter(|p| f64::from(p[1]) < -0.1 - SKIN - 1e-4).count();
            assert!(front > 100);
        }
    }

    #[test]
    fn a_parapet_on_a_cast_wall_is_concrete_too() {
        let mut m = house(CastForm::Boards);
        let shape = cadcraft_doc::arch::RoofShape {
            style: cadcraft_doc::arch::RoofStyle::Flat,
            parapet: Some(cadcraft_doc::arch::Parapet { height: 0.4, ..Default::default() }),
            ..Default::default()
        };
        let roof = cadcraft_doc::arch::Roof { shape, overhang: 0.0, ..Default::default() };
        m.roofs.push(cadcraft_arch::roof::build_roof(&m, 0, &roof).expect("a flat roof"));
        let scene = Scene3d::build(&m);
        let walls: Vec<&str> = scene.meshes.iter().map(|m| m.material.as_str()).filter(|n| n.starts_with("wall-roof")).collect();
        assert!(!walls.is_empty() && walls.iter().all(|n| *n == "wall-roof:finish:concrete"), "{walls:?}");
    }

    #[test]
    fn the_cache_follows_a_new_form_and_a_bare_wall_beside() {
        let mut m = house(CastForm::Smooth);
        let mut cache = SceneCache::new(&m).0;
        if let Some(c) = &mut m.walls[0].cast {
            c.form = CastForm::Boards;
        }
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest());
        m.walls[1].cast = None;
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest());
    }

    #[test]
    fn a_painted_side_shows_its_paint_on_the_cast_skin() {
        let mut m = house(CastForm::Smooth);
        let bare = Scene3d::build(&m);
        let mut cache = SceneCache::new(&m).0;
        m.walls[0].cast.as_mut().expect("cast").sides = OpeningSides::BOTH;
        m.paints.insert("wall/w0/right".into(), cadcraft_doc::arch::Paint::default());
        cache.update(&m);
        let scene = Scene3d::build(&m);
        assert_eq!(cache.scene().digest(), scene.digest());
        let front = |s: &Scene3d, name: &str| {
            let on = |p: &&[f32; 3]| f64::from(p[1]) < -0.1 - SKIN && f64::from(p[0]) > 0.2 && f64::from(p[0]) < 5.8;
            s.meshes.iter().filter(|x| x.object == m.walls[0].id && x.material.starts_with(name)).flat_map(|x| &x.positions).filter(on).count()
        };
        assert!(front(&bare, "wall-cast") > 100 && front(&scene, "wall-cast") == 0);
        assert_eq!(front(&scene, "paint:wall/w0/right"), front(&bare, "wall-cast"));
        assert!(scene.materials.contains_key("paint:wall/w0/right"));
        // The other side keeps its concrete.
        assert!(scene.meshes.iter().any(|x| x.object == m.walls[0].id && x.material.starts_with("wall-cast")));
    }
}
