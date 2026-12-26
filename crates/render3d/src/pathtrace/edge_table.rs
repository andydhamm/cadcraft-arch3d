//! The edge table (phase 22): per triangle, the neighbouring face normal across each edge so the
//! shader can bend the shading normal near a crease without changing the geometry.
//!
//! Two corners of an object are one when they lie within [`WELD`] of each other (or within the rounding
//! of its largest coordinate, far from the origin). An edge is a crease when exactly two triangles
//! share it, they meet outward and their normals are more than [`EDGE_ANGLE`] apart.

use super::PathOptions;
use super::scene_gpu::{GpuFrame, GpuScene, GpuTri, PHOTO_EDGES};
use cadcraft_doc::arch::EdgeMode;
use std::collections::{BTreeMap, HashMap};

/// Corners this near on every axis are one (m).
const WELD: f32 = 1e-5;
/// Faces whose normals are less than this apart, or less than this from opposite, make no crease.
const EDGE_ANGLE: f32 = 20.0f32.to_radians();
/// As [`EDGE_ANGLE`] for geometry that is held once: a copy may be stretched, which opens and closes the
/// angles between its faces, so the shader asks for the angle where the copy stands.
const COPY_ANGLE: f32 = 1.0f32.to_radians();
const MAX_AUX_FLOATS: usize = 1 << 25;

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return [0.0, 0.0, 1.0];
    }
    [v[0] / len, v[1] / len, v[2] / len]
}

/// The corners of one object, numbered so that those that are one have one number.
struct Welder {
    near: f32,
    /// The corners met, by cell; a cell is many times `near` wide, so most corners are nowhere near
    /// the next one.
    cells: HashMap<[i64; 3], Vec<(u32, [f32; 3])>>,
}

impl Welder {
    /// Cell widths in units of `near`.
    const CELL: f32 = 64.0;

    /// For an object whose coordinates reach `largest`.
    fn new(largest: f32) -> Self {
        Welder { near: WELD.max(2.0 * f32::EPSILON * largest), cells: HashMap::new() }
    }

    /// The number of corner `p`: the first met within `near` of it, else `next`.
    fn number(&mut self, p: [f32; 3], next: u32) -> u32 {
        let cell = |v: f32| (v / (self.near * Self::CELL)).floor() as i64;
        let range = p.map(|v| cell(v - self.near)..=cell(v + self.near));
        let same = |q: &[f32; 3]| (0..3).all(|k| (q[k] - p[k]).abs() <= self.near);
        for x in range[0].clone() {
            for y in range[1].clone() {
                for z in range[2].clone() {
                    let met = self.cells.get(&[x, y, z]).and_then(|c| c.iter().find(|(_, q)| same(q)));
                    if let Some((n, _)) = met {
                        return *n;
                    }
                }
            }
        }
        self.cells.entry(p.map(cell)).or_default().push((next, p));
        next
    }
}

/// The three corners of every triangle by number: equal ones are one corner of one object.
fn welded(tris: &[GpuTri]) -> Vec<[u32; 3]> {
    let mut largest: BTreeMap<u32, f32> = BTreeMap::new();
    for t in tris {
        let most = largest.entry(t.object).or_default();
        *most = corners(t).iter().flatten().fold(*most, |m, v| m.max(v.abs()));
    }
    let mut objects: BTreeMap<u32, Welder> = largest.into_iter().map(|(object, l)| (object, Welder::new(l))).collect();
    let mut next = 0u32;
    let mut number = |t: &GpuTri| {
        corners(t).map(|p| {
            let n = objects.get_mut(&t.object).map_or(next, |w| w.number(p, next));
            next += u32::from(n == next);
            n
        })
    };
    tris.iter().map(&mut number).collect()
}

fn corners(t: &GpuTri) -> [[f32; 3]; 3] {
    [t.v0, add(t.v0, t.e1), add(t.v0, t.e2)]
}

/// A unit direction in 31 bits: the top one set, then its octahedral coordinates, 15 bits each, of which
/// 16383 is 0 (`pt/edges.wgsl` `oct_decode_dir`).
fn oct_encode_dir(n: [f32; 3]) -> u32 {
    let n = norm(n);
    let sum = (n[0].abs() + n[1].abs() + n[2].abs()).max(1e-8);
    let (mut x, mut y) = (n[0] / sum, n[1] / sum);
    if n[2] < 0.0 {
        let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
        (x, y) = ((1.0 - y.abs()) * sign(x), (1.0 - x.abs()) * sign(y));
    }
    let bits = |v: f32| ((v.clamp(-1.0, 1.0) + 1.0) * 16383.0).round() as u32;
    0x8000_0000 | bits(x) | (bits(y) << 15)
}

/// The edge table of `tris`: three words a triangle, one for each edge (v0 v1, v1 v2, v2 v0), 0 where
/// it is no crease, else the normal across it ([`oct_encode_dir`]).
#[cfg(test)]
pub fn edge_table(tris: &[GpuTri]) -> Vec<u32> {
    table(tris, tris.len())
}

/// The edge table the path tracer reads from the aux buffer at `frame.photo.y`. Triangles from `own` on
/// are held once for their copies ([`COPY_ANGLE`]).
fn table(tris: &[GpuTri], own: usize) -> Vec<u32> {
    let numbers = welded(tris);
    let edge = |t: &[u32; 3], k: usize| (t[k], t[(k + 1) % 3]);
    let mut by_edge: HashMap<(u32, u32), Vec<u32>> = HashMap::with_capacity(tris.len() * 3 / 2);
    for (i, t) in numbers.iter().enumerate() {
        for (a, b) in [0, 1, 2].map(|k| edge(t, k)).into_iter().filter(|(a, b)| a != b) {
            by_edge.entry((a.min(b), a.max(b))).or_default().push(i as u32);
        }
    }
    let mut out = Vec::with_capacity(tris.len() * 3);
    for (i, (tri, t)) in tris.iter().zip(&numbers).enumerate() {
        let least = if i < own { EDGE_ANGLE } else { COPY_ANGLE };
        for k in 0..3 {
            let (a, b) = edge(t, k);
            let other = match by_edge.get(&(a.min(b), a.max(b))).map(Vec::as_slice) {
                Some(&[p, q]) if p != q => (if p as usize == i { q } else { p }) as usize,
                _ => {
                    out.push(0);
                    continue;
                }
            };
            let across = tris.get(other).zip(numbers.get(other)).and_then(|(o, n)| crease((tri, t), (o, n), (a, b), least));
            out.push(across.map_or(0, oct_encode_dir));
        }
    }
    out
}

/// The normal of `other` when it meets `tri` along edge `(a, b)` in an outward crease of more than
/// `least` radians.
fn crease(tri: (&GpuTri, &[u32; 3]), other: (&GpuTri, &[u32; 3]), (a, b): (u32, u32), least: f32) -> Option<[f32; 3]> {
    let (n0, n1) = (norm(tri.0.n), norm(other.0.n));
    let angle = dot(n0, n1).clamp(-1.0, 1.0).acos();
    if angle <= least || angle >= std::f32::consts::PI - least {
        return None;
    }
    let on = corners(tri.0).into_iter().zip(tri.1).find(|(_, n)| **n == a)?.0;
    let far = corners(other.0).into_iter().zip(other.1).find(|(_, n)| **n != a && **n != b)?.0;
    (dot(sub(far, on), n0) < 0.0).then_some(n1)
}

/// Append the edge table when `opts.edges` requests it, and record the offset in `frame.photo`.
pub(super) fn fill(scene: &mut GpuScene, frame: &mut GpuFrame, opts: &PathOptions) {
    frame.photo[0] &= !PHOTO_EDGES;
    frame.photo[1] = 0;
    frame.photo[2] = 0;
    frame.photo[3] = 0;
    frame.photo_f[0] = 0.0;

    match opts.edges {
        EdgeMode::Off => {}
        _ => {
            let table = table(&scene.tris, scene.shared.first().map_or(scene.tris.len(), |r| r.start));
            let need = scene.ies.len() + table.len();
            if need > MAX_AUX_FLOATS {
                return;
            }

            let offset = scene.ies.len() as u32;
            scene.ies.extend(table.iter().map(|&word| f32::from_bits(word)));
            frame.photo[0] |= PHOTO_EDGES;
            frame.photo[1] = offset;
            frame.photo[2] = scene.tris.len() as u32;

            match opts.edges {
                EdgeMode::Radius(r) => frame.photo_f[0] = r as f32,
                EdgeMode::PerMaterial => frame.photo_f[0] = -1.0,
                // Not reached: the table is only built when edges are on.
                EdgeMode::Off => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pathtrace::maps::MapPlan;
    use crate::pathtrace::scene_gpu::build_with;
    use cadcraft_arch3d::copies::Copies;
    use cadcraft_doc::arch::{Furnishing, SymbolMesh, SymbolPart};
    use cadcraft_doc::{ArchId, ArchModel};

    /// The shader's `oct_decode_dir`, word for word.
    fn decoded(word: u32) -> [f32; 3] {
        let part = |w: u32| (w & 0x7fff) as f32 / 16383.0 - 1.0;
        let (mut x, mut y) = (part(word), part(word >> 15));
        let z = 1.0 - x.abs() - y.abs();
        if z < 0.0 {
            let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
            (x, y) = ((1.0 - y.abs()) * sign(x), (1.0 - x.abs()) * sign(y));
        }
        norm([x, y, z])
    }

    #[test]
    fn a_direction_is_read_as_it_was_written_whichever_way_it_points() {
        let mut dirs = vec![[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
        for k in 0..400 {
            let (turn, z) = (k as f32 * 2.4, k as f32 / 200.0 - 0.997);
            let r = (1.0 - z * z).max(0.0).sqrt();
            dirs.push([r * turn.cos(), r * turn.sin(), z]);
        }
        for d in dirs {
            let got = decoded(oct_encode_dir(d));
            assert!((0..3).all(|k| (got[k] - d[k]).abs() < 2e-4), "{d:?} was read as {got:?}");
            assert_ne!(oct_encode_dir(d), 0, "a crease is never read as none");
        }
    }

    /// Six turned copies of a stack of four boxes, every face with corners of its own, `unit` symbol
    /// units to the metre, `far` from the origin.
    fn stacks(unit: f32, far: f64) -> cadcraft_arch3d::Scene3d {
        let mut part = SymbolPart { name: "b".into(), base_color: [0.7, 0.7, 0.7, 1.0], ..Default::default() };
        for k in 0..4 {
            let (z0, z1) = (k as f32 * 0.25, k as f32 * 0.25 + 0.2);
            let v = |i: usize| {
                let (x, y) = ([-1.0, 1.0, 1.0, -1.0][i % 4], [-1.0, -1.0, 1.0, 1.0][i % 4]);
                [x * 0.2513, y * 0.2017, if i < 4 { z0 } else { z1 }].map(|v: f32| v * unit)
            };
            for q in [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]] {
                let base = part.positions.len() as u32;
                part.positions.extend(q.map(v));
                part.normals.extend([[0.0, 0.0, 1.0]; 4]);
                part.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
            }
        }
        let mut m = ArchModel::default();
        m.symbols.insert("s".into(), SymbolMesh { key: "s".into(), parts: vec![part], ..Default::default() });
        for k in 0..6u32 {
            m.furnishings.push(Furnishing {
                id: ArchId(k),
                symbol: "s".into(),
                at: [far + f64::from(k % 3) * 0.9, far * 0.7 + f64::from(k / 3) * 0.9],
                rotation: f64::from(k) * 37.0 + 20.0,
                size: [0.5026, 0.4034, 0.95],
                mirrored: k % 4 == 1,
                ..Default::default()
            });
        }
        cadcraft_arch3d::Scene3d::build(&m)
    }

    #[test]
    fn every_edge_of_a_box_is_rounded_whatever_its_unit_its_turn_and_its_place() {
        for (unit, far) in [(1.0, 0.0), (1000.0, 0.0), (39.37, 0.0), (0.001, 0.0), (1.0, 100.0), (1000.0, 1000.0)] {
            let scene = stacks(unit, far);
            let creases = |worth| {
                let g = build_with(&scene, false, None, &MapPlan::default(), &Copies::of(&scene, worth));
                let own = g.shared.first().map_or(g.tris.len(), |r| r.start);
                (g.tris.len() / 48, table(&g.tris, own).iter().filter(|w| **w != 0).count())
            };
            // Twelve edges a box, each seen from both its faces.
            assert_eq!(creases(usize::MAX), (6, 6 * 4 * 24), "unit {unit}, {far} m away, each its own");
            assert_eq!(creases(1), (1, 4 * 24), "unit {unit}, {far} m away, held once");
        }
    }

    #[test]
    fn a_nearly_flat_joint_is_no_crease_and_is_left_to_the_shader_in_a_copy() {
        let tri = |v0, e1, e2, n: [f32; 3]| GpuTri { v0, e1, e2, n: norm(n), ..Default::default() };
        let (s, c) = 10.0f32.to_radians().sin_cos();
        let flat = tri([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let bent = tri([0.0, 0.0, 0.0], [0.0, -c, -s], [1.0, 0.0, 0.0], [0.0, -s, c]);
        assert!(edge_table(&[flat, bent]).iter().all(|w| *w == 0));
        assert_eq!(table(&[flat, bent], 0).iter().filter(|w| **w != 0).count(), 2);
    }
}
