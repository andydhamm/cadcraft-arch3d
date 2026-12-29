//! Face-aligned texture coordinates (phase 13).

use crate::mesh::Mesh;

/// The same triangles with every triangle given its own three vertices, its face normal on all
/// three, and UVs from the face's own frame divided by `tile` (1.0 in UV = one texture repeat).
///
/// An image's first row is its top, so v runs down the picture: whoever stands before the face sees
/// it upright and not mirrored. `u = p.t` with `t = normalise((-n.y, n.x, 0))` along the face (`x` on
/// a horizontal one, `|n.z| > 0.999`) and `v = p.(t x n)`: down a wall, down the slope of a roof,
/// against y on a floor and along it on a ceiling.
/// A degenerate triangle keeps `n = +z`. Triangles with out-of-range indices are dropped. Material,
/// object and level are kept. A non-positive or non-finite `tile` component is treated as 1.
pub fn face_uvs(mesh: &Mesh, tile: [f64; 2]) -> Mesh {
    let ok = |t: f64| if t.is_finite() && t > 0.0 { t } else { 1.0 };
    let (tu, tv) = (ok(tile[0]), ok(tile[1]));
    let mut out =
        Mesh { positions: Vec::new().into(), normals: Vec::new().into(), uvs: Vec::new().into(), indices: Vec::new().into(), ..mesh.clone() };
    let pos = |i: u32| mesh.positions.get(i as usize).map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
    for tri in mesh.indices.chunks_exact(3) {
        let (Some(&i0), Some(&i1), Some(&i2)) = (tri.first(), tri.get(1), tri.get(2)) else {
            continue;
        };
        let (Some(a), Some(b), Some(c)) = (pos(i0), pos(i1), pos(i2)) else {
            continue;
        };
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cr = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
        let n = if len.is_finite() && len > 1e-18 { [cr[0] / len, cr[1] / len, cr[2] / len] } else { [0.0, 0.0, 1.0] };
        // Seen from the front: the picture's right along the face, its down (v) against `n x right`.
        let tl = n[0].hypot(n[1]);
        let tdir = if n[2].abs() > 0.999 { [1.0, 0.0, 0.0] } else { [-n[1] / tl, n[0] / tl, 0.0] };
        let bdir = cross(tdir, n);
        let base = out.positions.len() as u32;
        for (k, p) in [a, b, c].into_iter().enumerate() {
            let u = p[0] * tdir[0] + p[1] * tdir[1] + p[2] * tdir[2];
            let v = p[0] * bdir[0] + p[1] * bdir[1] + p[2] * bdir[2];
            out.positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
            out.normals.push([n[0] as f32, n[1] as f32, n[2] as f32]);
            out.uvs.push([(u / tu) as f32, (v / tv) as f32]);
            out.indices.push(base + k as u32);
        }
    }
    out
}

/// How a picture lies on a painted mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lay {
    /// Flat on every face, as [`face_uvs`]: u along the face, v down it.
    Faces,
    /// On boards: u runs along the longest side of every separate piece of the mesh (a rail, a
    /// stile, a slab), as wood grain does; `up` stands it upright on every piece instead.
    Boards {
        /// The grain is vertical whatever the piece's shape.
        up: bool,
        /// The picture's own grain runs up it and not across it.
        picture_up: bool,
    },
    /// Along a run of trim that turns its corners: u runs along each face's own length, as the grain
    /// of a baseboard does.
    Run {
        /// The picture's own grain runs up it and not across it.
        picture_up: bool,
    },
    /// On the ground: as seen from above on everything that looks up, whatever its slope, so the
    /// picture runs on from triangle to triangle; as on a wall on the upright sides.
    Ground {
        /// The plan point where the picture starts, whose distance keeps the UVs small: a plan
        /// coordinate of a survey is millions of metres.
        origin: [f64; 2],
    },
    /// From the six sides of a box turned `rotation` degrees: for shapes whose faces turn little by
    /// little (a sofa, a sink), where a frame of each face's own would tear the picture.
    Box {
        /// Degrees counter-clockwise.
        rotation: f64,
    },
}

/// Turn v round on the faces of `mesh` that show their picture mirrored. Every face has its own vertices.
pub(crate) fn unmirror(mesh: &mut Mesh) {
    let mut turn = vec![false; mesh.uvs.len()];
    for t in mesh.indices.chunks_exact(3) {
        let (Some(n), Some(uv)) = (normal_of(mesh, t), corners_of(&mesh.uvs, t)) else { continue };
        let Some(p) = corners_of(&mesh.positions, t) else { continue };
        let d = |k: usize| [uv[k][0] - uv[0][0], uv[k][1] - uv[0][1]].map(f64::from);
        let e = |k: usize| [0, 1, 2].map(|c| f64::from(p[k][c]) - f64::from(p[0][c]));
        // Seen from the front, u and v (which runs down) turn the other way round than the corners do.
        let round = dot(cross(e(1), e(2)), n);
        if (d(1)[0] * d(2)[1] - d(2)[0] * d(1)[1]) * round > 0.0 {
            for i in t {
                if let Some(v) = turn.get_mut(*i as usize) {
                    *v = true;
                }
            }
        }
    }
    mesh.uvs.iter_mut().zip(turn).filter(|(_, t)| *t).for_each(|(uv, _)| uv[1] = -uv[1]);
}

fn corners_of<T: Copy>(all: &[T], t: &[u32]) -> Option<[T; 3]> {
    let at = |k: usize| all.get(*t.get(k)? as usize).copied();
    Some([at(0)?, at(1)?, at(2)?])
}

/// `mesh` with UVs in metres laid as `lay` says, every triangle with its own three vertices.
pub fn lay_uvs(mesh: &Mesh, lay: Lay) -> Mesh {
    let laid = match lay {
        Lay::Faces => face_uvs(mesh, [1.0, 1.0]),
        Lay::Boards { up, picture_up } => board_uvs(mesh, up, picture_up),
        Lay::Run { picture_up } => run_uvs(mesh, picture_up),
        Lay::Ground { origin } => ground_uvs(mesh, origin),
        Lay::Box { rotation } => box_uvs(mesh, rotation),
    };
    Mesh { copy_of: None, ..laid }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The unit normal of the triangle at vertices `t` of `mesh`; `None` without an area or a corner.
fn normal_of(mesh: &Mesh, t: &[u32]) -> Option<[f64; 3]> {
    let at = |k: usize| t.get(k).and_then(|&i| mesh.positions.get(i as usize)).map(|p| p.map(f64::from));
    let (a, b, c) = (at(0)?, at(1)?, at(2)?);
    let n = cross([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
    let len = dot(n, n).sqrt();
    (len.is_finite() && len > 1e-18).then(|| n.map(|v| v / len))
}

/// `mesh` with its own vertices per triangle and the UVs `uv(triangle, normal, corner)`; the
/// normals stay the mesh's.
fn unshared(mesh: &Mesh, uv: impl Fn(usize, [f64; 3], [f64; 3]) -> [f64; 2]) -> Mesh {
    let mut out =
        Mesh { positions: Vec::new().into(), normals: Vec::new().into(), uvs: Vec::new().into(), indices: Vec::new().into(), ..mesh.clone() };
    for (k, t) in mesh.indices.chunks_exact(3).enumerate() {
        if t.iter().any(|&i| i as usize >= mesh.positions.len()) {
            continue;
        }
        let n = normal_of(mesh, t).unwrap_or([0.0, 0.0, 1.0]);
        for &i in t {
            let p = mesh.positions.get(i as usize).copied().unwrap_or_default();
            out.indices.push(out.positions.len() as u32);
            out.positions.push(p);
            out.normals.push(mesh.normals.get(i as usize).copied().unwrap_or(n.map(|v| v as f32)));
            out.uvs.push(uv(k, n, p.map(f64::from)).map(|v| v as f32));
        }
    }
    out
}

fn box_uvs(mesh: &Mesh, rotation: f64) -> Mesh {
    let (sin, cos) = if rotation.is_finite() { rotation.to_radians().sin_cos() } else { (0.0, 1.0) };
    let turn = |v: [f64; 3]| [v[0] * cos + v[1] * sin, v[1] * cos - v[0] * sin, v[2]];
    unshared(mesh, |_, n, p| {
        let (n, p) = (turn(n), turn(p));
        let a = n.map(f64::abs);
        // Each side as `face_uvs` lays a face that looks its way.
        if a[2] >= a[0] && a[2] >= a[1] {
            [p[0], if n[2] >= 0.0 { -p[1] } else { p[1] }]
        } else if a[0] >= a[1] {
            [if n[0] >= 0.0 { p[1] } else { -p[1] }, -p[2]]
        } else {
            [if n[1] >= 0.0 { -p[0] } else { p[0] }, -p[2]]
        }
    })
}

/// A face whose normal rises less than this (75 degrees of slope) is a side of the ground.
const STEEP: f64 = 0.25;

/// [`Lay::Ground`].
fn ground_uvs(mesh: &Mesh, origin: [f64; 2]) -> Mesh {
    unshared(mesh, |_, n, p| {
        let p = [p[0] - origin[0], p[1] - origin[1], p[2]];
        let l = n[0].hypot(n[1]);
        if n[2].abs() > STEEP || l <= 0.0 { [p[0], if n[2] >= 0.0 { -p[1] } else { p[1] }] } else { [(p[1] * n[0] - p[0] * n[1]) / l, -p[2]] }
    })
}

/// The piece of `mesh` each triangle belongs to: pieces share no vertex index.
fn pieces(mesh: &Mesh) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..mesh.positions.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while let Some(&p) = parent.get(i).filter(|p| **p != i) {
            let up = parent.get(p).copied().unwrap_or(p);
            if let Some(slot) = parent.get_mut(i) {
                *slot = up;
            }
            i = p;
        }
        i
    }
    for t in mesh.indices.chunks_exact(3) {
        let first = root(&mut parent, t.first().map_or(0, |i| *i as usize));
        for &i in t.iter().skip(1) {
            let other = root(&mut parent, i as usize);
            if let Some(slot) = parent.get_mut(other) {
                *slot = first;
            }
        }
    }
    mesh.indices.chunks_exact(3).map(|t| root(&mut parent, t.first().map_or(0, |i| *i as usize))).collect()
}

/// The direction in which the triangles `of` a piece are longest: up, or one of the two level
/// directions of its first upright face.
fn long_side(mesh: &Mesh, of: &[&[u32]]) -> [f64; 3] {
    const UP: [f64; 3] = [0.0, 0.0, 1.0];
    let level = of.iter().find_map(|t| {
        let n = normal_of(mesh, t)?;
        let l = n[0].hypot(n[1]);
        (l > 0.5).then(|| [-n[1] / l, n[0] / l, 0.0])
    });
    let along = level.unwrap_or([1.0, 0.0, 0.0]);
    let extent = |d: [f64; 3]| {
        let at = of.iter().flat_map(|t| t.iter()).filter_map(|&i| mesh.positions.get(i as usize)).map(|p| dot(p.map(f64::from), d));
        let (lo, hi) = at.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        hi - lo
    };
    // A square piece keeps the first: level.
    let mut best = along;
    for d in [cross(UP, along), UP] {
        if extent(d) > extent(best) * 1.001 {
            best = d;
        }
    }
    best
}

fn board_uvs(mesh: &Mesh, up: bool, picture_up: bool) -> Mesh {
    let piece = pieces(mesh);
    let mut faces: std::collections::BTreeMap<usize, Vec<&[u32]>> = Default::default();
    for (t, p) in mesh.indices.chunks_exact(3).zip(&piece) {
        faces.entry(*p).or_default().push(t);
    }
    let grain: std::collections::BTreeMap<usize, [f64; 3]> =
        faces.iter().map(|(p, of)| (*p, if up { [0.0, 0.0, 1.0] } else { long_side(mesh, of) })).collect();
    unshared(mesh, |k, n, p| {
        let mut along = piece.get(k).and_then(|p| grain.get(p)).copied().unwrap_or([0.0, 0.0, 1.0]);
        if dot(n, along).abs() > 0.7 {
            // The end of a board: along the face, level.
            along = if n[2].abs() > 0.7 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
            let l = n[0].hypot(n[1]);
            if n[2].abs() <= 0.7 && l > 0.0 {
                along = [-n[1] / l, n[0] / l, 0.0];
            }
        }
        grained(p, n, along, picture_up)
    })
}

/// The UVs of `p` on a face of normal `n` whose grain runs along `along`: to the picture's right, or
/// up it; v is down.
fn grained(p: [f64; 3], n: [f64; 3], along: [f64; 3], picture_up: bool) -> [f64; 2] {
    let across = dot(p, cross(along, n));
    if picture_up { [across, -dot(p, along)] } else { [dot(p, along), across] }
}

/// The level direction of a face of normal `n`; `None` for a flat one.
fn level_of(n: [f64; 3]) -> Option<[f64; 3]> {
    let l = n[0].hypot(n[1]);
    (l > 0.05).then(|| [-n[1] / l, n[0] / l, 0.0])
}

/// The way a run goes on its flat triangle `t`: along its longest edge that a steep face beside it,
/// one of the directions `ways`, runs along too. The edges across a mitre and a diagonal do not.
fn flat_way(mesh: &Mesh, t: &[u32], ways: &[[f64; 3]]) -> [f64; 3] {
    let at = |k: usize| t.get(k % 3).and_then(|&i| mesh.positions.get(i as usize)).map_or([0.0; 3], |p| p.map(f64::from));
    let mut best = ([1.0, 0.0, 0.0], 0.0);
    for k in 0..3 {
        let (a, b) = (at(k), at(k + 1));
        let e = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = dot(e, e).sqrt();
        if let Some(way) = ways.iter().find(|w| dot(e, **w).abs() > 0.99999 * len).filter(|_| len > best.1) {
            best = (*way, len);
        }
    }
    best.0
}

fn run_uvs(mesh: &Mesh, picture_up: bool) -> Mesh {
    let faces: Vec<&[u32]> = mesh.indices.chunks_exact(3).collect();
    let mut ways: Vec<[f64; 3]> = Vec::new();
    for way in faces.iter().filter_map(|t| level_of(normal_of(mesh, t)?)) {
        if !ways.iter().any(|w| dot(*w, way).abs() > 0.99999) {
            ways.push(way);
        }
    }
    unshared(mesh, |k, n, p| {
        let along = level_of(n).unwrap_or_else(|| faces.get(k).map_or([1.0, 0.0, 0.0], |t| flat_way(mesh, t, &ways)));
        grained(p, n, along, picture_up)
    })
}

#[cfg(test)]
mod tests {
    /// Two boxes, 0.1 x 0.02 x 0.7 m upright and 0.5 x 0.02 x 0.1 m level, in one mesh.
    fn frame() -> Mesh {
        use cadcraft_geom::Vec2;
        let mut m = Mesh::new("cabinet-front", crate::ArchId(1));
        let ring = |x0: f64, x1: f64| [Vec2::new(x0, 0.0), Vec2::new(x1, 0.0), Vec2::new(x1, 0.02), Vec2::new(x0, 0.02)];
        m.push_prism(&ring(0.0, 0.1), 0.0, 0.7);
        m.push_prism(&ring(0.1, 0.6), 0.0, 0.1);
        m
    }

    /// The change of u along world direction `d` over the front faces between x0 and x1.
    fn u_along(m: &Mesh, x0: f32, x1: f32, d: [f64; 3]) -> f64 {
        let mut best = 0.0f64;
        for t in m.indices.chunks_exact(3) {
            let p: Vec<_> = t.iter().map(|&i| m.positions[i as usize]).collect();
            if normal_of(m, t).is_none_or(|n| n[1].abs() < 0.9) || p.iter().any(|p| p[0] < x0 - 1e-4 || p[0] > x1 + 1e-4) {
                continue;
            }
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let e: Vec<f64> = (0..3).map(|k| f64::from(p[b][k] - p[a][k])).collect();
                let len = dot([e[0], e[1], e[2]], d);
                if len.abs() > 0.05 && (dot([e[0], e[1], e[2]], [e[0], e[1], e[2]]).sqrt() - len.abs()).abs() < 1e-6 {
                    let du = f64::from(m.uvs[t[b] as usize][0] - m.uvs[t[a] as usize][0]);
                    best = best.max((du / len).abs());
                }
            }
        }
        best
    }

    #[test]
    fn grain_runs_along_the_long_side_of_each_board() {
        let (x, z) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let m = lay_uvs(&frame(), Lay::Boards { up: false, picture_up: false });
        assert_eq!(m.indices.len(), frame().indices.len());
        // One metre of the picture's width is one metre up the stile and across the rail.
        assert!((u_along(&m, 0.0, 0.1, z) - 1.0).abs() < 1e-3 && u_along(&m, 0.0, 0.1, x) < 1e-3, "the stile");
        assert!((u_along(&m, 0.1, 0.6, x) - 1.0).abs() < 1e-3 && u_along(&m, 0.1, 0.6, z) < 1e-3, "the rail");
        // A picture whose grain runs up it is turned, and a carcass stands its grain up everywhere.
        let turned = lay_uvs(&frame(), Lay::Boards { up: false, picture_up: true });
        assert!(u_along(&turned, 0.0, 0.1, z) < 1e-3 && (u_along(&turned, 0.0, 0.1, x) - 1.0).abs() < 1e-3);
        let up = lay_uvs(&frame(), Lay::Boards { up: true, picture_up: false });
        assert!((u_along(&up, 0.1, 0.6, z) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_box_lay_is_in_metres_whatever_way_the_piece_is_turned() {
        // A sphere-like fan would tear with a frame per face; here: the top and a side, turned 30 degrees.
        let (s, c) = 30f64.to_radians().sin_cos();
        let mut m = frame();
        for p in &mut m.positions {
            let (x, y) = (f64::from(p[0]), f64::from(p[1]));
            *p = [(x * c - y * s) as f32, (x * s + y * c) as f32, p[2]];
        }
        let laid = lay_uvs(&m, Lay::Box { rotation: 30.0 });
        for t in laid.indices.chunks_exact(3) {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (i, j) = (t[a] as usize, t[b] as usize);
                let d3: f32 = (0..3).map(|k| (laid.positions[i][k] - laid.positions[j][k]).powi(2)).sum::<f32>().sqrt();
                let d2: f32 = (0..2).map(|k| (laid.uvs[i][k] - laid.uvs[j][k]).powi(2)).sum::<f32>().sqrt();
                assert!((d3 - d2).abs() < 1e-4, "an edge of {d3} m is {d2} in the picture");
            }
        }
    }

    #[test]
    fn hostile_meshes_are_laid_without_panicking() {
        let mut m = frame();
        m.indices.extend([0, 1, 9999, 3]);
        m.positions[0] = [f32::NAN; 3];
        for lay in [Lay::Faces, Lay::Boards { up: false, picture_up: false }, Lay::Box { rotation: f64::NAN }] {
            let out = lay_uvs(&m, lay);
            assert!(out.indices.iter().all(|i| (*i as usize) < out.positions.len()));
        }
        assert!(lay_uvs(&Mesh::new("x", crate::ArchId(0)), Lay::Boards { up: false, picture_up: false }).indices.is_empty());
    }

    use super::*;
    use cadcraft_doc::ArchId;

    fn quad(pts: [[f32; 3]; 4]) -> Mesh {
        Mesh { positions: pts.to_vec().into(), indices: vec![0, 1, 2, 0, 2, 3].into(), ..Mesh::new("wall", ArchId(7)) }
    }

    fn span(r: &Mesh, axis: usize) -> f32 {
        let hi = r.uvs.iter().map(|uv| uv[axis]).fold(f32::MIN, f32::max);
        let lo = r.uvs.iter().map(|uv| uv[axis]).fold(f32::MAX, f32::min);
        hi - lo
    }

    #[test]
    fn face_uvs_on_a_y_running_wall_run_along_the_wall() {
        let m = quad([[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [0.0, 4.0, 3.0], [0.0, 4.0, 0.0]]);
        let r = face_uvs(&m, [1.0, 1.0]);
        assert!((r.normals[0][0].abs() - 1.0).abs() < 1e-5);
        for (p, uv) in r.positions.iter().zip(&r.uvs) {
            assert!((uv[1] + p[2]).abs() < 1e-5, "v {} z {}", uv[1], p[2]);
        }
        assert!((span(&r, 0) - 4.0).abs() < 1e-5, "u span {}", span(&r, 0));
        let scaled = face_uvs(&m, [2.0, 1.5]);
        assert!((span(&scaled, 0) - 2.0).abs() < 1e-5);
        assert!((span(&scaled, 1) - 2.0).abs() < 1e-5);
    }

    #[test]
    fn face_uvs_on_a_roof_plane_run_along_the_eave() {
        let h = 2.0f32;
        let m = quad([[0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [4.0, h, 3.0 + h], [0.0, h, 3.0 + h]]);
        let r = face_uvs(&m, [1.0, 1.0]);
        assert!((span(&r, 0) - 4.0).abs() < 1e-4, "u along eave {}", span(&r, 0));
        assert!((span(&r, 1) - 2.0 * 2f32.sqrt()).abs() < 1e-4, "v along slope {}", span(&r, 1));
        // Positions at the same height along the slope share v.
        assert!((r.uvs[0][1] - r.uvs[1][1]).abs() < 1e-5);
        // A horizontal face uses x, y.
        let flat = face_uvs(&quad([[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [2.0, 3.0, 1.0], [0.0, 3.0, 1.0]]), [1.0, 1.0]);
        assert_eq!(flat.uvs[2], [2.0, -3.0]);
    }

    #[test]
    fn face_uvs_keep_positions_and_triangles() {
        let m = quad([[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [0.0, 4.0, 3.0], [0.0, 4.0, 0.0]]);
        let r = face_uvs(&m, [1.0, 1.0]);
        assert_eq!(r.indices.len(), m.indices.len());
        assert_eq!(r.positions.len(), 6, "every triangle owns its vertices");
        assert_eq!(r.normals.len(), 6);
        assert_eq!(r.uvs.len(), 6);
        for (k, &i) in m.indices.iter().enumerate() {
            assert_eq!(r.positions.get(r.indices[k] as usize), m.positions.get(i as usize));
        }
        assert_eq!(r.material, "wall");
        assert_eq!(r.object, ArchId(7));
        // A degenerate triangle keeps +z; a triangle with a bad index is dropped.
        let d = Mesh { positions: vec![[0.0; 3]; 3].into(), indices: vec![0, 1, 2, 0, 1, 9].into(), ..Mesh::new("x", ArchId(1)) };
        let rd = face_uvs(&d, [1.0, 1.0]);
        assert_eq!(rd.indices.len(), 3);
        assert_eq!(rd.normals[0], [0.0, 0.0, 1.0]);
    }

    #[test]
    fn face_uvs_on_empty_mesh_returns_empty() {
        let m = Mesh::new("wall", ArchId(0));
        let r = face_uvs(&m, [1.0, 1.0]);
        assert!(r.positions.is_empty());
        assert!(r.normals.is_empty());
        assert!(r.uvs.is_empty());
        assert!(r.indices.is_empty());
        assert_eq!(r.material, "wall");
        assert_eq!(r.object, ArchId(0));
    }

    #[test]
    fn face_uvs_on_x_running_wall() {
        // Wall running along X at y=0, from x=0 to x=4, z=0 to z=3.
        let m = quad([[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 3.0], [0.0, 0.0, 3.0]]);
        let r = face_uvs(&m, [1.0, 1.0]);
        // Normal should be (0, -1, 0).
        assert!((r.normals[0][1] + 1.0).abs() < 1e-5, "normal y = {}", r.normals[0][1]);
        // u runs along x, v runs along z.
        for (p, uv) in r.positions.iter().zip(&r.uvs) {
            assert!((uv[0] - p[0]).abs() < 1e-5, "u {} x {}", uv[0], p[0]);
            assert!((uv[1] + p[2]).abs() < 1e-5, "v {} z {}", uv[1], p[2]);
        }
    }

    #[test]
    fn face_uvs_with_zero_and_negative_tile() {
        let m = quad([[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [0.0, 4.0, 3.0], [0.0, 4.0, 0.0]]);
        let r = face_uvs(&m, [0.0, -1.0]);
        // Zero and negative tile components are treated as 1.0.
        assert!((span(&r, 0) - 4.0).abs() < 1e-5, "u span {}", span(&r, 0));
        assert!((span(&r, 1) - 3.0).abs() < 1e-5, "v span {}", span(&r, 1));
    }

    #[test]
    fn face_uvs_on_downward_facing_horizontal() {
        // Horizontal face at z=1 with normal (0, 0, -1).
        let m = quad([[0.0, 0.0, 1.0], [0.0, 3.0, 1.0], [2.0, 3.0, 1.0], [2.0, 0.0, 1.0]]);
        let r = face_uvs(&m, [1.0, 1.0]);
        assert!((r.normals[0][2] + 1.0).abs() < 1e-5, "normal z = {}", r.normals[0][2]);
        // u = x, v = y for horizontal faces regardless of normal direction.
        for (p, uv) in r.positions.iter().zip(&r.uvs) {
            assert!((uv[0] - p[0]).abs() < 1e-5, "u {} x {}", uv[0], p[0]);
            assert!((uv[1] - p[1]).abs() < 1e-5, "v {} y {}", uv[1], p[1]);
        }
    }

    #[test]
    fn face_uvs_with_nan_positions_does_not_crash() {
        let m = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [f32::NAN, 0.0, 0.0], [0.0, 0.0, 0.0]].into(),
            indices: vec![0, 1, 2].into(),
            ..Mesh::new("wall", ArchId(0))
        };
        let r = face_uvs(&m, [1.0, 1.0]);
        assert_eq!(r.positions.len(), 3);
        // Degenerate triangle (two vertices coincide) keeps +z normal.
        assert_eq!(r.normals[0], [0.0, 0.0, 1.0]);
    }

    #[test]
    fn face_uvs_single_triangle() {
        let m = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into(),
            indices: vec![0, 1, 2].into(),
            ..Mesh::new("floor", ArchId(5))
        };
        let r = face_uvs(&m, [1.0, 1.0]);
        assert_eq!(r.positions.len(), 3);
        assert_eq!(r.indices.len(), 3);
        // Horizontal face, seen from above: u = x, v = -y.
        assert_eq!(r.uvs[0], [0.0, 0.0]);
        assert_eq!(r.uvs[1], [1.0, 0.0]);
        assert_eq!(r.uvs[2], [0.0, -1.0]);
    }
}
