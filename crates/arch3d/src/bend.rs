//! Curved walls in 3D: built straight, then bent.
//!
//! A curved wall, with every opening, trim, finish and paint on it, is made as its straight twin:
//! the same wall laid along +x from the origin, as long as the curve is. [`bend`] then carries the
//! meshes onto the curve, cutting triangles where the path turns, so holes, glass and casings
//! follow the wall at any curvature.

use std::collections::BTreeMap;

use cadcraft_arch::join::WallShape;
use cadcraft_doc::Wall;
use cadcraft_doc::arch::curve::WallPath;
use cadcraft_geom::Vec2;

use crate::mesh::Mesh;

/// The straight twin of a curved wall; `None` for a straight wall.
pub(crate) fn twin(wall: &Wall) -> Option<Wall> {
    if !wall.is_curved() {
        return None;
    }
    let length = wall.path()?.length();
    Some(Wall { start: Vec2::ZERO, end: Vec2::new(length, 0.0), curve: None, ..wall.clone() })
}

/// The twin's own ring, uncut by joins ([`bend`] fits its ends).
pub(crate) fn twin_shape(twin: &Wall) -> Option<WallShape> {
    Some(WallShape::new(twin.id, cadcraft_arch::wall::wall_polygon(twin)?, (twin.start, twin.end)))
}

/// How far along the path each face of a wall starts and ends, where its joins cut it.
struct Ends {
    /// `(right face, left face)` at the start and at the end.
    start: (f64, f64),
    end: (f64, f64),
    half: f64,
}

impl Ends {
    /// The ends of the solved ring of a curved wall: at each end, how far along its two corners are.
    fn of(wall: &Wall, path: &WallPath, shape: Option<&WallShape>) -> Option<Ends> {
        let ring = &shape?.polygon;
        let half = wall.thickness / 2.0;
        let len = path.length();
        // The ring starts at the right start corner and ends at the left one (`join::solve_joins`);
        // the corners of the far end are the two neighbours that lie furthest apart across it.
        let along = |p: Vec2, u: f64| -> Option<f64> {
            let (q, d) = path.at(u);
            let v = u + (p - q).dot(d);
            v.is_finite().then_some(v)
        };
        let (q, d) = path.at(len);
        let left_of = |p: &Vec2| (*p - q).dot(d.perp()) > 0.0;
        let far = ring.windows(2).filter(|w| w.iter().all(|p| p.dist(q) < 8.0 * wall.thickness) && left_of(&w[1]) != left_of(&w[0]));
        let end = far.min_by(|a, b| (a[0].dist(q) + a[1].dist(q)).total_cmp(&(b[0].dist(q) + b[1].dist(q))))?;
        Some(Ends { start: (along(*ring.first()?, 0.0)?, along(*ring.last()?, 0.0)?), end: (along(end[0], len)?, along(end[1], len)?), half })
    }

    fn clamp(&self, u: f64, n: f64) -> f64 {
        let f = ((n / self.half + 1.0) / 2.0).clamp(0.0, 1.0);
        let (lo, hi) = (self.start.0 + (self.start.1 - self.start.0) * f, self.end.0 + (self.end.1 - self.end.0) * f);
        u.min(hi).max(lo)
    }
}

/// A vertex while its mesh is being cut.
#[derive(Clone, Copy)]
struct Vertex {
    p: [f64; 3],
    n: [f64; 3],
    uv: [f64; 2],
}

impl Vertex {
    /// The point where the line to `o` crosses `x`. Both directions of an edge give the same point.
    fn cross(&self, o: &Vertex, x: f64) -> Vertex {
        let (a, b) = if self.p.partial_cmp(&o.p) == Some(std::cmp::Ordering::Greater) { (o, self) } else { (self, o) };
        let f = (x - a.p[0]) / (b.p[0] - a.p[0]);
        let mix = |s: f64, t: f64| s + (t - s) * f;
        Vertex {
            p: [x, mix(a.p[1], b.p[1]), mix(a.p[2], b.p[2])],
            n: std::array::from_fn(|i| mix(a.n[i], b.n[i])),
            uv: std::array::from_fn(|i| mix(a.uv[i], b.uv[i])),
        }
    }
}

/// The part of a convex polygon on one side of the plane at `x`.
fn side(poly: &[Vertex], x: f64, below: bool) -> Vec<Vertex> {
    let inside = |v: &Vertex| if below { v.p[0] <= x } else { v.p[0] >= x };
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, a) in poly.iter().enumerate() {
        let Some(b) = poly.get((i + 1) % poly.len()) else { continue };
        if inside(a) {
            out.push(*a);
        }
        if (a.p[0] < x && b.p[0] > x) || (a.p[0] > x && b.p[0] < x) {
            out.push(a.cross(b, x));
        }
    }
    out
}

/// Carry a mesh of the straight twin onto `wall`'s curve. With `shape`, the wall's solved ring, the
/// mesh is the wall itself and its ends are fitted to the joins there.
pub(crate) fn bend(wall: &Wall, shape: Option<&WallShape>, mesh: Mesh) -> Mesh {
    let Some(path) = wall.path().filter(WallPath::is_curved) else { return mesh };
    let ends = Ends::of(wall, &path, shape);
    let step = path.step();
    let cuts = path.points().len() - 1;
    let mut out =
        Mesh { positions: Vec::new().into(), normals: Vec::new().into(), uvs: Vec::new().into(), indices: Vec::new().into(), ..mesh.clone() };
    let mut seen: BTreeMap<[u32; 8], u32> = BTreeMap::new();
    let vertex = |i: u32| -> Option<Vertex> {
        let i = i as usize;
        let (p, n) = (mesh.positions.get(i)?, mesh.normals.get(i)?);
        let uv = mesh.uvs.get(i).copied().unwrap_or([0.0; 2]);
        Some(Vertex { p: p.map(f64::from), n: n.map(f64::from), uv: uv.map(f64::from) })
    };
    let mut emit = |v: &Vertex| -> u32 {
        let [x, y, z] = v.p;
        let u = ends.as_ref().map_or(x, |e| e.clamp(x, y));
        let q = path.point(u, y);
        let (_, d) = path.at(u);
        let left = d.perp();
        let n = [d.x * v.n[0] + left.x * v.n[1], d.y * v.n[0] + left.y * v.n[1], v.n[2]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let n = if l > 1e-12 { n.map(|c| (c / l) as f32) } else { [0.0, 0.0, 1.0] };
        let p = [q.x as f32, q.y as f32, z as f32];
        let uv = v.uv.map(|c| c as f32);
        let key = [p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1]].map(|c| (c + 0.0).to_bits());
        *seen.entry(key).or_insert_with(|| {
            out.positions.push(p);
            out.normals.push(n);
            out.uvs.push(uv);
            (out.positions.len() - 1) as u32
        })
    };
    let mut indices = Vec::with_capacity(mesh.indices.len());
    for t in mesh.indices.chunks_exact(3) {
        let [Some(a), Some(b), Some(c)] = [vertex(t[0]), vertex(t[1]), vertex(t[2])] else { continue };
        let lo = a.p[0].min(b.p[0]).min(c.p[0]);
        let hi = a.p[0].max(b.p[0]).max(c.p[0]);
        let mut rest = vec![a, b, c];
        let mut piece = |poly: &[Vertex]| {
            let ids: Vec<u32> = poly.iter().map(&mut emit).collect();
            for i in 1..ids.len().saturating_sub(1) {
                let tri = [ids[0], ids[i], ids[i + 1]];
                if tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2] {
                    indices.extend(tri);
                }
            }
        };
        let first = ((lo / step).floor().max(0.0) as usize).max(1);
        for k in first..cuts {
            let x = k as f64 * step;
            if x <= lo {
                continue;
            }
            if x >= hi {
                break;
            }
            piece(&side(&rest, x, true));
            rest = side(&rest, x, false);
        }
        piece(&rest);
    }
    out.indices = indices.into();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArchId, Scene3d};
    use cadcraft_doc::ArchModel;
    use cadcraft_doc::arch::curve::OvalArc;
    use cadcraft_doc::arch::{Opening, OpeningKind};

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    /// A half circle wall of radius 3 about the origin, 0.2 thick and 2.4 high.
    fn half_circle() -> ArchModel {
        let mut m = ArchModel::default();
        let mut w = Wall { thickness: 0.2, height: 2.4, ..Wall::default() };
        assert!(w.set_arc(&OvalArc::through(v(3.0, 0.0), v(0.0, 3.0), v(-3.0, 0.0)).unwrap()));
        m.push_wall(w);
        m
    }

    fn volume(m: &Mesh) -> f64 {
        m.indices
            .chunks_exact(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| m.positions[t[k] as usize].map(f64::from));
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
            })
            .sum()
    }

    #[test]
    fn a_curved_wall_is_a_closed_solid_on_its_circle() {
        let scene = Scene3d::build(&half_circle());
        let wall = scene.mesh_for(&ArchId(0)).unwrap();
        assert!(wall.is_manifold());
        let want = std::f64::consts::PI / 2.0 * (3.1f64.powi(2) - 2.9f64.powi(2)) * 2.4;
        assert!((volume(wall) - want).abs() < 0.02, "{} for {want}", volume(wall));
        for p in &wall.positions {
            let r = f64::from(p[0]).hypot(f64::from(p[1]));
            assert!((2.89..3.11).contains(&r), "{r}");
        }
    }

    #[test]
    fn a_window_in_a_curved_wall_is_cut_and_glazed_along_the_curve() {
        let mut m = half_circle();
        let solid = volume(Scene3d::build(&m).mesh_for(&ArchId(0)).unwrap());
        let mut o = Opening::new(ArchId(0), 4.7, 3.0, 1.2, OpeningKind::Window);
        o.sill = 0.9;
        m.push_opening(o);
        let scene = Scene3d::build(&m);
        let wall = scene.meshes.iter().find(|x| x.material == "wall").unwrap();
        assert!(wall.is_manifold());
        let cut = solid - volume(wall);
        // The rough opening is 0.12 larger than the window each way.
        assert!((cut - 3.12 * 1.32 * 0.2).abs() < 0.01, "cut {cut}");
        let glass = scene.meshes.iter().find(|x| x.material.contains("glass")).expect("glass");
        let radii: Vec<f64> = glass.positions.iter().map(|p| f64::from(p[0]).hypot(f64::from(p[1]))).collect();
        assert!(radii.iter().all(|r| (2.85..3.15).contains(r)), "the glass stays in the wall: {radii:?}");
        assert!(glass.triangle_count() > 40, "the glass turns with the wall");
    }
}
