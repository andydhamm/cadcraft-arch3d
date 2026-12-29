//! Ray picking: a median-split AABB tree over every scene triangle.
//!
//! [`Bvh::build`] flattens the triangles of a [`Scene3d`] (skipping any with a
//! non-finite corner or an out-of-range index, the same rule as the renderer's
//! upload) and [`Bvh::ray`] returns the nearest hit. Equal distances break by
//! the lower mesh (then triangle) index so results are deterministic. Hostile
//! rays (zero/non-finite direction, bad `max_t`) yield `None`.

use cadcraft_doc::ArchId;
use cadcraft_geom::Vec3;

pub mod field;

use crate::Scene3d;
use crate::copies::{Copies, Copy, Place, Source, WORTH_SHARING, off_by};
use crate::incremental::{ObjectKind, object_kind_of};
use crate::probe::pick_part;

/// Hard cap on tree nodes. The tree is built left side first, so a scene that reaches the cap leaves
/// the rest of its triangles in one leaf that every ray walks: the cap is far above what a large
/// house needs (about one node for every two triangles).
pub const MAX_NODES: usize = 1 << 21;
/// Maximum tree depth.
pub const MAX_DEPTH: usize = 32;
/// Leaves at or below this triangle count are never split.
const LEAF_SIZE: usize = 4;

/// The nearest surface a pick ray struck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickHit {
    /// The arch object owning the struck mesh.
    pub object: ArchId,
    /// Part name from [`pick_part`] (`"wall"`, `"leaf"`, `"floor"`, …).
    pub part: &'static str,
    /// The kind of object that owns the mesh (material-aware, unlike `part`).
    pub owner: ObjectKind,
    /// Distance along the (normalised) ray.
    pub distance: f64,
    /// World-space hit point.
    pub point: Vec3,
}

#[derive(Debug, Clone, Copy)]
struct Tri {
    a: Vec3,
    b: Vec3,
    c: Vec3,
    mesh: u32,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    min: [f64; 3],
    max: [f64; 3],
    /// Leaf: first slot in `order`. Inner: unused.
    start: u32,
    /// Leaf: triangle count (> 0). Inner: 0.
    count: u32,
    /// Inner: child node indices.
    left: u32,
    right: u32,
}

/// A tree over triangles in one space.
#[derive(Debug, Clone, Default)]
struct Tree {
    /// Triangles in order (mesh index, then triangle index).
    tris: Vec<Tri>,
    /// Permutation of `tris` indices; leaves cover contiguous slices.
    order: Vec<u32>,
    nodes: Vec<Node>,
}

/// A copy of a geometry whose tree is held once.
#[derive(Debug, Clone)]
struct PlacedTree {
    /// Its place in [`Bvh::shared`].
    tree: usize,
    /// The map from the scene to the tree's space.
    back: Place,
    /// The mesh index of the tree's mesh 0.
    first_mesh: u32,
    /// Its box in the scene.
    bounds: Node,
}

/// A bounding-volume hierarchy over the triangles of a scene. Geometry with many copies
/// ([`crate::copies`]) has one tree, which every copy's rays are taken to; what such a ray strikes is
/// where the scene's own corners are within [`off_by`].
#[derive(Debug, Clone, Default)]
pub struct Bvh {
    own: Tree,
    shared: Vec<Tree>,
    copies: Vec<PlacedTree>,
    meshes: Vec<Mark>,
}

/// Part name, owning object and owner kind of a mesh.
type Mark = (&'static str, ArchId, ObjectKind);

/// The nearest hit along a ray through `meshes`. `strikes` tells of every triangle the ray meets, as [`Bvh::strikes`].
fn nearest(
    meshes: &[Mark],
    origin: Vec3,
    dir: Vec3,
    max_t: f64,
    strikes: impl FnOnce(Vec3, &mut dyn FnMut(f64, u32, u32) -> f64),
) -> Option<PickHit> {
    if !origin.is_finite() || !dir.is_finite() || !max_t.is_finite() || max_t <= 0.0 {
        return None;
    }
    let len = dir.len();
    if !(len > 0.0) || !len.is_finite() {
        return None;
    }
    let d = dir * (1.0 / len);
    if !d.is_finite() {
        return None;
    }
    let mut best_t = max_t;
    let mut best: Option<(u32, u32, f64)> = None; // (mesh, triangle, t)
    let part = |mesh: u32| meshes.get(mesh as usize).map_or(0, |(part, _, _)| pick_priority(part));
    strikes(d, &mut |t, mesh, tri| {
        let better = match best {
            None => t <= best_t,
            Some((bmesh, btri, bt)) => t < bt || (t == bt && (part(mesh), mesh, tri) < (part(bmesh), bmesh, btri)),
        };
        if better {
            best_t = t;
            best = Some((mesh, tri, t));
        }
        best_t
    });
    let (mesh, _, t) = best?;
    let (part, object, owner) = *meshes.get(mesh as usize)?;
    Some(PickHit { object, part, owner, distance: t, point: origin + d * t })
}

fn comp(v: Vec3, i: usize) -> f64 {
    match i {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

fn corner(p: Option<&[f32; 3]>) -> Option<Vec3> {
    let p = p?;
    let v = Vec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
    v.is_finite().then_some(v)
}

const PICK_DISTANCE_EPS: f64 = 1e-6;

fn pick_priority(part: &str) -> u8 {
    match part {
        "terrain" | "path" => 1,
        _ => 0,
    }
}

fn pick_hit_cmp(a: &PickHit, b: &PickHit) -> std::cmp::Ordering {
    let d = (a.distance - b.distance).abs();
    if d > PICK_DISTANCE_EPS {
        return a.distance.partial_cmp(&b.distance).unwrap_or(std::cmp::Ordering::Equal);
    }
    pick_priority(a.part).cmp(&pick_priority(b.part)).then_with(|| a.object.0.cmp(&b.object.0)).then_with(|| a.part.cmp(b.part))
}

/// Build the tree for `scene`. An empty scene gives an empty tree.
pub fn build(scene: &Scene3d) -> Bvh {
    Bvh::build(scene)
}

impl Bvh {
    /// Build the tree for `scene`.
    pub fn build(scene: &Scene3d) -> Bvh {
        Bvh::sharing(scene, WORTH_SHARING)
    }

    /// [`Bvh::build`] with one tree for the copies of a geometry when that saves `worth` triangles.
    pub fn sharing(scene: &Scene3d, worth: usize) -> Bvh {
        let found = Copies::of(scene, worth);
        let meshes = scene.meshes.iter().map(|m| (pick_part(m), m.object, object_kind_of(m))).collect();
        let own = scene.meshes.iter().enumerate().filter(|(i, _)| found.of_mesh(*i).is_none());
        let own = Tree::over(own.filter_map(|(i, m)| Some((u32::try_from(i).ok()?, &m.positions[..], &m.indices[..]))));
        let tree = |s: &Source| Tree::over((0u32..).zip(s.parts.iter()).map(|(i, p)| (i, &p.positions[..], &p.indices[..])));
        let shared = found.sources.iter().map(tree).collect();
        let placed = |c: &Copy| {
            let corners = scene.meshes.get(c.meshes.clone())?.iter().flat_map(|m| &m.positions);
            let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for p in corners {
                for k in 0..3 {
                    (min[k], max[k]) = (min[k].min(f64::from(p[k])), max[k].max(f64::from(p[k])));
                }
            }
            let pad = off_by(min.iter().chain(&max).fold(0.0, |m, v| v.abs().max(m)));
            let bounds = Node { min: min.map(|v| v - pad), max: max.map(|v| v + pad), start: 0, count: 0, left: 0, right: 0 };
            Some(PlacedTree { tree: c.source, back: c.place.inverse()?, first_mesh: u32::try_from(c.meshes.start).ok()?, bounds })
        };
        Bvh { own, shared, copies: found.copies.iter().filter_map(placed).collect(), meshes }
    }

    /// Whether the tree holds no triangles.
    pub fn is_empty(&self) -> bool {
        self.triangle_count() == 0
    }

    /// Number of triangles indexed, those of every copy counted.
    pub fn triangle_count(&self) -> usize {
        self.own.tris.len() + self.copies.iter().filter_map(|c| self.shared.get(c.tree)).map(|t| t.tris.len()).sum::<usize>()
    }

    /// Number of tree nodes.
    pub fn node_count(&self) -> usize {
        self.own.nodes.len() + self.shared.iter().map(|t| t.nodes.len()).sum::<usize>()
    }

    /// Tell `strike` of every triangle the ray `o + t * d` (unit `d`) meets up to `limit`: the distance,
    /// the mesh, and the triangle's number, which rises within a mesh. It returns the limit from there on.
    fn strikes(&self, o: Vec3, d: Vec3, limit: f64, mut strike: impl FnMut(f64, u32, u32) -> f64) {
        let mut limit = self.own.strikes(o, d, limit, &mut strike);
        for c in &self.copies {
            let Some(tree) = self.shared.get(c.tree).filter(|_| box_hit(&c.bounds, o, d, limit)) else { continue };
            // The direction keeps the length the map gives it, so a distance is the scene's.
            let (p, v) = (c.back.point([o.x, o.y, o.z]), c.back.vector([d.x, d.y, d.z]));
            let mut own = |t: f64, mesh: u32, tri: u32| strike(t, c.first_mesh.saturating_add(mesh), tri);
            limit = tree.strikes(Vec3::new(p[0], p[1], p[2]), Vec3::new(v[0], v[1], v[2]), limit, &mut own);
        }
    }

    /// Nearest hit of the ray `origin + t * dir` with `0 < t <= max_t`.
    ///
    /// `dir` is normalised internally; a zero or non-finite direction, a
    /// non-finite origin, or a non-finite / non-positive `max_t` gives `None`.
    pub fn ray(&self, origin: Vec3, dir: Vec3, max_t: f64) -> Option<PickHit> {
        nearest(&self.meshes, origin, dir, max_t, |d, strike| self.strikes(origin, d, max_t, strike))
    }

    /// Every strike the ray makes, in increasing distance (then mesh) order. The far end is
    /// `f64::MAX`, which is what [`Scene3d::pick_filtered`] needs to walk through all hits.
    /// An empty scene or a zero / non-finite direction yields an empty list.
    pub fn rays_all(&self, origin: Vec3, dir: Vec3) -> Vec<PickHit> {
        if self.is_empty() || !origin.is_finite() || !dir.is_finite() {
            return Vec::new();
        }
        let len = dir.len();
        if !(len > 0.0) || !len.is_finite() {
            return Vec::new();
        }
        let d = dir * (1.0 / len);
        if !d.is_finite() {
            return Vec::new();
        }
        let max_t = f64::MAX;
        let mut hits: Vec<(f64, u32, PickHit)> = Vec::new();
        self.strikes(origin, d, max_t, |t, mesh, _| {
            if let Some((part, object, owner)) = self.meshes.get(mesh as usize) {
                hits.push((t, mesh, PickHit { object: *object, part, owner: *owner, distance: t, point: origin + d * t }));
            }
            max_t
        });
        hits.sort_by(|a, b| {
            let (t0, _, ha) = a;
            let (t1, _, hb) = b;
            let d = (t0 - t1).abs();
            if d > PICK_DISTANCE_EPS {
                return t0.partial_cmp(t1).unwrap_or(std::cmp::Ordering::Equal);
            }
            let p = pick_priority(ha.part);
            let q = pick_priority(hb.part);
            p.cmp(&q).then_with(|| a.1.cmp(&b.1)).then_with(|| ha.part.cmp(hb.part))
        });
        hits.into_iter().map(|(_, _, h)| h).collect()
    }

    /// The distance of the nearest strike at least `t_min` out along the ray — the hit
    /// [`Scene3d::pick_filtered`] advances past when no accepted hit exists.
    pub fn nearest_rejected(&self, origin: Vec3, dir: Vec3, t_min: f64) -> Option<f64> {
        self.rays_all(origin, dir)
            .iter()
            .filter(|h| h.distance >= t_min)
            .min_by(|a, b| a.distance.partial_cmp(&b.distance).unwrap_or(std::cmp::Ordering::Equal))
            .map(|h| h.distance)
    }
}

impl Tree {
    /// The tree over meshes given by number, corners and indices.
    fn over<'a>(meshes: impl Iterator<Item = (u32, &'a [[f32; 3]], &'a [u32])>) -> Tree {
        let mut tree = Tree::default();
        for (mesh, positions, indices) in meshes {
            for g in indices.chunks_exact(3) {
                let at = |k: usize| g.get(k).and_then(|&i| corner(positions.get(i as usize)));
                if let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) {
                    tree.tris.push(Tri { a, b, c, mesh });
                }
            }
        }
        // Triangle indices must fit u32.
        if tree.tris.is_empty() || u32::try_from(tree.tris.len()).is_err() {
            tree.tris.clear();
            return tree;
        }
        tree.order = (0..tree.tris.len() as u32).collect();
        let n = tree.order.len();
        tree.split(0, n, 0);
        tree
    }

    /// As [`Bvh::strikes`]; the limit it ends with.
    fn strikes(&self, o: Vec3, d: Vec3, mut limit: f64, strike: &mut impl FnMut(f64, u32, u32) -> f64) -> f64 {
        let mut stack: Vec<u32> = if self.nodes.is_empty() { Vec::new() } else { vec![0] };
        while let Some(ni) = stack.pop() {
            let Some(node) = self.nodes.get(ni as usize) else { continue };
            if !box_hit(node, o, d, limit) {
                continue;
            }
            if node.count == 0 {
                // Push right first so the left child is visited first.
                stack.push(node.right);
                stack.push(node.left);
                continue;
            }
            for slot in node.start..node.start.saturating_add(node.count) {
                let Some(&ti) = self.order.get(slot as usize) else { continue };
                let Some(tri) = self.tris.get(ti as usize) else { continue };
                if let Some(t) = tri_hit(tri, o, d) {
                    limit = strike(t, tri.mesh, ti);
                }
            }
        }
        limit
    }

    fn centroid(&self, idx: u32) -> Vec3 {
        match self.tris.get(idx as usize) {
            Some(t) => (t.a + t.b + t.c) * (1.0 / 3.0),
            None => Vec3::new(0.0, 0.0, 0.0),
        }
    }

    /// Build the node covering `order[lo..hi]`; returns its index.
    fn split(&mut self, lo: usize, hi: usize, depth: usize) -> Option<u32> {
        let id = u32::try_from(self.nodes.len()).ok()?;
        let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let (mut cmin, mut cmax) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &i in self.order.get(lo..hi)? {
            let t = self.tris.get(i as usize)?;
            let c = self.centroid(i);
            for k in 0..3 {
                for p in [t.a, t.b, t.c] {
                    min[k] = min[k].min(comp(p, k));
                    max[k] = max[k].max(comp(p, k));
                }
                cmin[k] = cmin[k].min(comp(c, k));
                cmax[k] = cmax[k].max(comp(c, k));
            }
        }
        let count = hi - lo;
        self.nodes.push(Node { min, max, start: lo as u32, count: count as u32, left: 0, right: 0 });
        let ext = [cmax[0] - cmin[0], cmax[1] - cmin[1], cmax[2] - cmin[2]];
        let ax = if ext[0] >= ext[1] && ext[0] >= ext[2] {
            0
        } else if ext[1] >= ext[2] {
            1
        } else {
            2
        };
        let room = self.nodes.len() + 2 <= MAX_NODES;
        if count <= LEAF_SIZE || depth >= MAX_DEPTH || !room || !(ext[ax] > 0.0) {
            return Some(id);
        }
        // Median split by centroid along the widest axis; index breaks ties.
        let mut part: Vec<u32> = self.order.get(lo..hi)?.to_vec();
        part.sort_by(|&a, &b| {
            let ka = comp(self.centroid(a), ax);
            let kb = comp(self.centroid(b), ax);
            ka.total_cmp(&kb).then(a.cmp(&b))
        });
        self.order.get_mut(lo..hi)?.copy_from_slice(&part);
        let mid = lo + count / 2;
        let left = self.split(lo, mid, depth + 1)?;
        let right = self.split(mid, hi, depth + 1)?;
        let node = self.nodes.get_mut(id as usize)?;
        node.count = 0;
        node.left = left;
        node.right = right;
        Some(id)
    }
}

/// Slab test of the ray against a node box, limited to `[0, t_max]`.
fn box_hit(node: &Node, o: Vec3, d: Vec3, t_max: f64) -> bool {
    let (mut t0, mut t1) = (0.0f64, t_max);
    for k in 0..3 {
        let (oc, dc) = (comp(o, k), comp(d, k));
        let (lo, hi) = (node.min[k], node.max[k]);
        if dc == 0.0 {
            if oc < lo || oc > hi {
                return false;
            }
            continue;
        }
        let inv = 1.0 / dc;
        let (mut a, mut b) = ((lo - oc) * inv, (hi - oc) * inv);
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Möller–Trumbore, double sided; returns `t > 0`.
fn tri_hit(tri: &Tri, o: Vec3, d: Vec3) -> Option<f64> {
    let e1 = tri.b - tri.a;
    let e2 = tri.c - tri.a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    if !(det.abs() > 1e-14) {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - tri.a;
    let u = s.dot(p) * inv;
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t.is_finite() && t > 1e-9).then_some(t)
}

impl Scene3d {
    /// Nearest hit of an infinite ray. Only the meshes the ray comes near are looked at.
    pub fn pick(&self, origin: Vec3, dir: Vec3) -> Option<PickHit> {
        field::Trees::default().over(self, &Copies::default()).ray(origin, dir, f64::MAX)
    }

    /// Nearest hit of an infinite ray against a prebuilt tree.
    pub fn pick_with(&self, bvh: &Bvh, origin: Vec3, dir: Vec3) -> Option<PickHit> {
        bvh.ray(origin, dir, f64::MAX)
    }

    /// Nearest hit of an infinite ray against a prebuilt tree, skipping hits
    /// rejected by `accept`. Re-casts the ray up to 64 times, each time
    /// advancing past the most recent rejected hit. Returns `None` when no
    /// accepted hit exists.
    pub fn pick_filtered(&self, bvh: &Bvh, origin: Vec3, dir: Vec3, accept: &dyn Fn(&PickHit) -> bool) -> Option<PickHit> {
        let mut t_min = 0.0f64;
        for _ in 0..64 {
            let hits = bvh.rays_all(origin, dir);
            let accepted = hits.into_iter().filter(|h| h.distance >= t_min).filter(|h| accept(h)).min_by(pick_hit_cmp);
            if let Some(h) = accepted {
                return Some(h);
            }
            if let Some(nearest) = bvh.nearest_rejected(origin, dir, t_min) {
                t_min = nearest + 1e-6;
                if t_min >= f64::MAX {
                    return None;
                }
            } else {
                return None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mesh;

    #[test]
    fn pick_filtered_skips_rejected() {
        let mut tri1 = Mesh {
            positions: [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(|p| [p[0], p[1], p[2]]).to_vec().into(),
            normals: vec![[0.0, 0.0, 1.0]; 3].into(),
            uvs: vec![[0.0, 0.0]; 3].into(),
            indices: vec![0, 1, 2].into(),
            ..Mesh::new("test", ArchId(9))
        };
        tri1.level_elevation = 0.0;
        let mut tri2 = Mesh {
            positions: [[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]].map(|p| [p[0], p[1], p[2]]).to_vec().into(),
            normals: vec![[0.0, 0.0, 1.0]; 3].into(),
            uvs: vec![[0.0, 0.0]; 3].into(),
            indices: vec![0, 1, 2].into(),
            ..Mesh::new("test", ArchId(10))
        };
        tri2.level_elevation = 0.0;
        let scene = Scene3d { meshes: vec![tri1, tri2], ..Scene3d::default() };
        let bvh = Bvh::build(&scene);
        let hit = scene.pick_filtered(&bvh, Vec3::new(0.5, -1.0, 0.5), Vec3::new(0.0, 1.0, 0.0), &|h| h.distance > 1.0);
        assert!(hit.is_none());
    }

    #[test]
    fn pick_filtered_all_rejected() {
        let mut tri = Mesh {
            positions: [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(|p| [p[0], p[1], p[2]]).to_vec().into(),
            normals: vec![[0.0, 0.0, 1.0]; 3].into(),
            uvs: vec![[0.0, 0.0]; 3].into(),
            indices: vec![0, 1, 2].into(),
            ..Mesh::new("test", ArchId(9))
        };
        tri.level_elevation = 0.0;
        let scene = Scene3d { meshes: vec![tri], ..Scene3d::default() };
        let bvh = Bvh::build(&scene);
        let hit = scene.pick_filtered(&bvh, Vec3::new(0.5, -1.0, 0.5), Vec3::new(0.0, 1.0, 0.0), &|_| false);
        assert!(hit.is_none());
    }

    #[test]
    fn bvh_build_no_triangles() {
        let mesh = Mesh::new("test", ArchId(1));
        let scene = Scene3d { meshes: vec![mesh], ..Scene3d::default() };
        let bvh = Bvh::build(&scene);
        assert!(bvh.is_empty());
        assert_eq!(bvh.triangle_count(), 0);
    }

    #[test]
    fn bvh_build_with_nan_positions() {
        let mut m = Mesh::new("test", ArchId(1));
        m.positions = vec![[0.0, 0.0, 0.0], [f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]].into();
        m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m.uvs = vec![[0.0, 0.0]; 3].into();
        m.indices = vec![0, 1, 2].into();
        let scene = Scene3d { meshes: vec![m], ..Scene3d::default() };
        let bvh = Bvh::build(&scene);
        // The triangle has a NaN corner, so it should be skipped.
        assert!(bvh.is_empty());
    }

    #[test]
    fn bvh_build_with_infinity_positions() {
        let mut m = Mesh::new("test", ArchId(1));
        m.positions = vec![[0.0, 0.0, 0.0], [f32::INFINITY, 0.0, 0.0], [1.0, 0.0, 0.0]].into();
        m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m.uvs = vec![[0.0, 0.0]; 3].into();
        m.indices = vec![0, 1, 2].into();
        let scene = Scene3d { meshes: vec![m], ..Scene3d::default() };
        let bvh = Bvh::build(&scene);
        // The triangle has an Infinity corner, so it should be skipped.
        assert!(bvh.is_empty());
    }

    #[test]
    fn pick_empty_scene_returns_none() {
        let scene = Scene3d::default();
        let bvh = Bvh::build(&scene);
        assert!(scene.pick_with(&bvh, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)).is_none());
    }

    #[test]
    fn pick_zero_direction_returns_none() {
        let mut m = Mesh::new("test", ArchId(1));
        m.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m.uvs = vec![[0.0, 0.0]; 3].into();
        m.indices = vec![0, 1, 2].into();
        let scene = Scene3d { meshes: vec![m], ..Scene3d::default() };
        let bvh = Bvh::build(&scene);
        assert!(scene.pick_with(&bvh, Vec3::new(0.5, 0.5, 1.0), Vec3::ZERO).is_none());
    }

    #[test]
    fn pick_tie_breaks_by_lower_index() {
        // Two triangles at same z, same distance from ray; lower mesh index wins.
        let mut m1 = Mesh::new("test", ArchId(1));
        m1.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        m1.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m1.uvs = vec![[0.0, 0.0]; 3].into();
        m1.indices = vec![0, 1, 2].into();
        let mut m2 = Mesh::new("test", ArchId(2));
        m2.positions = vec![[0.5, 0.5, 0.0], [1.5, 0.5, 0.0], [0.5, 1.5, 0.0]].into();
        m2.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m2.uvs = vec![[0.0, 0.0]; 3].into();
        m2.indices = vec![0, 1, 2].into();
        let scene = Scene3d { meshes: vec![m1, m2], ..Scene3d::default() };
        let bvh = Bvh::build(&scene);
        // Ray through center hits both triangles at z=0; m1's triangle comes first.
        let hit = scene.pick_with(&bvh, Vec3::new(0.5, 0.5, 1.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(hit.is_some());
        assert_eq!(hit.unwrap().object, ArchId(1));
    }

    /// A scene the size of a large house: no part of it is left as one long list of triangles.
    #[test]
    fn a_large_scene_is_split_down_to_small_leaves() {
        let mut mesh = Mesh::new("floor", ArchId(1));
        for i in 0..120u32 {
            for j in 0..120u32 {
                let (x, y) = (i as f32, j as f32);
                let at = mesh.positions.len() as u32;
                mesh.positions.extend([[x, y, 0.0], [x + 1.0, y, 0.0], [x + 1.0, y + 1.0, 0.0], [x, y + 1.0, 0.0]]);
                mesh.indices.extend([at, at + 1, at + 2, at, at + 2, at + 3]);
            }
        }
        let bvh = Bvh::build(&Scene3d { meshes: vec![mesh], ..Default::default() });
        assert_eq!(bvh.triangle_count(), 28_800);
        let longest = bvh.own.nodes.iter().map(|n| n.count as usize).max().unwrap_or(0);
        assert!(longest <= LEAF_SIZE, "a leaf holds {longest} triangles");
        let hit = bvh.ray(Vec3::new(119.3, 119.6, 5.0), Vec3::new(0.0, 0.0, -1.0), 100.0);
        assert!(hit.is_some_and(|h| (h.distance - 5.0).abs() < 1e-9));
    }

    #[test]
    fn rays_all_returns_all_hits_in_order() {
        let mut m1 = Mesh::new("test", ArchId(1));
        m1.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
        m1.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m1.uvs = vec![[0.0, 0.0]; 3].into();
        m1.indices = vec![0, 1, 2].into();
        let mut m2 = Mesh::new("test", ArchId(2));
        m2.positions = vec![[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]].into();
        m2.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        m2.uvs = vec![[0.0, 0.0]; 3].into();
        m2.indices = vec![0, 1, 2].into();
        let scene = Scene3d { meshes: vec![m1, m2], ..Scene3d::default() };
        let bvh = Bvh::build(&scene);
        let hits = bvh.rays_all(Vec3::new(0.5, 0.5, 2.0), Vec3::new(0.0, 0.0, -1.0));
        assert_eq!(hits.len(), 2);
        assert!(hits[0].distance < hits[1].distance);
    }

    #[test]
    fn shared_copies_are_picked_as_their_own_triangles_are() {
        use cadcraft_doc::arch::{Furnishing, SymbolMesh, SymbolPart};
        let mut part = SymbolPart { name: "p".into(), ..Default::default() };
        for k in 0..30u32 {
            let (s, c) = (f64::from(k) * 2.4).sin_cos();
            let at = |r: f64, z: f64| [(r * c) as f32, (r * s) as f32, z as f32];
            part.positions.extend([at(0.1, 0.05 * f64::from(k)), at(0.6, 0.05 * f64::from(k)), at(0.4, 0.05 * f64::from(k) + 0.3)]);
            part.normals.extend([[0.0, 0.0, 1.0]; 3]);
            part.indices.extend([3 * k, 3 * k + 1, 3 * k + 2]);
        }
        let mut m = cadcraft_doc::ArchModel::default();
        m.symbols.insert("s".into(), SymbolMesh { parts: vec![part.clone(), part], ..Default::default() });
        for k in 0..6u32 {
            let at = [f64::from(k) * 0.9, f64::from(k % 2)];
            let (rotation, mirrored) = (f64::from(k) * 50.0, k % 3 == 0);
            m.furnishings.push(Furnishing { id: ArchId(k), symbol: "s".into(), at, rotation, mirrored, size: [1.0, 1.2, 1.7], ..Default::default() });
        }
        let scene = Scene3d::build(&m);
        let (own, shared) = (Bvh::build(&scene), Bvh::sharing(&scene, 1));
        assert_eq!((own.copies.len(), shared.copies.len()), (0, 6));
        assert_eq!(own.triangle_count(), shared.triangle_count());
        assert!(shared.node_count() * 4 < own.node_count());
        let (mut struck, mut rims) = (0, 0);
        for k in 0..600u32 {
            let from = Vec3::new(f64::from(k % 30) * 0.2 - 0.5, -4.0, 0.1037 + f64::from(k / 30) * 0.0897);
            let dir = Vec3::new(f64::from(k % 7) * 0.02 - 0.06, 1.0, 0.0);
            let (a, b) = (own.rays_all(from, dir), shared.rays_all(from, dir));
            // A ray along a triangle's very rim may pass it on one side in one space and on the other in the other.
            if a.len() != b.len() {
                rims += 1;
                continue;
            }
            for (p, q) in a.iter().zip(&b) {
                assert_eq!((p.object, p.part, p.owner), (q.object, q.part, q.owner));
                assert!((p.distance - q.distance).abs() < 1e-4, "{} {}", p.distance, q.distance);
            }
            let (p, q) = (own.ray(from, dir, 100.0), shared.ray(from, dir, 100.0));
            assert_eq!(p.map(|h| h.object), q.map(|h| h.object), "ray {k}");
            struck += usize::from(p.is_some());
        }
        assert!(struck > 100 && rims <= 3, "{struck} {rims}");
    }
}
