//! Rays through a scene that changes. A [`Bvh`](super::Bvh) looks at every triangle before the first ray; a [`Field`] has
//! the boxes of the meshes and makes the tree of a mesh when the first ray comes near it. [`Trees`] keeps those trees, so
//! after an edit only what changed is looked at again. The hits are those a `Bvh` of the scene gives.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use cadcraft_geom::Vec3;

use super::{LEAF_SIZE, Mark, Node, PickHit, Tree, box_hit, comp, nearest};
use crate::copies::{Copies, Place, off_by};
use crate::incremental::object_kind_of;
use crate::probe::pick_part;
use crate::{Held, Scene3d};

/// A list of corners and one of triangles, and the tree over them once a ray came near.
#[derive(Debug)]
struct Lazy {
    positions: Held<[f32; 3]>,
    indices: Held<u32>,
    tree: OnceLock<Tree>,
}

/// The trees of the meshes of the last [`Field`].
#[derive(Debug, Default)]
pub struct Trees(HashMap<[usize; 2], Arc<Lazy>>);

/// A mesh of the scene: its tree, and where that stands.
#[derive(Debug)]
struct Stand {
    tree: Arc<Lazy>,
    /// The map from the scene to the tree's space; `None` when that is the scene's.
    back: Option<Place>,
    mesh: u32,
    bounds: Node,
}

/// The meshes of a scene for rays.
#[derive(Debug, Default)]
pub struct Field {
    /// In the order of the leaves of `nodes`.
    stands: Vec<Stand>,
    nodes: Vec<Node>,
    meshes: Vec<Mark>,
}

impl Trees {
    /// The field of `scene`, whose `copies` share a tree as they do in a [`Bvh`](super::Bvh).
    pub fn over(&mut self, scene: &Scene3d, copies: &Copies) -> Field {
        let before = std::mem::take(&mut self.0);
        let mut tree = |positions: &Held<[f32; 3]>, indices: &Held<u32>| {
            let key = [positions.address(), indices.address()];
            let new = || Arc::new(Lazy { positions: positions.clone(), indices: indices.clone(), tree: OnceLock::new() });
            self.0.entry(key).or_insert_with(|| before.get(&key).cloned().unwrap_or_else(new)).clone()
        };
        let mut stands = Vec::with_capacity(scene.meshes.len());
        for (i, m) in scene.meshes.iter().enumerate().filter(|(_, m)| !m.positions.is_empty() && !m.indices.is_empty()) {
            let Ok(mesh) = u32::try_from(i) else { break };
            let shared = copies.of_mesh(i).and_then(|(copy, part)| {
                let copy = copies.copies.get(copy)?;
                Some((copies.sources.get(copy.source)?.parts.get(part)?, copy.place.inverse()?))
            });
            let (tree, back) = match shared {
                Some((shape, back)) => (tree(&shape.positions, &shape.indices), Some(back)),
                None => (tree(&m.positions, &m.indices), None),
            };
            let [min, max] = m.positions.reach().map(|p| p.map(f64::from));
            let pad = off_by(min.iter().chain(&max).fold(0.0, |most, v| v.abs().max(most)));
            let bounds = Node { min: min.map(|v| v - pad), max: max.map(|v| v + pad), start: 0, count: 0, left: 0, right: 0 };
            stands.push(Stand { tree, back, mesh, bounds });
        }
        let mut nodes = Vec::new();
        split(&mut stands, 0, &mut nodes);
        Field { stands, nodes, meshes: scene.meshes.iter().map(|m| (pick_part(m), m.object, object_kind_of(m))).collect() }
    }
}

/// Order `stands`, which start at `first` in the whole list, into the leaves of a tree and add its nodes to `nodes`.
fn split(stands: &mut [Stand], first: usize, nodes: &mut Vec<Node>) -> Option<u32> {
    let id = u32::try_from(nodes.len()).ok()?;
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let (mut from, mut to) = (min, max);
    let middle = |s: &Stand, k: usize| s.bounds.min[k] + s.bounds.max[k];
    for s in stands.iter() {
        for k in 0..3 {
            (min[k], max[k]) = (min[k].min(s.bounds.min[k]), max[k].max(s.bounds.max[k]));
            (from[k], to[k]) = (from[k].min(middle(s, k)), to[k].max(middle(s, k)));
        }
    }
    let count = stands.len();
    nodes.push(Node { min, max, start: u32::try_from(first).ok()?, count: u32::try_from(count).ok()?, left: 0, right: 0 });
    let axis = (0..3).max_by(|a, b| (to[*a] - from[*a]).total_cmp(&(to[*b] - from[*b])))?;
    if count <= LEAF_SIZE || !(to[axis] - from[axis] > 0.0) {
        return Some(id);
    }
    stands.sort_by(|a, b| middle(a, axis).total_cmp(&middle(b, axis)));
    let (a, b) = stands.split_at_mut(count / 2);
    let left = split(a, first, nodes)?;
    let right = split(b, first + count / 2, nodes)?;
    let node = nodes.get_mut(id as usize)?;
    (node.count, node.left, node.right) = (0, left, right);
    Some(id)
}

/// The nearest triangle a ray strikes, with the mesh it belongs to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldHit {
    /// Index into `Scene3d::meshes`.
    pub mesh: usize,
    /// Triangle number within the mesh (every three indices).
    pub tri: usize,
    /// Distance along the (normalised) ray.
    pub distance: f64,
    /// World-space hit point.
    pub point: Vec3,
}

impl Field {
    /// Nearest hit of the ray `origin + t * dir` with `0 < t <= max_t`, as [`Bvh::ray`](super::Bvh::ray) gives it.
    pub fn ray(&self, origin: Vec3, dir: Vec3, max_t: f64) -> Option<PickHit> {
        nearest(&self.meshes, origin, dir, max_t, |d, strike| self.strikes(origin, d, max_t, strike))
    }

    /// The nearest triangle of the ray `origin + t * dir` with `0 < t <= max_t`, with its mesh and
    /// triangle number, so a caller can read the mesh's material and the triangle's normal.
    pub fn ray_hit(&self, origin: Vec3, dir: Vec3, max_t: f64) -> Option<FieldHit> {
        if !origin.is_finite() || !dir.is_finite() || !max_t.is_finite() || max_t <= 0.0 {
            return None;
        }
        let len = dir.len();
        if !(len > 0.0) || !len.is_finite() {
            return None;
        }
        let d = dir * (1.0 / len);
        let mut best: Option<(f64, u32, u32)> = None; // (distance, mesh, triangle)
        self.strikes(origin, d, max_t, &mut |t, mesh, tri| {
            let better = match best {
                None => t <= max_t,
                Some((bt, bm, btri)) => t < bt || (t == bt && (mesh, tri) < (bm, btri)),
            };
            if better {
                best = Some((t, mesh, tri));
            }
            best.map_or(max_t, |(bt, _, _)| bt)
        });
        let (t, mesh, tri) = best?;
        Some(FieldHit { mesh: usize::try_from(mesh).ok()?, tri: usize::try_from(tri).ok()?, distance: t, point: origin + d * t })
    }

    /// The corners of the meshes no ray came near yet.
    pub fn corners_ahead(&self) -> usize {
        let ahead: HashMap<_, _> =
            self.stands.iter().filter(|s| s.tree.tree.get().is_none()).map(|s| (Arc::as_ptr(&s.tree), s.tree.positions.len())).collect();
        ahead.values().sum()
    }

    /// How many meshes there are.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.stands.len()
    }

    /// Make the trees of the meshes from number `first` on now, those of about `corners` corners. The number of the next one.
    pub fn grow(&self, first: usize, corners: usize) -> usize {
        let mut done = 0;
        for (i, s) in self.stands.iter().enumerate().skip(first) {
            if done >= corners {
                return i;
            }
            if s.tree.tree.get().is_none() {
                s.tree.tree.get_or_init(|| s.tree.grown());
                done += s.tree.positions.len();
            }
        }
        self.stands.len()
    }

    fn strikes(&self, o: Vec3, d: Vec3, limit: f64, strike: &mut dyn FnMut(f64, u32, u32) -> f64) {
        // Of two things at one distance it matters which is hit: a box is not passed over for the last bits of a number.
        let a_little_further = |limit: f64| if limit < f64::MAX / 2.0 { limit * (1.0 + 1e-12) } else { limit };
        let mut limit = a_little_further(limit);
        let mut stack: Vec<u32> = if self.stands.is_empty() { Vec::new() } else { vec![0] };
        while let Some(node) = stack.pop().and_then(|n| self.nodes.get(n as usize)) {
            if !box_hit(node, o, d, limit) {
                continue;
            }
            if node.count == 0 {
                // The nearer side first: what it strikes can rule the other one out.
                let near =
                    |n: u32| self.nodes.get(n as usize).map_or(0.0, |n| (0..3).map(|k| (n.min[k] + n.max[k] - 2.0 * comp(o, k)) * comp(d, k)).sum());
                let nearer: f64 = near(node.left);
                stack.extend(if nearer <= near(node.right) { [node.right, node.left] } else { [node.left, node.right] });
                continue;
            }
            for s in self.stands.iter().skip(node.start as usize).take(node.count as usize) {
                if box_hit(&s.bounds, o, d, limit) {
                    limit = a_little_further(s.strikes(o, d, limit, strike)).min(limit);
                }
            }
        }
    }
}

impl Lazy {
    fn grown(&self) -> Tree {
        Tree::over(std::iter::once((0, &self.positions[..], &self.indices[..])))
    }
}

impl Stand {
    fn strikes(&self, o: Vec3, d: Vec3, limit: f64, strike: &mut dyn FnMut(f64, u32, u32) -> f64) -> f64 {
        let tree = self.tree.tree.get_or_init(|| self.tree.grown());
        let mut own = |t: f64, _: u32, tri: u32| strike(t, self.mesh, tri);
        let Some(back) = &self.back else { return tree.strikes(o, d, limit, &mut own) };
        // The direction keeps the length the map gives it, so a distance is the scene's.
        let (p, v) = (back.point([o.x, o.y, o.z]), back.vector([d.x, d.y, d.z]));
        tree.strikes(Vec3::new(p[0], p[1], p[2]), Vec3::new(v[0], v[1], v[2]), limit, &mut own)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Mesh;
    use crate::pick::Bvh;
    use cadcraft_doc::arch::{Furnishing, SymbolMesh, SymbolPart};
    use cadcraft_doc::{ArchId, ArchModel};

    struct Dice(u64);

    impl Dice {
        fn at(&mut self, size: f64) -> f64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 20) as f64 / (1u64 << 44) as f64 - 0.5) * size
        }
    }

    fn garden(dice: &mut Dice) -> Scene3d {
        let mut m = ArchModel::default();
        let corner = |dice: &mut Dice| [0, 1, 2].map(|_| dice.at(2.0) as f32);
        let positions: Vec<[f32; 3]> = (0..60).map(|_| corner(dice)).collect();
        let part = SymbolPart { normals: vec![[0.0, 0.0, 1.0]; 60], indices: (0..60).collect(), positions, ..Default::default() };
        m.symbols.insert("s".into(), SymbolMesh::new("s".into(), vec![part.clone(), part], Vec::new()));
        for i in 0..12 {
            let at = [dice.at(20.0), dice.at(20.0)];
            let f = Furnishing {
                symbol: "s".into(),
                at,
                rotation: 31.0 * f64::from(i),
                size: [1.0, 1.5, 2.0],
                mirrored: i % 3 == 0,
                ..Default::default()
            };
            m.push_furnishing(f);
        }
        let mut scene = Scene3d::build(&m);
        // Walls that lie in one another: which of them is hit is a matter of the order.
        for (i, material) in [(1, "wall"), (2, "wall"), (3, "terrain")] {
            let mut wall = Mesh::new(material, ArchId(i));
            wall.positions = vec![[-9.0, 1.0, 0.0], [9.0, 1.0, 0.0], [9.0, 1.0, 3.0], [-9.0, 1.0, 3.0]].into();
            wall.indices = vec![0, 1, 2, 0, 2, 3].into();
            scene.meshes.push(wall);
        }
        scene
    }

    #[test]
    fn a_field_hits_what_a_tree_over_everything_hits() {
        let mut dice = Dice(5);
        for round in 0..4 {
            let scene = garden(&mut dice);
            let worth = if round % 2 == 0 { 1 } else { usize::MAX };
            let bvh = Bvh::sharing(&scene, worth);
            let field = Trees::default().over(&scene, &Copies::of(&scene, worth));
            if round > 1 {
                field.grow(0, usize::MAX);
            }
            let mut hits = 0;
            for _ in 0..400 {
                let (o, to) = ([0, 1, 2].map(|_| dice.at(30.0)), [18.0, 18.0, 2.0].map(|size| dice.at(size)));
                let (o, d) = (Vec3::new(o[0], o[1], o[2]), Vec3::new(to[0] - o[0], to[1] - o[1], to[2] + 1.0 - o[2]));
                let want = bvh.ray(o, d, 1e9);
                hits += usize::from(want.is_some());
                assert_eq!(field.ray(o, d, 1e9), want);
                assert_eq!(field.ray(o, d, 5.0), bvh.ray(o, d, 5.0));
            }
            assert!(hits > 100, "{hits}");
        }
        let empty = Trees::default().over(&Scene3d::default(), &Copies::default());
        assert!(empty.ray(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 1e9).is_none());
        assert!(empty.ray_hit(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 1e9).is_none());
    }

    #[test]
    fn ray_hit_names_the_mesh_and_triangle_of_the_nearest_hit() {
        let mut dice = Dice(3);
        let scene = garden(&mut dice);
        let field = Trees::default().over(&scene, &Copies::default());
        let mut hits = 0;
        for _ in 0..200 {
            let origin = Vec3::new(dice.at(20.0), dice.at(20.0), dice.at(4.0));
            let dir = Vec3::new(dice.at(30.0), dice.at(30.0), dice.at(4.0) + 1.0);
            let Some(hit) = field.ray(origin, dir, 1e9) else { continue };
            let got = field.ray_hit(origin, dir, 1e9).unwrap();
            hits += 1;
            assert_eq!((got.distance, got.point), (hit.distance, hit.point), "same nearest hit");
            let mesh = &scene.meshes[got.mesh];
            assert!(got.tri * 3 + 3 <= mesh.indices.len(), "triangle number inside the mesh");
            assert!(mesh.indices[got.tri * 3..got.tri * 3 + 3].iter().all(|&i| (i as usize) < mesh.positions.len()));
            assert_eq!(hit.object, mesh.object);
        }
        assert!(hits > 20, "the sweep struck something: {hits}");
    }

    #[test]
    fn trees_are_kept_for_the_meshes_that_stay() {
        let mut dice = Dice(9);
        let mut scene = garden(&mut dice);
        let mut trees = Trees::default();
        trees.over(&scene, &Copies::default()).grow(0, usize::MAX);
        scene.meshes.remove(3);
        scene.meshes[0].positions[0][0] += 1.0;
        let field = trees.over(&scene, &Copies::default());
        let grown = field.stands.iter().filter(|s| s.tree.tree.get().is_some()).count();
        assert_eq!(grown, scene.meshes.len() - 1, "all but the one that changed");
        assert_eq!(trees.0.len(), scene.meshes.len(), "and none for what is gone");
    }
}
