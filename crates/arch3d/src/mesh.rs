//! 3D mesh primitives: vertex data, triangulation, manifold checks, and prism building.
//!
//! This module is intentionally free of any `render` dependency; the ear-clipping
//! triangulator here is self-contained and used by the arch3d builder.

use std::collections::HashMap;

use cadcraft_doc::ArchId;
use cadcraft_geom::Vec2;

use crate::held::Held;

/// Axis-aligned bounding box in 3D world space.
///
/// Build it with [`Bounds3::new`], [`Bounds3::empty`] or `..Default::default()`, not an
/// exhaustive literal (see "Shared structs" in `docs/arch3d/DESIGN.md`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bounds3 {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Bounds3 {
    /// A box with the given corners (used as given; not reordered or validated).
    pub const fn new(min: [f64; 3], max: [f64; 3]) -> Self {
        Bounds3 { min, max }
    }

    /// A zero-sized box centred on the origin.
    pub const fn empty() -> Self {
        Bounds3 { min: [0.0; 3], max: [0.0; 3] }
    }

    /// The box around both.
    pub fn with(mut self, other: &Bounds3) -> Self {
        self.extend(other);
        self
    }

    /// Grow `self` to include `other`.
    pub fn extend(&mut self, other: &Bounds3) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(other.min[i]);
            self.max[i] = self.max[i].max(other.max[i]);
        }
    }
}

/// A triangulated 3D mesh with per-vertex attributes.
///
/// Start from [`Mesh::new`] (material and owning object are the required fields) and set the
/// vertex data with `Mesh { positions, indices, ..Mesh::new(material, object) }`. A copy of a mesh shares its lists.
#[derive(Debug, Clone)]
pub struct Mesh {
    /// World-space vertex positions (x, y, z).
    pub positions: Held<[f32; 3]>,
    /// Per-vertex unit normals.
    pub normals: Held<[f32; 3]>,
    /// Per-vertex texture coordinates (world-box UV: u = x, v = z).
    pub uvs: Held<[f32; 2]>,
    /// Triangle vertex indices (groups of three).
    pub indices: Held<u32>,
    /// Material name.
    pub material: String,
    /// The arch object this mesh belongs to.
    pub object: ArchId,
    /// The level elevation this mesh belongs to; `f64::NAN` if unknown.
    pub level_elevation: f64,
    /// What a placed symbol's mesh was made from, for [`crate::copies::Copies`].
    pub copy_of: Option<crate::copies::CopyOf>,
}

/// Two meshes of an unknown level are on the same one, and what a mesh was made from is no part of it.
impl PartialEq for Mesh {
    fn eq(&self, o: &Mesh) -> bool {
        (&self.material, self.object, &self.indices) == (&o.material, o.object, &o.indices)
            && (&self.positions, &self.normals, &self.uvs) == (&o.positions, &o.normals, &o.uvs)
            && (self.level_elevation == o.level_elevation || (self.level_elevation.is_nan() && o.level_elevation.is_nan()))
    }
}

impl Mesh {
    /// Create an empty mesh.
    pub fn new(material: &str, object: ArchId) -> Self {
        Mesh {
            positions: Held::new(),
            normals: Held::new(),
            uvs: Held::new(),
            indices: Held::new(),
            material: material.to_string(),
            object,
            level_elevation: f64::NAN,
            copy_of: None,
        }
    }

    /// Add the vertices and triangles of `other`.
    pub(crate) fn append(&mut self, other: &Mesh) {
        let first = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.uvs.extend_from_slice(&other.uvs);
        self.indices.extend(other.indices.iter().map(|i| i + first));
    }

    /// Find out now what is asked of a mesh again and again, and stays with its lists.
    pub fn look_over(&self) {
        self.bounds();
        crate::mesh_is_finite(self);
        self.print();
    }

    /// A number made of the corners and triangles: meshes of one shape at one place have the same.
    pub fn print(&self) -> u64 {
        self.positions.print().rotate_left(17) ^ self.indices.print()
    }

    /// Number of triangles in this mesh.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Axis-aligned bounds of the mesh vertices.
    pub fn bounds(&self) -> Bounds3 {
        if self.positions.is_empty() {
            return Bounds3::empty();
        }
        let [lo, hi] = self.positions.reach();
        let (min, max) = (lo.map(|v| f64::from(v).min(f64::MAX)), hi.map(|v| f64::from(v).max(f64::MIN)));
        Bounds3 { min, max }
    }

    /// Check if the mesh is a valid closed 2-manifold.
    ///
    /// Vertices are welded by *position* (not index): two vertices count as the
    /// same point when their quantised coordinates agree, so caps and side faces
    /// that coincide in space are still matched. Every directed edge (position
    /// → position) must appear the same number of times as its reverse, which
    /// means each undirected edge is shared by exactly two triangles.
    ///
    /// A *degenerate* triangle (two vertices at the same quantised position)
    /// is allowed — it carries no area and no non-zero edge — so it is simply
    /// skipped in the edge count rather than failing the check.
    pub fn is_manifold(&self) -> bool {
        if self.indices.len() % 3 != 0 {
            return false;
        }
        // Quantise each vertex position into a hashable key so coincident
        // vertices (shared corners emitted by caps and by side faces) weld
        // into a single point.
        let n = self.positions.len();
        let mut pos_key: Vec<(i64, i64, i64)> = Vec::with_capacity(n);
        for p in &self.positions {
            if !p.iter().all(|v| v.is_finite()) {
                return false;
            }
            pos_key.push(((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64, (p[2] * 1e6).round() as i64));
        }
        let mut edge_count: HashMap<((i64, i64, i64), (i64, i64, i64)), u32> = HashMap::new();
        for tri in self.indices.chunks(3) {
            if tri.len() != 3 {
                return false;
            }
            let (a, b, c) = (tri[0], tri[1], tri[2]);
            if a >= n as u32 || b >= n as u32 || c >= n as u32 {
                return false;
            }
            let (ka, kb, kc) = (pos_key[a as usize], pos_key[b as usize], pos_key[c as usize]);
            // Skip triangles that are fully degenerate at the quantised
            // level; they contribute no area and no non-zero edge, and a
            // single zero-length side quad (the bridge seam) must not fail
            // an otherwise-closed manifold.
            if (ka == kb && kb == kc && kc == ka)
                || (ka == kb && kb == kc)
                || (ka == kb && kc == ka)
                || (kb == kc && kc == ka)
                || (ka == kc && kc == kb)
                || (kb == kc && ka == kb)
            {
                continue;
            }
            for edge in [(ka, kb), (kb, kc), (kc, ka)] {
                if edge.0 == edge.1 {
                    continue;
                }
                *edge_count.entry(edge).or_insert(0) += 1;
            }
        }
        for (&e, &count) in edge_count.iter() {
            match edge_count.get(&(e.1, e.0)) {
                Some(&r) if r != count => return false,
                Some(_) => {}
                None => return false,
            }
        }
        true
    }

    /// Append a closed prism (ring extruded from z0 to z1) to this mesh.
    ///
    /// The ring must be a polygon of at least 3 finite vertices with non-zero
    /// area, and `z0`/`z1` must be finite. A clockwise ring is automatically
    /// flipped to counter-clockwise so that normals point outward. Both end
    /// caps and all four side faces per edge are included. Side faces share
    /// vertices with the caps, so the resulting mesh is a closed 2-manifold.
    ///
    /// World-box UVs: u = x (world), v = z (world).
    pub fn push_prism(&mut self, ring: &[Vec2], z0: f64, z1: f64) {
        if !z0.is_finite() || !z1.is_finite() {
            return;
        }
        let n = ring.len() as u32;
        if n < 3 {
            return;
        }
        for p in ring {
            if !p.is_finite() {
                return;
            }
        }
        let area = polygon_area(ring);
        if area.abs() < 1e-12 {
            return;
        }
        // Ensure CCW ordering so outward normals are correct.
        let ring: Vec<Vec2> = if area < 0.0 { ring.iter().rev().cloned().collect() } else { ring.to_vec() };
        let m = ring.len() as u32;

        let z0f = z0 as f32;
        let z1f = z1 as f32;
        let b_base = self.positions.len() as u32;

        // Bottom cap vertices (outward normal: -Z).
        for &p in &ring {
            self.positions.push([p.x as f32, p.y as f32, z0f]);
            self.uvs.push([p.x as f32, z0f]);
            self.normals.push([0.0, 0.0, -1.0]);
        }
        // Top cap vertices (outward normal: +Z).
        for &p in &ring {
            self.positions.push([p.x as f32, p.y as f32, z1f]);
            self.uvs.push([p.x as f32, z1f]);
            self.normals.push([0.0, 0.0, 1.0]);
        }

        // Triangulate the ring once; both caps share the same triangulation.
        let tris = triangulate(&ring);
        // Bottom cap triangles: CW winding from above (reversed from the
        // CCW triangulation), giving outward -Z normals.
        for tri in &tris {
            self.indices.extend([(b_base + tri[0]) as u32, (b_base + tri[2]) as u32, (b_base + tri[1]) as u32]);
        }

        // Top cap triangles: CCW winding from above, giving +Z normals.
        for tri in &tris {
            self.indices.extend([(b_base + m + tri[0]) as u32, (b_base + m + tri[1]) as u32, (b_base + m + tri[2]) as u32]);
        }

        // Side faces: each ring edge gets four dedicated vertices (the edge at
        // z0 and z1) so the vertical faces carry their own horizontal outward
        // normal from `outward_normal`. The two triangles are wound so their
        // geometric normal points outward (away from the prism centre); the
        // caps keep their own vertices, so no indices are shared with them.
        let mut side_base: u32 = b_base + (m + m) as u32;
        for i in 0..m {
            let j = (i + 1) % m;
            let a = ring[i as usize];
            let b = ring[j as usize];
            let normal = outward_normal(&a, &b);
            let s0 = side_base;
            let s1 = side_base + 1;
            let s2 = side_base + 2;
            let s3 = side_base + 3;
            self.positions.push([a.x as f32, a.y as f32, z0f]);
            self.uvs.push([a.x as f32, z0f]);
            self.normals.push(normal);
            self.positions.push([b.x as f32, b.y as f32, z0f]);
            self.uvs.push([b.x as f32, z0f]);
            self.normals.push(normal);
            self.positions.push([b.x as f32, b.y as f32, z1f]);
            self.uvs.push([b.x as f32, z1f]);
            self.normals.push(normal);
            self.positions.push([a.x as f32, a.y as f32, z1f]);
            self.uvs.push([a.x as f32, z1f]);
            self.normals.push(normal);
            // Triangle: a@z0, b@z0, b@z1
            self.indices.extend([s0, s1, s2]);
            // Triangle: a@z0, b@z1, a@z1
            self.indices.extend([s0, s2, s3]);
            side_base += 4;
        }
    }

    /// Extrude `outer` (with `holes` cut out) into a closed 2-manifold prism.
    ///
    /// The outer ring and each hole ring are validated and normalised; holes
    /// are bridged one at a time into a single running ring, then the merged
    /// ring is extruded exactly like [`Mesh::push_prism`]. The two bridge
    /// edges that join each hole to the outer ring are skipped in the side
    /// loop (detected as repeated undirected edges) so the resulting mesh stays
    /// a closed 2-manifold. If a hole cannot be bridged it is dropped.
    pub fn push_prism_with_holes(&mut self, outer: &[Vec2], holes: &[Vec<Vec2>], z0: f64, z1: f64) {
        if !z0.is_finite() || !z1.is_finite() {
            return;
        }
        // Filter holes: >=3 finite vertices and non-degenerate area, normalised to CW.
        let filtered_holes: Vec<Vec<Vec2>> = holes
            .iter()
            .filter_map(|h| {
                if h.len() < 3 {
                    return None;
                }
                if !h.iter().all(|p| p.is_finite()) {
                    return None;
                }
                let a = polygon_area(h);
                if a.abs() < 1e-12 {
                    return None;
                }
                Some(if a > 0.0 { h.iter().rev().cloned().collect() } else { h.to_vec() })
            })
            .collect();

        // Empty-hole path is byte-identical to push_prism (including its no-ops).
        if filtered_holes.is_empty() {
            self.push_prism(outer, z0, z1);
            return;
        }

        // Validate and normalise the outer ring to CCW.
        if outer.len() < 3 {
            return;
        }
        if !outer.iter().all(|p| p.is_finite()) {
            return;
        }
        let outer_area = polygon_area(outer);
        if outer_area.abs() < 1e-12 {
            return;
        }
        let ring_ccw = if outer_area < 0.0 { outer.iter().rev().cloned().collect::<Vec<Vec2>>() } else { outer.to_vec() };

        let Some((ring, tris)) = triangulate_with_holes(&ring_ccw, &filtered_holes) else {
            // No hole could be bridged: the result is push_prism's.
            self.push_prism(outer, z0, z1);
            return;
        };
        if tris.is_empty() {
            return;
        }
        let m = ring.len() as u32;
        let z0f = z0 as f32;
        let z1f = z1 as f32;
        let b_base = self.positions.len() as u32;

        // Bottom cap vertices (outward normal: -Z).
        for &p in &ring {
            self.positions.push([p.x as f32, p.y as f32, z0f]);
            self.uvs.push([p.x as f32, z0f]);
            self.normals.push([0.0, 0.0, -1.0]);
        }
        // Top cap vertices (outward normal: +Z).
        for &p in &ring {
            self.positions.push([p.x as f32, p.y as f32, z1f]);
            self.uvs.push([p.x as f32, z1f]);
            self.normals.push([0.0, 0.0, 1.0]);
        }

        // Bottom cap triangles: reversed winding gives outward -Z normals.
        for tri in &tris {
            self.indices.extend([(b_base + tri[0]) as u32, (b_base + tri[2]) as u32, (b_base + tri[1]) as u32]);
        }
        // Top cap triangles: forward winding gives +Z normals.
        for tri in &tris {
            self.indices.extend([(b_base + m + tri[0]) as u32, (b_base + m + tri[1]) as u32, (b_base + m + tri[2]) as u32]);
        }

        // Bridge edges (the two seams that stitch a hole to the outer ring) connect
        // the same two positions, so the position-pair (min(pos, pos), max(pos, pos))
        // repeats. Any repeated position-pair is a bridge and its side face is
        // skipped so the merged ring stays a closed 2-manifold.
        // Quantised position keys for the merged ring: the two seam vertices
        // repeat in space, while every other ring edge is a unique position-pair.
        let pos_key: Vec<(i64, i64, i64)> = (0..m as usize)
            .map(|i| {
                let p = &ring[i];
                ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64, 0)
            })
            .collect();
        let mut edge_count: HashMap<((i64, i64, i64), (i64, i64, i64)), u32> = HashMap::new();
        for i in 0..m {
            let j = (i + 1) % m;
            let pa = pos_key[i as usize];
            let pb = pos_key[j as usize];
            if pa == pb {
                continue;
            }
            let key = if pa <= pb { (pa, pb) } else { (pb, pa) };
            *edge_count.entry(key).or_insert(0) += 1;
        }
        let mut is_bridge = vec![false; m as usize];
        for i in 0..m {
            let j = (i + 1) % m;
            let pa = pos_key[i as usize];
            let pb = pos_key[j as usize];
            if pa == pb {
                is_bridge[i as usize] = true;
                continue;
            }
            let key = if pa <= pb { (pa, pb) } else { (pb, pa) };
            if let Some(&count) = edge_count.get(&key) {
                if count >= 2 {
                    is_bridge[i as usize] = true;
                }
            }
        }

        // Side faces, skipping bridge edges. Each side quad gets four dedicated
        // vertices with the horizontal outward normal, so the mesh stays a
        // closed 2-manifold while vertical faces light correctly.
        let mut side_base: u32 = b_base + (m + m) as u32;
        for i in 0..m {
            if is_bridge[i as usize] {
                continue;
            }
            let j = (i + 1) % m;
            let a = ring[i as usize];
            let b = ring[j as usize];
            if same_position(&a, &b) {
                continue;
            }
            let normal = outward_normal(&a, &b);
            let s0 = side_base;
            let s1 = side_base + 1;
            let s2 = side_base + 2;
            let s3 = side_base + 3;
            self.positions.push([a.x as f32, a.y as f32, z0f]);
            self.uvs.push([a.x as f32, z0f]);
            self.normals.push(normal);
            self.positions.push([b.x as f32, b.y as f32, z0f]);
            self.uvs.push([b.x as f32, z0f]);
            self.normals.push(normal);
            self.positions.push([b.x as f32, b.y as f32, z1f]);
            self.uvs.push([b.x as f32, z1f]);
            self.normals.push(normal);
            self.positions.push([a.x as f32, a.y as f32, z1f]);
            self.uvs.push([a.x as f32, z1f]);
            self.normals.push(normal);
            // Triangle: a@z0, b@z0, b@z1
            self.indices.extend([s0, s1, s2]);
            // Triangle: a@z0, b@z1, a@z1
            self.indices.extend([s0, s2, s3]);
            side_base += 4;
        }
    }
}

impl Default for Mesh {
    fn default() -> Self {
        Self::new("", ArchId(0))
    }
}

/// Find the `(ring_index, hole_index)` pair that bridges `hole` into `ring`.
///
/// Returns `None` if no valid pair exists. A valid pair's open segment
/// `ring[p]..hole[q]` must cross no ring edge (except the edges incident to `p`)
/// or hole edge (except those incident to `q`), its midpoint must lie
/// inside `ring` (even-odd test), and it must leave `ring[p]` into the ring's
/// interior angle at that vertex (a vertex an earlier bridge doubled has two).
pub(crate) fn find_bridge_pair(ring: &[Vec2], hole: &[Vec2]) -> Option<(u32, u32)> {
    let m = ring.len() as u32;
    let h = hole.len() as u32;
    if m < 3 || h < 3 {
        return None;
    }
    let mut best: (f64, u32, u32) = (f64::INFINITY, 0, 0);
    for p in 0..m {
        for q in 0..h {
            let pr = ring[p as usize];
            let hq = hole[q as usize];
            let dist = (pr.x - hq.x).powi(2) + (pr.y - hq.y).powi(2);
            if dist > best.0 {
                continue;
            }
            // The bridge segment must not cross any ring edge except the two
            // edges incident to p, and no hole edge except the two incident to q.
            let ring_ok = (0..m).all(|i| {
                let a = i;
                let b = (i + 1) % m;
                if a == p && b == (p + 1) % m {
                    return true;
                }
                if b == p && a == (p + m - 1) % m {
                    return true;
                }
                !segs_properly_intersect(ring[a as usize], ring[b as usize], pr, hq)
            });
            if !ring_ok {
                continue;
            }
            let hole_ok = (0..h).all(|i| {
                let a = i;
                let b = (i + 1) % h;
                if a == q && b == (q + 1) % h {
                    return true;
                }
                if b == q && a == (q + h - 1) % h {
                    return true;
                }
                !segs_properly_intersect(hole[a as usize], hole[b as usize], pr, hq)
            });
            if !hole_ok {
                continue;
            }
            let mid = Vec2::new((pr.x + hq.x) / 2.0, (pr.y + hq.y) / 2.0);
            if dist > 1e-18 && !point_in_ring_even_odd(mid, ring) {
                continue;
            }
            // An earlier bridge leaves two ring vertices at the same position, one on each side
            // of its seam. The bridge must leave through the corner of THIS one: from the other
            // it would cross the seam and fold the merged ring over itself.
            if dist > 1e-18 && !leaves_into_corner(ring[((p + m - 1) % m) as usize], pr, ring[((p + 1) % m) as usize], hq) {
                continue;
            }
            if dist < best.0 {
                best = (dist, p, q);
            }
        }
    }
    if best.0.is_finite() { Some((best.1, best.2)) } else { None }
}

/// Whether the segment from `p` to `q` leaves the counter-clockwise ring's vertex `p` (between
/// `prev` and `next`) into the ring's interior angle there, strictly: not along either edge.
fn leaves_into_corner(prev: Vec2, p: Vec2, next: Vec2, q: Vec2) -> bool {
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    let (into, out, dir) = (p - prev, next - p, q - p);
    let (left_of_in, left_of_out) = (cross(into, dir) > 0.0, cross(out, dir) > 0.0);
    // A convex corner's interior is left of both edges; a reflex (or straight) one's is left of either.
    if cross(into, out) > 0.0 { left_of_in && left_of_out } else { left_of_in || left_of_out }
}

/// Splice `hole` into `ring` at the bridging pair `(p, q)`:
///
/// `merged = ring[0..=p] ++ hole[q..] ++ hole[0..=q] ++ ring[p..]`
///
/// `ring[p]` and `hole[q]` each appear twice in the result, which creates the
/// two bridge edges that `push_prism_with_holes` skips in the side loop.
pub(crate) fn merge_ring(ring: Vec<Vec2>, p: u32, hole: &[Vec2], q: u32) -> Vec<Vec2> {
    let mut merged = Vec::with_capacity(ring.len() + hole.len() + 2);
    merged.extend(&ring[..=p as usize]);
    merged.extend(&hole[q as usize..]);
    merged.extend(&hole[..=q as usize]);
    merged.extend(&ring[p as usize..]);
    merged
}

/// Outward unit horizontal normal for the edge from `a` to `b` on a CCW polygon.
fn outward_normal(a: &Vec2, b: &Vec2) -> [f32; 3] {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    // For a CCW polygon, the outward normal of edge a→b is (dy, -dx).
    let nx = dy as f32;
    let ny = -(dx as f32);
    let len = (nx * nx + ny * ny).sqrt();
    if len < 1e-15 { [0.0, 0.0, 0.0] } else { [nx / len, ny / len, 0.0] }
}

/// Fold away consecutive vertices that share the same position.
///
/// Bridging a hole that shares an edge/vertex with the outer boundary repeats
/// the seam vertex in a row, which would otherwise produce a zero-length bridge
/// quad. Removing consecutive duplicates leaves the polygon's area and winding
/// unchanged.
fn collapse_consecutive_duplicates(ring: &[Vec2]) -> Vec<Vec2> {
    if ring.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<Vec2> = Vec::with_capacity(ring.len());
    for p in ring {
        if out.last() == Some(p) {
            continue;
        }
        out.push(p.clone());
    }
    out
}

/// True when the two ring positions `a` and `b` quantise to the same lattice
/// point (the same key `is_manifold` uses), i.e. the edge between them has no
/// extent.
fn same_position(a: &Vec2, b: &Vec2) -> bool {
    let ka = ((a.x * 1e6).round() as i64, (a.y * 1e6).round() as i64);
    let kb = ((b.x * 1e6).round() as i64, (b.y * 1e6).round() as i64);
    ka == kb
}

/// Signed area of a polygon (shoelace formula).
///
/// Positive for CCW, negative for CW.
fn polygon_area(ring: &[Vec2]) -> f64 {
    let n = ring.len();
    if n < 3 {
        return 0.0;
    }
    let mut area = 0.0;
    for i in 0..n {
        let j = (i + 1) % n;
        area += ring[i].x * ring[j].y - ring[i].y * ring[j].x;
    }
    area / 2.0
}

/// True if open segments a-b and c-d properly cross (not merely touch).
fn segs_properly_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    if !a.is_finite() || !b.is_finite() || !c.is_finite() || !d.is_finite() {
        return false;
    }
    let eps = 1e-12;
    let d1 = (b - a).cross(c - a);
    let d2 = (b - a).cross(d - a);
    let d3 = (d - c).cross(a - c);
    let d4 = (d - c).cross(b - c);
    (d1 > eps && d2 < -eps || d1 < -eps && d2 > eps) && (d3 > eps && d4 < -eps || d3 < -eps && d4 > eps)
}

/// Even-odd (ray cast, +x ray) inside test for polygon `ring`.
fn point_in_ring_even_odd(p: Vec2, ring: &[Vec2]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    for i in 0..n {
        let xi = ring[i].x;
        let yi = ring[i].y;
        let xj = ring[(i + 1) % n].x;
        let yj = ring[(i + 1) % n].y;
        if (yi > p.y) != (yj > p.y) {
            let xint = xi + (p.y - yi) * (xj - xi) / (yj - yi);
            if p.x < xint - 1e-12 {
                inside = !inside;
            }
        }
    }
    inside
}

/// Ear-clipping triangulation of a planar polygon ring (CCW expected).
///
/// Returns a list of triangle index triples referencing vertices of `ring`.
/// Returns an empty vector if the polygon cannot be triangulated (degenerate,
/// self-intersecting, or non-finite inputs).
pub(crate) fn triangulate(ring: &[Vec2]) -> Vec<[u32; 3]> {
    let n = ring.len();
    if n < 3 {
        return Vec::new();
    }
    // Reject non-finite vertices early.
    for p in ring {
        if !p.is_finite() {
            return Vec::new();
        }
    }
    let mut tri: Vec<[u32; 3]> = Vec::new();
    let mut poly: Vec<u32> = (0..n as u32).collect();
    let max_iters = (n * 3) as u32;
    let mut iters: u32 = 0;

    while poly.len() >= 3 && iters < max_iters {
        iters += 1;
        let m = poly.len();
        let mut removed = false;
        for i in 0..m {
            let j_idx = (i + 1) % m;
            let k_idx = (i + 2) % m;
            let pi = poly[i];
            let pj = poly[j_idx];
            let pk = poly[k_idx];

            // Cross product (b - a) x (c - a): positive = CCW ear.
            let cx = ring[pj as usize].x - ring[pi as usize].x;
            let cy = ring[pj as usize].y - ring[pi as usize].y;
            let dx = ring[pk as usize].x - ring[pi as usize].x;
            let dy = ring[pk as usize].y - ring[pi as usize].y;
            let cross = cx * dy - cy * dx;
            if cross < 1e-15 {
                continue;
            }
            // No other vertex may lie strictly inside the ear triangle.
            let mut inside = false;
            for l in 0..m {
                if l == i || l == j_idx || l == k_idx {
                    continue;
                }
                if point_in_triangle(&ring[poly[l] as usize], &ring[pi as usize], &ring[pj as usize], &ring[pk as usize]) {
                    inside = true;
                    break;
                }
            }
            if inside {
                continue;
            }
            // Ear (pi, pj, pk) is valid; remove the middle vertex pj.
            tri.push([pi, pj, pk]);
            poly.remove(j_idx);
            removed = true;
            break;
        }
        if !removed {
            break; // no ear found → non-triangulable
        }
    }
    tri
}

/// `outer` with every hole that can be bridged joined into it, and its triangles. `None` when no
/// hole could be bridged.
///
/// Which triangles ear clipping finds on a bridged ring depends on the order the holes were joined
/// in, and for some orders it stops with part of the face uncovered. The covered area shows it, so
/// other orders are tried until the face is whole. A face no order covers (a long wall with a row of
/// equal windows) gets [`triangulate_region`]'s triangles instead.
pub(crate) fn triangulate_with_holes(outer: &[Vec2], holes: &[Vec<Vec2>]) -> Option<(Vec<Vec2>, Vec<[u32; 3]>)> {
    let want = polygon_area(outer) - holes.iter().map(|h| polygon_area(h).abs()).sum::<f64>();
    let edge = |h: &[Vec2], pick: fn(f64, f64) -> f64, of: fn(&Vec2) -> f64| h.iter().map(of).reduce(pick).unwrap_or(0.0);
    let sorted = |key: &dyn Fn(&[Vec2]) -> f64| {
        let mut v: Vec<&Vec<Vec2>> = holes.iter().collect();
        v.sort_by(|a, b| key(a).total_cmp(&key(b)));
        v
    };
    let orders = [
        holes.iter().collect::<Vec<_>>(),
        sorted(&|h| edge(h, f64::min, |p| p.x)),
        sorted(&|h| -edge(h, f64::max, |p| p.x)),
        sorted(&|h| edge(h, f64::min, |p| p.y)),
        sorted(&|h| -edge(h, f64::max, |p| p.y)),
    ];
    let mut best: Option<(f64, Vec<Vec2>, Vec<[u32; 3]>)> = None;
    let mut joined = 0;
    for order in orders {
        let mut ring = outer.to_vec();
        let mut bridged = 0;
        for hole in order {
            if let Some((p, q)) = find_bridge_pair(&ring, hole) {
                bridged += 1;
                ring = merge_ring(ring, p, hole, q);
                // When the hole shares an edge (or a vertex) with the outer boundary, the bridge
                // seam re-emits the same position twice in a row, which would otherwise create a
                // zero-length bridge quad. Fold consecutive duplicates so the merged ring is clean.
                ring = collapse_consecutive_duplicates(&ring);
            }
        }
        if ring.len() == outer.len() {
            return None;
        }
        let tris = triangulate_simple(&ring);
        let off = (triangles_area(&ring, &tris) - want).abs();
        let whole = off <= 1e-6 * want.abs().max(1.0);
        if best.as_ref().is_none_or(|b| off < b.0) {
            best = Some((off, ring, tris));
            joined = bridged;
        }
        if whole {
            return best.map(|(_, ring, tris)| (ring, tris));
        }
    }
    best.map(|(off, ring, tris)| {
        let better = if joined == holes.len() { triangulate_region(outer, holes, &ring) } else { Vec::new() };
        if !better.is_empty() && (triangles_area(&ring, &better) - want).abs() < off { (ring, better) } else { (ring, tris) }
    })
}

/// The most ring points [`triangulate_region`] takes: it compares every pair of points with every
/// edge.
const MAX_REGION_POINTS: usize = 400;

/// The summed area of `tris` over `ring`.
fn triangles_area(ring: &[Vec2], tris: &[[u32; 3]]) -> f64 {
    let corner = |i: u32| ring.get(i as usize).copied().unwrap_or(Vec2::ZERO);
    tris.iter().map(|t| (corner(t[1]) - corner(t[0])).cross(corner(t[2]) - corner(t[0])).abs() / 2.0).sum()
}

/// Triangles covering `outer` minus `holes`, as counter-clockwise indices into `ring` (which holds
/// every corner of both, some twice at the bridges).
///
/// Corners are joined shortest first by every line that stays inside, passes through no other corner
/// and crosses no line before it. When no more fit, the lines cut the region into triangles, whatever
/// the shape and however the holes line up. Empty for a ring too large to try.
fn triangulate_region(outer: &[Vec2], holes: &[Vec<Vec2>], ring: &[Vec2]) -> Vec<[u32; 3]> {
    const SAME: f64 = 1e-9;
    if ring.len() > MAX_REGION_POINTS {
        return Vec::new();
    }
    // One point for each place, with the first ring index there.
    let mut points: Vec<(Vec2, u32)> = Vec::new();
    for (i, p) in ring.iter().enumerate() {
        if !points.iter().any(|(q, _)| (*q - *p).len() < SAME) {
            points.push((*p, i as u32));
        }
    }
    let n = points.len();
    let index = |p: &Vec2| points.iter().position(|(q, _)| (*q - *p).len() < SAME);
    let at = |i: usize| points.get(i).map_or(Vec2::ZERO, |p| p.0);
    let inside = |p: Vec2| point_in_ring_even_odd(p, outer) && !holes.iter().any(|h| point_in_ring_even_odd(p, h));
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut linked = vec![false; n * n];
    let mut link = |edges: &mut Vec<(usize, usize)>, a: usize, b: usize| {
        edges.push((a, b));
        for k in [a * n + b, b * n + a] {
            if let Some(slot) = linked.get_mut(k) {
                *slot = true;
            }
        }
    };
    for loop_ in std::iter::once(outer).chain(holes.iter().map(Vec::as_slice)) {
        for (p, q) in loop_.iter().zip(loop_.iter().cycle().skip(1)) {
            if let (Some(a), Some(b)) = (index(p), index(q))
                && a != b
            {
                link(&mut edges, a, b);
            }
        }
    }
    let boundary = edges.clone();
    let on_boundary = |a: usize, b: usize| boundary.iter().any(|&(c, d)| (a, b) == (c, d) || (a, b) == (d, c));
    let mut lines: Vec<(f64, usize, usize)> = Vec::new();
    for a in 0..n {
        for b in a + 1..n {
            let (p, d) = (at(a), at(b) - at(a));
            let len = d.len();
            let through = (0..n).any(|c| {
                let v = at(c) - p;
                let along = v.dot(d) / len;
                c != a && c != b && along > 0.0 && along < len && (v.cross(d) / len).abs() < SAME
            });
            if !through && !on_boundary(a, b) && inside(p + d * 0.5) {
                lines.push((len, a, b));
            }
        }
    }
    lines.sort_by(|x, y| x.0.total_cmp(&y.0));
    for (_, a, b) in lines {
        let clear = edges.iter().all(|&(c, d)| {
            let shares = a == c || a == d || b == c || b == d;
            shares || !segs_properly_intersect(at(a), at(b), at(c), at(d))
        });
        if clear {
            link(&mut edges, a, b);
        }
    }
    let joined = |a: usize, b: usize| linked.get(a * n + b).copied().unwrap_or(false);
    let mut tris = Vec::new();
    for a in 0..n {
        for b in (a + 1..n).filter(|&b| joined(a, b)) {
            for c in (b + 1..n).filter(|&c| joined(a, c) && joined(b, c)) {
                let (p, q, r) = (at(a), at(b), at(c));
                let turn = (q - p).cross(r - p);
                let holds_a_point = (0..n).any(|k| k != a && k != b && k != c && point_in_triangle(&at(k), &p, &q, &r));
                if turn.abs() < 1e-12 || holds_a_point || !inside((p + q + r) * (1.0 / 3.0)) {
                    continue;
                }
                let of = |i: usize| points.get(i).map_or(0, |p| p.1);
                tris.push(if turn > 0.0 { [of(a), of(b), of(c)] } else { [of(a), of(c), of(b)] });
            }
        }
    }
    tris
}

/// Ear clipping that tolerates duplicate *positions* in `ring` (a bridged
/// ring repeats the two bridge endpoints). Returns empty on <3 finite verts.
pub(crate) fn triangulate_simple(ring: &[Vec2]) -> Vec<[u32; 3]> {
    let n = ring.len();
    if n < 3 {
        return Vec::new();
    }
    for p in ring {
        if !p.is_finite() {
            return Vec::new();
        }
    }
    let mut tri: Vec<[u32; 3]> = Vec::new();
    let mut poly: Vec<u32> = (0..n as u32).collect();
    let max_iters = (n * 3) as u32;
    let mut iters: u32 = 0;

    fn near(a: &Vec2, b: &Vec2) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    while poly.len() >= 3 && iters < max_iters {
        iters += 1;
        let m = poly.len();
        let mut removed = false;

        // First pass: strict threshold.
        for i in 0..m {
            let j_idx = (i + 1) % m;
            let k_idx = (i + 2) % m;
            let pi = poly[i];
            let pj = poly[j_idx];
            let pk = poly[k_idx];

            let cx = ring[pj as usize].x - ring[pi as usize].x;
            let cy = ring[pj as usize].y - ring[pi as usize].y;
            let dx = ring[pk as usize].x - ring[pi as usize].x;
            let dy = ring[pk as usize].y - ring[pi as usize].y;
            let cross = cx * dy - cy * dx;
            if cross < 1e-15 {
                continue;
            }
            let mut inside = false;
            for l in 0..m {
                if l == i || l == j_idx || l == k_idx {
                    continue;
                }
                let pl = &ring[poly[l] as usize];
                if near(pl, &ring[pi as usize]) || near(pl, &ring[pj as usize]) || near(pl, &ring[pk as usize]) {
                    continue;
                }
                if point_in_triangle(pl, &ring[pi as usize], &ring[pj as usize], &ring[pk as usize]) {
                    inside = true;
                    break;
                }
            }
            if inside {
                continue;
            }
            tri.push([pi, pj, pk]);
            poly.remove(j_idx);
            removed = true;
            break;
        }

        // Second pass (only if the first found nothing): relaxed threshold.
        if !removed {
            for i in 0..m {
                let j_idx = (i + 1) % m;
                let k_idx = (i + 2) % m;
                let pi = poly[i];
                let pj = poly[j_idx];
                let pk = poly[k_idx];

                let cx = ring[pj as usize].x - ring[pi as usize].x;
                let cy = ring[pj as usize].y - ring[pi as usize].y;
                let dx = ring[pk as usize].x - ring[pi as usize].x;
                let dy = ring[pk as usize].y - ring[pi as usize].y;
                let cross = cx * dy - cy * dx;
                if cross < -1e-12 {
                    continue;
                }
                let mut inside = false;
                for l in 0..m {
                    if l == i || l == j_idx || l == k_idx {
                        continue;
                    }
                    let pl = &ring[poly[l] as usize];
                    if near(pl, &ring[pi as usize]) || near(pl, &ring[pj as usize]) || near(pl, &ring[pk as usize]) {
                        continue;
                    }
                    if point_in_triangle(pl, &ring[pi as usize], &ring[pj as usize], &ring[pk as usize]) {
                        inside = true;
                        break;
                    }
                }
                if inside {
                    continue;
                }
                tri.push([pi, pj, pk]);
                poly.remove(j_idx);
                removed = true;
                break;
            }
        }

        if !removed {
            break;
        }
    }
    tri
}

/// Barycentric point-in-triangle test (strictly interior, with tolerance).
fn point_in_triangle(p: &Vec2, a: &Vec2, b: &Vec2, c: &Vec2) -> bool {
    let ab_x = b.x - a.x;
    let ab_y = b.y - a.y;
    let ac_x = c.x - a.x;
    let ac_y = c.y - a.y;
    let ap_x = p.x - a.x;
    let ap_y = p.y - a.y;

    let denom = ab_x * ac_y - ab_y * ac_x;
    if denom.abs() < 1e-15 {
        return false;
    }
    let u = (ap_x * ac_y - ap_y * ac_x) / denom;
    let v = (ab_x * ap_y - ab_y * ap_x) / denom;
    u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9
}

/// A square ring (3,3)-(5,3)-(5,5)-(3,5), CCW.
fn square_ring() -> Vec<Vec2> {
    vec![Vec2::new(3.0, 3.0), Vec2::new(5.0, 3.0), Vec2::new(5.0, 5.0), Vec2::new(3.0, 5.0)]
}

/// A concave 5-gon with a reflex vertex at (1.5, 1.5).
fn concave_ring() -> Vec<Vec2> {
    vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(1.5, 1.5), Vec2::new(0.0, 4.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wall_with_a_row_of_windows_is_whole_in_every_order() {
        // Up to six windows with one sill and head height in a 3.65 m wall, in any order.
        for n in 2..=6usize {
            let len = n as f64 * 2.5;
            let outer = [Vec2::new(0.0, 0.0), Vec2::new(len, 0.0), Vec2::new(len, 3.65), Vec2::new(0.0, 3.65)];
            let window = |i: usize| {
                let x = 0.25 + i as f64 * 2.5;
                vec![Vec2::new(x, 0.34), Vec2::new(x, 2.46), Vec2::new(x + 2.02, 2.46), Vec2::new(x + 2.02, 0.34)]
            };
            for turn in 0..n {
                for reverse in [false, true] {
                    let mut at: Vec<usize> = (0..n).map(|i| (i * if n == 5 { 2 } else { 1 } + turn) % n).collect();
                    if reverse {
                        at.reverse();
                    }
                    let holes: Vec<Vec<Vec2>> = at.iter().map(|i| window(*i)).collect();
                    let (ring, tris) = triangulate_with_holes(&outer, &holes).expect("bridged");
                    let area: f64 = tris
                        .iter()
                        .map(|t| {
                            let [a, b, c] = t.map(|i| ring[i as usize]);
                            (b - a).cross(c - a) / 2.0
                        })
                        .sum();
                    let want = len * 3.65 - n as f64 * 2.02 * 2.12;
                    assert!((area - want).abs() < 1e-6, "{at:?}: {area} of {want}");
                    let mut m = Mesh::new("wall", ArchId(0));
                    m.push_prism_with_holes(&outer, &holes, 0.0, 0.3);
                    assert!(m.is_manifold(), "{at:?}");
                }
            }
        }
    }

    /// Walls as they are drawn: doors that notch the outline, windows of mixed sizes in a row, some
    /// two high, at places with click noise. Every face is covered exactly and closed.
    #[test]
    fn walls_with_mixed_openings_are_whole() {
        let mut seed = 7u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as f64 / f64::from(1u32 << 31)
        };
        for case in 0..600 {
            let n = 1 + (next() * 9.0) as usize;
            let (mut outer, mut holes, mut x, mut open) = (vec![Vec2::new(0.0, 0.0)], Vec::new(), 0.0, 0.0);
            for _ in 0..n {
                let gap = 0.1 + if next() < 0.5 { 0.9 } else { next() * 2.0 };
                let w = if next() < 0.5 { 1.8 } else { 0.5 + next() * 2.0 };
                let noise = next() * 1e-7;
                let (x0, x1) = (x + gap + noise, x + gap + w + noise);
                x = x1;
                if next() < 0.25 {
                    outer.extend([Vec2::new(x0, 0.0), Vec2::new(x0, 2.1), Vec2::new(x1, 2.1), Vec2::new(x1, 0.0)]);
                    open += (x1 - x0) * 2.1;
                    continue;
                }
                let rows: &[(f64, f64)] = if next() < 0.2 { &[(0.3, 1.4), (1.7, 2.9)] } else { &[(0.9, 2.1)] };
                for &(v0, v1) in rows {
                    holes.push(vec![Vec2::new(x0, v0), Vec2::new(x0, v1), Vec2::new(x1, v1), Vec2::new(x1, v0)]);
                    open += (x1 - x0) * (v1 - v0);
                }
            }
            let len = x + 0.7;
            outer.extend([Vec2::new(len, 0.0), Vec2::new(len, 3.65), Vec2::new(0.0, 3.65)]);
            if holes.is_empty() {
                continue;
            }
            let want = len * 3.65 - open;
            let (ring, tris) = triangulate_with_holes(&outer, &holes).expect("bridged");
            let area = |tris: &[[u32; 3]]| -> f64 {
                tris.iter()
                    .map(|t| {
                        let [a, b, c] = t.map(|i| ring[i as usize]);
                        (b - a).cross(c - a) / 2.0
                    })
                    .sum()
            };
            assert!((area(&tris) - want).abs() < 1e-5, "case {case}: {} of {want}", area(&tris));
            // The fallback alone covers every one of them too.
            let region = triangulate_region(&outer, &holes, &ring);
            assert!((area(&region) - want).abs() < 1e-5, "case {case}: region {} of {want}", area(&region));
            let mut m = Mesh::new("wall", ArchId(0));
            m.push_prism_with_holes(&outer, &holes, 0.0, 0.3);
            assert!(m.is_manifold(), "case {case}");
        }
    }

    use cadcraft_arch::join::WallShape;

    /// `triangulate` must split a concave (non-convex) 5-gon into 3 triangles.
    #[test]
    fn triangulate_handles_a_concave_ring() {
        let ring = concave_ring();
        let tri = triangulate(&ring);
        assert_eq!(tri.len(), 3, "expected 3 triangles for a 5-gon; got {tri:?}");
    }

    /// A rectangular wall prism must be a closed 2-manifold.
    #[test]
    fn wall_mesh_is_manifold() {
        let ring = square_ring();
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, 2.5);
        assert!(mesh.is_manifold(), "wall prism must be a closed manifold");
        assert!(mesh.triangle_count() > 0);
    }

    /// Every face normal must point outward from the prism interior.
    /// Verified by checking the dot product of each vertex normal with the
    /// vector from the box centroid to that vertex is non-negative.
    #[test]
    fn normals_face_outwards() {
        let ring = square_ring();
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, 2.5);

        let (cx, cy, cz) = (4.0f32, 4.0f32, 1.25f32);
        for (i, p) in mesh.positions.iter().enumerate() {
            let [x, y, z] = p;
            let [nx, ny, nz] = mesh.normals[i];
            let dot = (x - cx) * nx + (y - cy) * ny + (z - cz) * nz;
            assert!(nx.is_finite() && ny.is_finite() && nz.is_finite());
            assert!(dot > -1e-6, "normal at vertex {i} points inward: pos=({x}, {y}, {z}) normal=({nx}, {ny}, {nz}) dot={dot}");
        }
    }

    /// The 3D bounds must match the plan envelope (3–5 in x/y) and the height (0–h in z).
    #[test]
    fn bounds_match_the_plan_envelope_and_height() {
        let ring = square_ring();
        let h = 2.5;
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, h);
        let b = mesh.bounds();
        assert!(b.min[0] <= 3.0 + 1e-9 && b.min[1] <= 3.0 + 1e-9);
        assert!(b.max[0] >= 5.0 - 1e-9 && b.max[1] >= 5.0 - 1e-9);
        assert!(b.min[2] >= -1e-9 && b.max[2] <= h + 1e-9);
    }

    /// A degenerate ring (fewer than 3 vertices) yields `None`.
    #[test]
    fn degenerate_wall_produces_no_mesh() {
        let degenerate = WallShape::new(ArchId(1), vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)], (Vec2::ZERO, Vec2::ZERO));
        let m = crate::walls::extrude_wall(&degenerate, 2.5, 0.0, "wall");
        assert!(m.is_none(), "degenerate (2-vertex) wall must produce no mesh");
    }

    /// A non-finite `z0` or `z1` must be rejected before any vertex is emitted,
    /// consistent with `push_prism_with_holes`. Previously the NaN/Inf height
    /// leaked into the vertex positions and was only caught later by the scene's
    /// finite filter; a direct caller could observe non-manifold NaN geometry.
    #[test]
    fn push_prism_rejects_non_finite_heights() {
        let mut nan_z0 = Mesh::new("wall", ArchId(1));
        nan_z0.push_prism(&square_ring(), f64::NAN, 2.5);
        assert!(nan_z0.positions.is_empty(), "NaN z0 must emit no positions");
        assert!(nan_z0.normals.is_empty(), "NaN z0 must emit no normals");
        assert!(nan_z0.indices.is_empty(), "NaN z0 must emit no indices");

        let mut inf_z1 = Mesh::new("wall", ArchId(1));
        inf_z1.push_prism(&square_ring(), 0.0, f64::INFINITY);
        assert!(inf_z1.positions.is_empty(), "Inf z1 must emit no positions");
        assert!(inf_z1.normals.is_empty(), "Inf z1 must emit no normals");
        assert!(inf_z1.indices.is_empty(), "Inf z1 must emit no indices");
    }

    /// Properly-crossing segments return true; touching, collinear, or parallel
    /// segments return false.
    #[test]
    fn segs_properly_intersect_detects_crossing() {
        // (0,0)-(1,1) vs (0,1)-(1,0) properly cross.
        assert!(segs_properly_intersect(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0),));
        // Collinear overlapping (0,0)-(2,0) vs (1,0)-(3,0) does not properly cross.
        assert!(!segs_properly_intersect(Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(3.0, 0.0),));
        // Touching endpoint (0,0)-(1,0) vs (1,0)-(1,1) does not properly cross.
        assert!(!segs_properly_intersect(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0),));
        // Non-crossing (0,0)-(1,0) vs (0,1)-(1,1) does not properly cross.
        assert!(!segs_properly_intersect(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0),));
    }

    /// Even-odd ray-cast: a point inside the square is true; outside is false.
    #[test]
    fn point_in_ring_even_odd_inside_and_outside() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        assert!(point_in_ring_even_odd(Vec2::new(1.0, 1.0), &ring));
        assert!(!point_in_ring_even_odd(Vec2::new(5.0, 5.0), &ring));
        assert!(!point_in_ring_even_odd(Vec2::new(-1.0, 2.0), &ring));
    }

    /// Zero-length segments never properly cross anything.
    #[test]
    fn segs_properly_intersect_zero_length_segments() {
        // Zero-length segment at (0,0) vs (0,0)-(1,1)
        assert!(!segs_properly_intersect(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)));
        // Zero-length segment at (0.5, 0.5) vs (0,0)-(1,1)
        assert!(!segs_properly_intersect(Vec2::new(0.5, 0.5), Vec2::new(0.5, 0.5), Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)));
        // Both zero-length at the same point
        assert!(!segs_properly_intersect(Vec2::new(1.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 1.0)));
    }

    /// Non-finite endpoints (NaN, Inf) always return false.
    #[test]
    fn segs_properly_intersect_non_finite_endpoints() {
        assert!(!segs_properly_intersect(Vec2::new(f64::NAN, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)));
        assert!(!segs_properly_intersect(Vec2::new(0.0, 0.0), Vec2::new(f64::INFINITY, 1.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)));
        assert!(!segs_properly_intersect(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(f64::NAN, 1.0), Vec2::new(1.0, 0.0)));
        assert!(!segs_properly_intersect(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, f64::INFINITY)));
    }

    /// Rings with fewer than 3 vertices always return false.
    #[test]
    fn point_in_ring_even_odd_empty_and_small_rings() {
        let empty: Vec<Vec2> = Vec::new();
        assert!(!point_in_ring_even_odd(Vec2::new(1.0, 1.0), &empty));
        let one = vec![Vec2::new(0.0, 0.0)];
        assert!(!point_in_ring_even_odd(Vec2::new(1.0, 1.0), &one));
        let two = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 4.0)];
        assert!(!point_in_ring_even_odd(Vec2::new(2.0, 2.0), &two));
    }

    /// Even-odd works correctly for a concave (L-shaped) polygon.
    #[test]
    fn point_in_ring_even_odd_concave_polygon() {
        // L-shaped polygon: (0,0)-(4,0)-(4,2)-(2,2)-(2,4)-(0,4)
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 2.0), Vec2::new(2.0, 2.0), Vec2::new(2.0, 4.0), Vec2::new(0.0, 4.0)];
        assert!(point_in_ring_even_odd(Vec2::new(1.0, 1.0), &ring)); // bottom-left
        assert!(point_in_ring_even_odd(Vec2::new(3.0, 1.0), &ring)); // bottom-right
        assert!(point_in_ring_even_odd(Vec2::new(1.0, 3.0), &ring)); // top-left
        assert!(!point_in_ring_even_odd(Vec2::new(3.0, 3.0), &ring)); // top-right (cut out)
        assert!(!point_in_ring_even_odd(Vec2::new(5.0, 5.0), &ring)); // outside
    }

    /// Huge coordinates are handled without overflow.
    #[test]
    fn point_in_ring_even_odd_huge_coordinates() {
        let s = 1e12;
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(s, 0.0), Vec2::new(s, s), Vec2::new(0.0, s)];
        assert!(point_in_ring_even_odd(Vec2::new(s * 0.5, s * 0.5), &ring));
        assert!(!point_in_ring_even_odd(Vec2::new(s * 2.0, s * 0.5), &ring));
    }

    /// `triangulate_simple` on simple rings matches `triangulate` in triangle count
    /// and every returned index triple is in range with distinct entries.
    #[test]
    fn triangulate_simple_matches_triangulate_on_simple_rings() {
        let square = square_ring();
        let tri_simple = triangulate_simple(&square);
        let tri = triangulate(&square);
        assert_eq!(tri_simple.len(), 2, "square should triangulate to 2 triangles; got {tri_simple:?}");
        assert_eq!(tri_simple.len(), tri.len());
        for t in &tri_simple {
            assert!(t[0] < square.len() as u32);
            assert!(t[1] < square.len() as u32);
            assert!(t[2] < square.len() as u32);
            assert!(t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);
        }

        let concave = concave_ring();
        let tri_simple = triangulate_simple(&concave);
        let tri = triangulate(&concave);
        assert_eq!(tri_simple.len(), 3, "concave 5-gon should triangulate to 3 triangles; got {tri_simple:?}");
        assert_eq!(tri_simple.len(), tri.len());
        for t in &tri_simple {
            assert!(t[0] < concave.len() as u32);
            assert!(t[1] < concave.len() as u32);
            assert!(t[2] < concave.len() as u32);
            assert!(t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);
        }
    }

    /// With a degenerate outer (2 vertices) or a degenerate hole the output is
    /// a no-op: a degenerate outer yields no geometry at all, and a square
    /// outer with only a degenerate hole is byte-identical to `push_prism`.
    #[test]
    fn push_prism_with_holes_noop_on_degenerate_outer() {
        // Degenerate outer (2 vertices) must produce no geometry, even with a
        // valid hole present.
        let mut mesh = Mesh::new("wall", ArchId(1));
        let outer = &[Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)];
        let holes = &[vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(3.0, 1.5)]];
        mesh.push_prism_with_holes(outer, holes, 0.0, 2.5);
        assert!(mesh.positions.is_empty(), "degenerate outer must yield no positions");
        assert!(mesh.normals.is_empty(), "degenerate outer must yield no normals");
        assert!(mesh.indices.is_empty(), "degenerate outer must yield no indices");

        // A square outer with a degenerate hole (2 vertices) is identical to
        // `push_prism` on the same square.
        let ring = square_ring();
        let degenerate_hole = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0)];
        let mut a = Mesh::new("wall", ArchId(1));
        a.push_prism_with_holes(&ring, &[degenerate_hole.clone()], 0.0, 2.5);
        let mut b = Mesh::new("wall", ArchId(1));
        b.push_prism(&ring, 0.0, 2.5);
        assert_eq!(a.positions, b.positions, "with holes (empty after filter) must equal push_prism: positions");
        assert_eq!(a.normals, b.normals, "with holes (empty after filter) must equal push_prism: normals");
        assert_eq!(a.indices, b.indices, "with holes (empty after filter) must equal push_prism: indices");
    }

    /// A ring with a duplicated vertex (square with first vertex repeated at
    /// the end) still produces valid triangulation with correct total area.
    #[test]
    fn triangulate_simple_handles_duplicate_ring_vertices() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0), Vec2::new(0.0, 0.0)];
        let tri = triangulate_simple(&ring);
        assert!(tri.len() >= 2, "expected at least 2 triangles, got {tri:?}");

        let mut total_area = 0.0;
        for t in &tri {
            let ax = ring[t[0] as usize].x;
            let ay = ring[t[0] as usize].y;
            let bx = ring[t[1] as usize].x;
            let by = ring[t[1] as usize].y;
            let cx = ring[t[2] as usize].x;
            let cy = ring[t[2] as usize].y;
            let signed = (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by)) / 2.0;
            total_area += signed.abs();
        }
        assert!((total_area - 16.0).abs() < 1e-6, "sum of triangle areas {total_area} not within 1e-6 of 16.0");
    }

    /// Sum of |signed area| of triangles whose first vertex has normal [0,0,1].
    fn top_cap_area(mesh: &Mesh) -> f64 {
        let mut area = 0.0;
        for tri in mesh.indices.chunks(3) {
            if tri.len() != 3 {
                continue;
            }
            let (a, b, c) = (tri[0], tri[1], tri[2]);
            if mesh.normals[a as usize] == [0.0, 0.0, 1.0] {
                let (x1, y1) = (mesh.positions[a as usize][0] as f64, mesh.positions[a as usize][1] as f64);
                let (x2, y2) = (mesh.positions[b as usize][0] as f64, mesh.positions[b as usize][1] as f64);
                let (x3, y3) = (mesh.positions[c as usize][0] as f64, mesh.positions[c as usize][1] as f64);
                area += ((x1 * (y2 - y3) + x2 * (y3 - y1) + x3 * (y1 - y2)) / 2.0).abs();
            }
        }
        area
    }

    #[test]
    fn prism_with_holes_without_holes_matches_push_prism() {
        let r = square_ring();
        let mut a = Mesh::new("wall", ArchId(1));
        a.push_prism_with_holes(&r, &[], 0.0, 2.5);
        let mut b = Mesh::new("wall", ArchId(1));
        b.push_prism(&r, 0.0, 2.5);
        assert_eq!(a.positions, b.positions, "positions differ");
        assert_eq!(a.normals, b.normals, "normals differ");
        assert_eq!(a.indices, b.indices, "indices differ");
    }

    #[test]
    fn prism_with_hole_cap_area() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        let area = top_cap_area(&mesh);
        assert!((area - 15.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 15.0");
        let b = mesh.bounds();
        assert!((b.min[0] - 0.0).abs() < 1e-6, "bounds min x");
        assert!((b.max[0] - 4.0).abs() < 1e-6, "bounds max x");
        assert!((b.min[1] - 0.0).abs() < 1e-6, "bounds min y");
        assert!((b.max[1] - 4.0).abs() < 1e-6, "bounds max y");
        assert!((b.min[2] - 0.0).abs() < 1e-6, "bounds min z");
        assert!((b.max[2] - 2.5).abs() < 1e-6, "bounds max z");
    }

    #[test]
    fn prism_with_hole_is_manifold() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.is_manifold(), "prism with hole must be a closed manifold");
        assert!(mesh.triangle_count() > 0, "prism with hole must have triangles");
    }

    #[test]
    fn prism_with_two_holes_cap_area() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 6.0), Vec2::new(0.0, 6.0)];
        let holes = vec![
            vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)],
            vec![Vec2::new(4.0, 4.0), Vec2::new(5.0, 4.0), Vec2::new(5.0, 5.0), Vec2::new(4.0, 5.0)],
        ];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &holes, 0.0, 2.5);
        let area = top_cap_area(&mesh);
        assert!((area - 34.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 34.0");
        assert!(mesh.is_manifold(), "prism with two holes must be a closed manifold");
    }

    /// Two holes near the same corner (the window and niche case) must produce a manifold.
    #[test]
    fn prism_with_two_holes_near_same_corner_is_manifold() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(26.0, 0.0), Vec2::new(26.0, 16.0), Vec2::new(0.0, 16.0)];
        let window_hole = vec![Vec2::new(20.4, 15.9), Vec2::new(21.6, 15.9), Vec2::new(21.6, 2.2), Vec2::new(20.4, 2.2)];
        let niche_hole = vec![Vec2::new(24.9, 15.9), Vec2::new(25.5, 15.9), Vec2::new(25.5, 1.9), Vec2::new(24.9, 1.9)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[window_hole, niche_hole], 0.0, 2.7);
        assert!(mesh.is_manifold(), "wall prism with window and niche holes must be a closed manifold");
    }

    /// The outer face of a prism with two holes has no gaps: every sample point
    /// (clear of the holes) must be covered by a triangle at the outer face's z.
    #[test]
    fn prism_with_two_holes_has_no_gaps_in_its_face() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(26.0, 0.0), Vec2::new(26.0, 16.0), Vec2::new(0.0, 16.0)];
        let window_hole = vec![Vec2::new(20.4, 15.9), Vec2::new(21.6, 15.9), Vec2::new(21.6, 2.2), Vec2::new(20.4, 2.2)];
        let niche_hole = vec![Vec2::new(24.9, 15.9), Vec2::new(25.5, 15.9), Vec2::new(25.5, 1.9), Vec2::new(24.9, 1.9)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[window_hole, niche_hole], 0.0, 2.7);

        // The outer face is at y = 16.0; sample at 0.5 m intervals in x and 0.25 m in z.
        let outer_y = 16.0;
        let mut gaps = Vec::new();
        for i in 0..51 {
            for j in 0..11 {
                let x = 0.5 + 0.5 * f64::from(i);
                let z = 0.1 + 0.25 * f64::from(j);
                // Skip points inside the window hole (x 20.4..21.6, z 1.0..2.2).
                if (20.4..=21.6).contains(&x) && (1.0..=2.2).contains(&z) {
                    continue;
                }
                // Skip points inside the niche hole (x 24.9..25.5, z 1.0..1.9).
                if (24.9..=25.5).contains(&x) && (1.0..=1.9).contains(&z) {
                    continue;
                }
                // Check that a ray along the y axis through (x, z) hits the outer face.
                let mut hit = false;
                for tri in mesh.indices.chunks(3) {
                    if tri.len() != 3 {
                        continue;
                    }
                    let (a, b, c) = (tri[0], tri[1], tri[2]);
                    let pa = mesh.positions[a as usize];
                    let pb = mesh.positions[b as usize];
                    let pc = mesh.positions[c as usize];
                    // Barycentric coordinates of (x, z) in the triangle projected on the x-z plane.
                    let det = (f64::from(pb[0]) - f64::from(pa[0])) * (f64::from(pc[2]) - f64::from(pa[2]))
                        - (f64::from(pc[0]) - f64::from(pa[0])) * (f64::from(pb[2]) - f64::from(pa[2]));
                    if det.abs() < 1e-12 {
                        continue;
                    }
                    let u = ((x - f64::from(pa[0])) * (f64::from(pc[2]) - f64::from(pa[2]))
                        - (f64::from(pc[0]) - f64::from(pa[0])) * (z - f64::from(pa[2])))
                        / det;
                    let v = ((f64::from(pb[0]) - f64::from(pa[0])) * (z - f64::from(pa[2]))
                        - (x - f64::from(pa[0])) * (f64::from(pb[2]) - f64::from(pa[2])))
                        / det;
                    if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
                        continue;
                    }
                    let y = f64::from(pa[1]) + u * (f64::from(pb[1]) - f64::from(pa[1])) + v * (f64::from(pc[1]) - f64::from(pa[1]));
                    if (y - outer_y).abs() < 1e-3 {
                        hit = true;
                        break;
                    }
                }
                if !hit {
                    gaps.push((x, z));
                }
            }
        }
        assert!(gaps.is_empty(), "{} of the outer face's sample points are not covered, e.g. {:?}", gaps.len(), &gaps[..gaps.len().min(8)]);
    }

    /// The face of a prism with two holes is independent of the order the holes are given.
    #[test]
    fn prism_with_two_holes_is_order_independent() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(26.0, 0.0), Vec2::new(26.0, 16.0), Vec2::new(0.0, 16.0)];
        let window_hole = vec![Vec2::new(20.4, 15.9), Vec2::new(21.6, 15.9), Vec2::new(21.6, 2.2), Vec2::new(20.4, 2.2)];
        let niche_hole = vec![Vec2::new(24.9, 15.9), Vec2::new(25.5, 15.9), Vec2::new(25.5, 1.9), Vec2::new(24.9, 1.9)];

        let mut mesh1 = Mesh::new("wall", ArchId(1));
        mesh1.push_prism_with_holes(&outer, &[window_hole.clone(), niche_hole.clone()], 0.0, 2.7);
        let mut mesh2 = Mesh::new("wall", ArchId(1));
        mesh2.push_prism_with_holes(&outer, &[niche_hole, window_hole], 0.0, 2.7);

        assert!(mesh1.is_manifold(), "window first must be manifold");
        assert!(mesh2.is_manifold(), "niche first must be manifold");
        assert_eq!(mesh1.triangle_count(), mesh2.triangle_count(), "hole order must not change the triangle count");
    }

    #[test]
    fn mesh_new_sets_level_elevation_to_nan() {
        let m = Mesh::new("wall", ArchId(1));
        assert_eq!(m, m.clone(), "a mesh of an unknown level equals its copy");
        assert_ne!(m, Mesh { level_elevation: 0.0, ..m.clone() });
        assert!(m.level_elevation.is_nan(), "Mesh::new must set level_elevation to f64::NAN");
    }

    #[test]
    fn prism_with_hole_outside_the_outer_is_ignored() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(20.0, 20.0), Vec2::new(21.0, 20.0), Vec2::new(21.0, 21.0), Vec2::new(20.0, 21.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        let area = top_cap_area(&mesh);
        assert!((area - 16.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 16.0");
        let mut ref_mesh = Mesh::new("wall", ArchId(1));
        ref_mesh.push_prism(&outer, 0.0, 2.5);
        assert_eq!(top_cap_area(&mesh), top_cap_area(&ref_mesh), "outside hole must produce same cap area as push_prism");
    }

    /// NaN in any outer vertex produces no geometry.
    #[test]
    fn prism_with_holes_nan_vertex_produces_no_geometry() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(f64::NAN, 4.0), Vec2::new(0.0, 4.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[], 0.0, 2.5);
        assert!(mesh.positions.is_empty(), "NaN vertex must yield no positions");
        assert!(mesh.indices.is_empty(), "NaN vertex must yield no indices");
    }

    /// Inf in any outer vertex produces no geometry.
    #[test]
    fn prism_with_holes_inf_vertex_produces_no_geometry() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(f64::INFINITY, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[], 0.0, 2.5);
        assert!(mesh.positions.is_empty(), "Inf vertex must yield no positions");
        assert!(mesh.indices.is_empty(), "Inf vertex must yield no indices");
    }

    /// Collinear points in the outer ring are handled correctly.
    #[test]
    fn prism_with_holes_collinear_outer_points() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "collinear points must still produce geometry");
        let area = top_cap_area(&mesh);
        assert!((area - 16.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 16.0");
    }

    /// A triangular hole works correctly.
    #[test]
    fn prism_with_holes_triangle_hole() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(3.0, 1.0), Vec2::new(2.0, 3.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        let area = top_cap_area(&mesh);
        assert!((area - 14.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 14.0");
        assert!(mesh.is_manifold(), "prism with triangle hole must be a closed manifold");
    }

    /// A concave outer ring with a hole works correctly.
    #[test]
    fn prism_with_holes_concave_outer() {
        let outer = concave_ring();
        let hole = vec![Vec2::new(0.5, 0.5), Vec2::new(1.5, 0.5), Vec2::new(1.0, 1.5)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "concave outer with hole must produce geometry");
        assert!(mesh.is_manifold(), "concave outer with hole must be a closed manifold");
    }

    /// A zero-height prism (z0 == z1) still produces a valid manifold.
    #[test]
    fn prism_with_holes_zero_height() {
        let outer = square_ring();
        let hole = vec![Vec2::new(3.5, 3.5), Vec2::new(4.5, 3.5), Vec2::new(4.5, 4.5), Vec2::new(3.5, 4.5)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 0.0);
        assert!(mesh.triangle_count() > 0, "zero-height prism must produce geometry");
        assert!(mesh.is_manifold(), "zero-height prism must be a closed manifold");
    }

    /// An inverted prism (z0 > z1) still works.
    #[test]
    fn prism_with_holes_inverted_height() {
        let outer = square_ring();
        let hole = vec![Vec2::new(3.5, 3.5), Vec2::new(4.5, 3.5), Vec2::new(4.5, 4.5), Vec2::new(3.5, 4.5)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 2.5, 0.0);
        assert!(mesh.triangle_count() > 0, "inverted prism must produce geometry");
        assert!(mesh.is_manifold(), "inverted prism must be a closed manifold");
        let area = top_cap_area(&mesh);
        assert!((area - 3.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 3.0");
    }

    /// A hole touching the outer boundary (sharing a vertex) is handled.
    #[test]
    fn prism_with_holes_hole_touching_outer() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(0.0, 4.0), Vec2::new(1.0, 4.0), Vec2::new(1.0, 3.0), Vec2::new(0.0, 3.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "touching hole must produce geometry");
        let area = top_cap_area(&mesh);
        assert!((area - 15.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 15.0");
    }

    /// Many small holes are handled correctly.
    #[test]
    fn prism_with_holes_many_holes() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        let mut holes = Vec::new();
        for i in 0..3 {
            for j in 0..3 {
                let x = 1.0 + i as f64 * 3.0;
                let y = 1.0 + j as f64 * 3.0;
                holes.push(vec![Vec2::new(x, y), Vec2::new(x + 1.0, y), Vec2::new(x + 1.0, y + 1.0), Vec2::new(x, y + 1.0)]);
            }
        }
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &holes, 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "many holes must produce geometry");
        let area = top_cap_area(&mesh);
        assert!((area - 91.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 91.0");
        assert!(mesh.is_manifold(), "many holes must be a closed manifold");
    }

    /// Huge coordinate values are handled without overflow.
    #[test]
    fn prism_with_holes_huge_coordinates() {
        let s = 1e6;
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(s, 0.0), Vec2::new(s, s), Vec2::new(0.0, s)];
        let hole = vec![Vec2::new(s * 0.4, s * 0.4), Vec2::new(s * 0.6, s * 0.4), Vec2::new(s * 0.6, s * 0.6), Vec2::new(s * 0.4, s * 0.6)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, s * 0.01);
        assert!(mesh.triangle_count() > 0, "huge coordinates must produce geometry");
        let area = top_cap_area(&mesh);
        let expected = 0.96 * s * s;
        assert!((area - expected).abs() < 1e-6 * expected, "cap area {area} not within 1e-6 of {expected}");
    }

    /// A hole with a NaN vertex is filtered out; the result equals push_prism.
    #[test]
    fn prism_with_holes_nan_hole_vertex_is_filtered() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(f64::NAN, 2.0), Vec2::new(1.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        let area = top_cap_area(&mesh);
        assert!((area - 16.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 16.0");
        let mut ref_mesh = Mesh::new("wall", ArchId(1));
        ref_mesh.push_prism(&outer, 0.0, 2.5);
        assert_eq!(top_cap_area(&mesh), top_cap_area(&ref_mesh), "NaN hole vertex must produce same cap area as push_prism");
    }

    /// A hole with an Inf vertex is filtered out; the result equals push_prism.
    #[test]
    fn prism_with_holes_inf_hole_vertex_is_filtered() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(f64::INFINITY, 2.0), Vec2::new(1.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        let area = top_cap_area(&mesh);
        assert!((area - 16.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 16.0");
        let mut ref_mesh = Mesh::new("wall", ArchId(1));
        ref_mesh.push_prism(&outer, 0.0, 2.5);
        assert_eq!(top_cap_area(&mesh), top_cap_area(&ref_mesh), "Inf hole vertex must produce same cap area as push_prism");
    }

    /// A hole sharing an edge with the outer boundary is cut out correctly.
    #[test]
    fn prism_with_holes_hole_sharing_edge_with_outer() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(0.0, 4.0), Vec2::new(2.0, 4.0), Vec2::new(2.0, 2.0), Vec2::new(0.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "hole sharing edge must produce geometry");
        let area = top_cap_area(&mesh);
        assert!((area - 12.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 12.0");
        assert!(mesh.is_manifold(), "hole sharing edge must be a closed manifold");
    }

    /// A hole with collinear points is cut out correctly.
    #[test]
    fn prism_with_holes_hole_with_collinear_points() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(3.0, 1.0), Vec2::new(3.0, 2.0), Vec2::new(1.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "hole with collinear points must produce geometry");
        let area = top_cap_area(&mesh);
        assert!((area - 14.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 14.0");
        assert!(mesh.is_manifold(), "hole with collinear points must be a closed manifold");
    }

    /// A hole with many vertices (regular decagon) is cut out correctly.
    #[test]
    fn prism_with_holes_hole_with_many_vertices() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        let mut hole = Vec::new();
        let cx = 5.0;
        let cy = 5.0;
        let r = 2.0;
        for i in 0..10 {
            let angle = 2.0 * std::f64::consts::PI * i as f64 / 10.0;
            hole.push(Vec2::new(cx + r * angle.cos(), cy + r * angle.sin()));
        }
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "hole with many vertices must produce geometry");
        assert!(mesh.is_manifold(), "hole with many vertices must be a closed manifold");
        let area = top_cap_area(&mesh);
        assert!(area > 80.0 && area < 95.0, "cap area {area} not in expected range");
    }

    /// A hole very close to the outer boundary (but not touching) is cut out correctly.
    #[test]
    fn prism_with_holes_hole_close_to_outer() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(3.0, 3.0), Vec2::new(3.9, 3.0), Vec2::new(3.9, 3.9), Vec2::new(3.0, 3.9)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "hole close to outer must produce geometry");
        let area = top_cap_area(&mesh);
        assert!((area - 15.19).abs() < 1e-6, "cap area {area} not within 1e-6 of 15.19");
        assert!(mesh.is_manifold(), "hole close to outer must be a closed manifold");
    }

    /// A hole sharing two edges with the outer (corner hole) is cut out correctly.
    #[test]
    fn prism_with_holes_corner_hole_sharing_two_edges() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        // Hole in the top-left corner sharing edges (0,4)-(2,4) and (0,4)-(0,2).
        let hole = vec![Vec2::new(0.0, 4.0), Vec2::new(2.0, 4.0), Vec2::new(2.0, 2.0), Vec2::new(0.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "corner hole must produce geometry");
        let area = top_cap_area(&mesh);
        assert!((area - 12.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 12.0");
        assert!(mesh.is_manifold(), "corner hole must be a closed manifold");
    }

    /// A hole touching the outer at a single vertex is cut out correctly.
    #[test]
    fn prism_with_holes_hole_touching_outer_at_vertex() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        // Hole touching the outer at vertex (0,4).
        let hole = vec![Vec2::new(0.0, 4.0), Vec2::new(1.0, 3.0), Vec2::new(0.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "vertex-touching hole must produce geometry");
        let area = top_cap_area(&mesh);
        // Outer area 16, hole area 1.0 (base 2, height 1, triangle).
        assert!((area - 15.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 15.0");
        assert!(mesh.is_manifold(), "vertex-touching hole must be a closed manifold");
    }

    /// Multiple holes, some sharing edges with the outer, are all cut out correctly.
    #[test]
    fn prism_with_holes_multiple_holes_some_sharing_edges() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 6.0), Vec2::new(0.0, 6.0)];
        // Hole 1: shares edge with outer at top-left corner.
        let hole1 = vec![Vec2::new(0.0, 6.0), Vec2::new(2.0, 6.0), Vec2::new(2.0, 4.0), Vec2::new(0.0, 4.0)];
        // Hole 2: interior hole.
        let hole2 = vec![Vec2::new(3.0, 1.0), Vec2::new(4.0, 1.0), Vec2::new(4.0, 2.0), Vec2::new(3.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole1.clone(), hole2.clone()], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "multiple holes must produce geometry");
        let area = top_cap_area(&mesh);
        // Outer area 36, hole1 area 4, hole2 area 1. Expected: 31.
        assert!((area - 31.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 31.0");
        assert!(mesh.is_manifold(), "multiple holes must be a closed manifold");
    }

    /// An empty ring (0 vertices) produces no triangles.
    #[test]
    fn triangulate_simple_empty_ring() {
        let ring: Vec<Vec2> = Vec::new();
        let tri = triangulate_simple(&ring);
        assert!(tri.is_empty(), "empty ring must produce no triangles");
    }

    /// A two-vertex ring (degenerate) produces no triangles.
    #[test]
    fn triangulate_simple_two_vertices() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)];
        let tri = triangulate_simple(&ring);
        assert!(tri.is_empty(), "two-vertex ring must produce no triangles");
    }

    /// A ring with a NaN vertex produces no triangles.
    #[test]
    fn triangulate_simple_nan_vertex() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(f64::NAN, 4.0), Vec2::new(0.0, 4.0)];
        let tri = triangulate_simple(&ring);
        assert!(tri.is_empty(), "NaN vertex must produce no triangles");
    }

    /// A ring with an Inf vertex produces no triangles.
    #[test]
    fn triangulate_simple_inf_vertex() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(f64::INFINITY, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let tri = triangulate_simple(&ring);
        assert!(tri.is_empty(), "Inf vertex must produce no triangles");
    }

    /// All vertices at the same position (degenerate polygon) still produces
    /// a triangulation (triangles with zero area) without crashing.
    #[test]
    fn triangulate_simple_all_same_position() {
        let ring = vec![Vec2::new(1.0, 2.0), Vec2::new(1.0, 2.0), Vec2::new(1.0, 2.0)];
        let tri = triangulate_simple(&ring);
        assert!(tri.len() >= 1, "degenerate triangle must produce at least one triangle");
        // All triangles should reference valid indices.
        for t in &tri {
            assert!(t[0] < 3 && t[1] < 3 && t[2] < 3);
        }
    }

    /// All vertices collinear (degenerate polygon with zero area) produces
    /// a triangulation without crashing.
    #[test]
    fn triangulate_simple_all_collinear() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0)];
        let tri = triangulate_simple(&ring);
        // A 4-vertex polygon should produce 2 triangles (n-2), even if degenerate.
        assert!(tri.len() >= 1, "collinear polygon must produce at least one triangle");
        for t in &tri {
            assert!(t[0] < 4 && t[1] < 4 && t[2] < 4);
        }
    }

    /// Huge coordinates are handled without overflow or loss of precision.
    #[test]
    fn triangulate_simple_huge_coordinates() {
        let s = 1e6;
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(s, 0.0), Vec2::new(s, s), Vec2::new(0.0, s)];
        let tri = triangulate_simple(&ring);
        assert_eq!(tri.len(), 2, "huge square must triangulate to 2 triangles");
        // Check total area.
        let mut total_area = 0.0;
        for t in &tri {
            let ax = ring[t[0] as usize].x;
            let ay = ring[t[0] as usize].y;
            let bx = ring[t[1] as usize].x;
            let by = ring[t[1] as usize].y;
            let cx = ring[t[2] as usize].x;
            let cy = ring[t[2] as usize].y;
            let signed = (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by)) / 2.0;
            total_area += signed.abs();
        }
        assert!((total_area - s * s).abs() < 1e-6 * s * s, "area {total_area} not within 1e-6 of {s}^2");
    }

    /// A triangle with one duplicate vertex (4 vertices, 3 distinct positions)
    /// triangulates correctly with the correct area.
    #[test]
    fn triangulate_simple_triangle_with_duplicate_vertex() {
        // Triangle (0,0),(4,0),(2,3) with the first vertex repeated at the end.
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(2.0, 3.0), Vec2::new(0.0, 0.0)];
        let tri = triangulate_simple(&ring);
        assert!(tri.len() >= 1, "triangle with duplicate must produce at least one triangle");
        let mut total_area = 0.0;
        for t in &tri {
            let ax = ring[t[0] as usize].x;
            let ay = ring[t[0] as usize].y;
            let bx = ring[t[1] as usize].x;
            let by = ring[t[1] as usize].y;
            let cx = ring[t[2] as usize].x;
            let cy = ring[t[2] as usize].y;
            let signed = (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by)) / 2.0;
            total_area += signed.abs();
        }
        // Triangle area = 0.5 * base * height = 0.5 * 4 * 3 = 6.
        assert!((total_area - 6.0).abs() < 1e-6, "area {total_area} not within 1e-6 of 6.0");
    }

    /// A very thin (sliver) polygon triangulates correctly.
    #[test]
    fn triangulate_simple_sliver_polygon() {
        // A very thin rectangle: (0,0), (10,0), (10,1e-6), (0,1e-6).
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 1e-6), Vec2::new(0.0, 1e-6)];
        let tri = triangulate_simple(&ring);
        assert_eq!(tri.len(), 2, "sliver must triangulate to 2 triangles");
        let mut total_area = 0.0;
        for t in &tri {
            let ax = ring[t[0] as usize].x;
            let ay = ring[t[0] as usize].y;
            let bx = ring[t[1] as usize].x;
            let by = ring[t[1] as usize].y;
            let cx = ring[t[2] as usize].x;
            let cy = ring[t[2] as usize].y;
            let signed = (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by)) / 2.0;
            total_area += signed.abs();
        }
        assert!((total_area - 1e-5).abs() < 1e-12, "sliver area {total_area} not within 1e-12 of 1e-5");
    }

    /// A ring with many duplicate positions (each vertex repeated) triangulates
    /// correctly with the correct area.
    #[test]
    fn triangulate_simple_many_duplicate_positions() {
        // Square with each vertex repeated: (0,0),(0,0),(4,0),(4,0),(4,4),(4,4),(0,4),(0,4)
        let ring = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 4.0),
            Vec2::new(4.0, 4.0),
            Vec2::new(0.0, 4.0),
            Vec2::new(0.0, 4.0),
        ];
        let tri = triangulate_simple(&ring);
        assert!(tri.len() >= 2, "square with duplicates must produce at least 2 triangles");
        let mut total_area = 0.0;
        for t in &tri {
            let ax = ring[t[0] as usize].x;
            let ay = ring[t[0] as usize].y;
            let bx = ring[t[1] as usize].x;
            let by = ring[t[1] as usize].y;
            let cx = ring[t[2] as usize].x;
            let cy = ring[t[2] as usize].y;
            let signed = (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by)) / 2.0;
            total_area += signed.abs();
        }
        assert!((total_area - 16.0).abs() < 1e-6, "area {total_area} not within 1e-6 of 16.0");
    }

    /// The four side faces of a square prism each carry a horizontal unit normal
    /// pointing away from the prism centre (0, ±1, 0) or (±1, 0, 0).
    #[test]
    fn side_faces_carry_their_own_outward_normals() {
        let ring = square_ring();
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, 2.5);
        let (cx, cy, cz) = (4.0f32, 4.0f32, 1.25f32);
        for (i, p) in mesh.positions.iter().enumerate() {
            let [x, y, z] = p;
            let [nx, ny, nz] = mesh.normals[i];
            // Skip cap vertices: they carry their own +/-Z normals and live on
            // the same boundary positions as the side-face vertices.
            if (z - 0.0).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            if (z - 2.5f32).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            assert!(nx.is_finite() && ny.is_finite() && nz.is_finite());
            assert!((nz).abs() < 1e-9, "side-face vertex {i} at ({x}, {y}, {z}) carries non-horizontal normal ({nx}, {ny}, {nz})");
            let dot = (x - cx) * nx + (y - cy) * ny;
            assert!(dot > -1e-6, "normal at side vertex {i} points inward: dot={dot}");
        }
        // The south face (y = 3) must have normal (0, -1, 0); the north face (y = 5)
        // (0, 1, 0); the west face (x = 3) (-1, 0, 0); the east face (x = 5) (1, 0, 0).
        //
        // Each corner position is shared by a cap vertex (±Z normal) and by the
        // two adjacent side-face vertices (horizontal normals), so the lookup must
        // pick a vertex whose normal is horizontal *and* points the expected way.
        let find_side_normal = |px: f32, py: f32, pz: f32, ex: f32, ey: f32| -> bool {
            let pos: [f32; 3] = [px, py, pz];
            for (i, p) in mesh.positions.iter().enumerate() {
                if p == &pos && mesh.normals[i][2].abs() < 1e-9 && (mesh.normals[i][0] - ex).abs() < 1e-6 && (mesh.normals[i][1] - ey).abs() < 1e-6 {
                    return true;
                }
            }
            false
        };
        assert!(find_side_normal(3.0, 3.0, 0.0, 0.0, -1.0), "south side (3,3,0) normal (0,-1,0) missing");
        assert!(find_side_normal(5.0, 3.0, 0.0, 0.0, -1.0), "south side (5,3,0) normal (0,-1,0) missing");
        assert!(find_side_normal(5.0, 5.0, 0.0, 0.0, 1.0), "north side (5,5,0) normal (0,1,0) missing");
        assert!(find_side_normal(3.0, 5.0, 0.0, 0.0, 1.0), "north side (3,5,0) normal (0,1,0) missing");
        assert!(find_side_normal(3.0, 5.0, 0.0, -1.0, 0.0), "west side (3,5,0) normal (-1,0,0) missing");
        assert!(find_side_normal(3.0, 3.0, 0.0, -1.0, 0.0), "west side (3,3,0) normal (-1,0,0) missing");
        assert!(find_side_normal(5.0, 5.0, 0.0, 1.0, 0.0), "east side (5,5,0) normal (1,0,0) missing");
        assert!(find_side_normal(5.0, 3.0, 0.0, 1.0, 0.0), "east side (5,3,0) normal (1,0,0) missing");
    }

    /// Every side-face vertex normal must be a unit vector.
    #[test]
    fn side_face_normals_are_unit_length() {
        let ring = square_ring();
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, 2.5);
        for (i, p) in mesh.positions.iter().enumerate() {
            let [x, y, z] = p;
            let [nx, ny, nz] = mesh.normals[i];
            // Skip cap vertices: they carry their own +/-Z normals.
            if (z - 0.0).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            if (z - 2.5f32).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            assert!((len - 1.0).abs() < 1e-6, "side-face vertex {i} at ({x}, {y}, {z}) normal is not unit length: ({nx}, {ny}, {nz}) len={len}");
        }
    }

    /// Side-face normals must be horizontal and outward on a rotated (non-axis-aligned) ring.
    #[test]
    fn side_faces_carry_their_own_outward_normals_on_rotated_ring() {
        // A square ring rotated 45 degrees about the origin.
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(2.828, 2.828), Vec2::new(0.0, 5.656), Vec2::new(-2.828, 2.828)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, 2.5);
        let (cx, cy) = (0.0f32, 2.828f32);
        for (i, p) in mesh.positions.iter().enumerate() {
            let [x, y, z] = p;
            let [nx, ny, nz] = mesh.normals[i];
            // Skip cap vertices.
            if (z - 0.0).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            if (z - 2.5f32).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            assert!((nz).abs() < 1e-9, "side-face vertex {i} at ({x}, {y}, {z}) carries non-horizontal normal ({nx}, {ny}, {nz})");
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            assert!((len - 1.0).abs() < 1e-6, "side-face vertex {i} normal is not unit length: ({nx}, {ny}, {nz}) len={len}");
            let dot = (x - cx) * nx + (y - cy) * ny;
            assert!(dot > -1e-6, "normal at side vertex {i} points inward: dot={dot}");
        }
    }

    /// Side-face normals must be horizontal and unit length on a concave ring.
    #[test]
    fn side_faces_carry_their_own_outward_normals_on_concave_ring() {
        let ring = concave_ring();
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, 2.5);
        for (i, p) in mesh.positions.iter().enumerate() {
            let [x, y, z] = p;
            let [nx, ny, nz] = mesh.normals[i];
            // Skip cap vertices.
            if (z - 0.0).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            if (z - 2.5f32).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            assert!((nz).abs() < 1e-9, "side-face vertex {i} at ({x}, {y}, {z}) carries non-horizontal normal ({nx}, {ny}, {nz})");
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            assert!((len - 1.0).abs() < 1e-6, "side-face vertex {i} normal is not unit length: ({nx}, {ny}, {nz}) len={len}");
        }
    }

    /// Side-face normals must be horizontal and unit length on a ring with a hole.
    #[test]
    fn side_faces_carry_their_own_outward_normals_on_ring_with_hole() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        for (i, p) in mesh.positions.iter().enumerate() {
            let [x, y, z] = p;
            let [nx, ny, nz] = mesh.normals[i];
            // Skip cap vertices.
            if (z - 0.0).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            if (z - 2.5f32).abs() < 1e-9 && mesh.normals[i][2].abs() > 0.5 {
                continue;
            }
            assert!((nz).abs() < 1e-9, "side-face vertex {i} at ({x}, {y}, {z}) carries non-horizontal normal ({nx}, {ny}, {nz})");
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            assert!((len - 1.0).abs() < 1e-6, "side-face vertex {i} normal is not unit length: ({nx}, {ny}, {nz}) len={len}");
        }
    }

    /// `is_manifold` welds vertices by position, so a prism that emits a
    /// duplicate vertex per face (caps and sides share the corner in space but
    /// not an index) is still manifold, while a mesh missing a triangle is not.
    #[test]
    fn is_manifold_welds_vertices_by_position() {
        let ring = square_ring();
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism(&ring, 0.0, 2.5);
        // The square prism now has duplicated vertices per face (caps and sides
        // share corners in space but not index), yet is still a closed 2-manifold.
        assert!(mesh.is_manifold(), "square prism with duplicated vertices must be manifold");
        // Remove one full triangle (drop three indices) → three boundary edges
        // with no reverse partner → not manifold.
        let mut broken = mesh.clone();
        assert!(broken.indices.len() >= 3, "must have at least one triangle to drop");
        broken.indices.pop();
        broken.indices.pop();
        broken.indices.pop();
        assert!(!broken.is_manifold(), "prism missing a triangle must not be manifold");
    }

    /// For every triangle, the geometric normal (cross product of its edges)
    /// agrees in direction with each stored vertex normal (positive dot product).
    /// Verified on both a simple square ring and a ring with a hole, and for a
    /// concave ring.
    #[test]
    fn normals_face_outwards_by_geometric_normal() {
        let check = |mesh: Mesh| {
            for tri in mesh.indices.chunks(3) {
                let (a, b, c) = (tri[0], tri[1], tri[2]);
                let pa = mesh.positions[a as usize];
                let pb = mesh.positions[b as usize];
                let pc = mesh.positions[c as usize];
                let eg1 = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
                let eg2 = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
                let geom = [eg1[1] * eg2[2] - eg1[2] * eg2[1], eg1[2] * eg2[0] - eg1[0] * eg2[2], eg1[0] * eg2[1] - eg1[1] * eg2[0]];
                for v in [a, b, c] {
                    let vn = mesh.normals[v as usize];
                    let dot = geom[0] * vn[0] + geom[1] * vn[1] + geom[2] * vn[2];
                    assert!(dot > -1e-6, "geometric normal disagrees with stored vertex normal at index {v}");
                }
            }
        };
        let ring = square_ring();
        let mut m1 = Mesh::new("wall", ArchId(1));
        m1.push_prism(&ring, 0.0, 2.5);
        check(m1);
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)];
        let mut m2 = Mesh::new("wall", ArchId(1));
        m2.push_prism_with_holes(&ring, &[hole], 0.0, 2.5);
        check(m2);
        check(mesh_with_concave());
    }

    #[test]
    fn push_prism_with_holes_nan_z0_produces_no_geometry() {
        let outer = square_ring();
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[], f64::NAN, 2.5);
        assert!(mesh.positions.is_empty(), "NaN z0 must yield no positions");
        assert!(mesh.indices.is_empty(), "NaN z0 must yield no indices");
    }

    #[test]
    fn push_prism_with_holes_inf_z1_produces_no_geometry() {
        let outer = square_ring();
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[], 0.0, f64::INFINITY);
        assert!(mesh.positions.is_empty(), "Inf z1 must yield no positions");
        assert!(mesh.indices.is_empty(), "Inf z1 must yield no indices");
    }

    #[test]
    fn is_manifold_empty_mesh() {
        let mesh = Mesh::new("wall", ArchId(1));
        assert!(mesh.is_manifold(), "empty mesh must be manifold");
    }

    #[test]
    fn is_manifold_single_triangle() {
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.positions.push([0.0, 0.0, 0.0]);
        mesh.positions.push([1.0, 0.0, 0.0]);
        mesh.positions.push([0.0, 1.0, 0.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.normals.push([0.0, 0.0, 1.0]);
        mesh.uvs.push([0.0, 0.0]);
        mesh.uvs.push([1.0, 0.0]);
        mesh.uvs.push([0.0, 1.0]);
        mesh.indices.extend([0, 1, 2]);
        assert!(!mesh.is_manifold(), "single triangle must not be manifold (open boundary)");
    }

    #[test]
    fn push_prism_with_holes_cw_outer_ring() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(0.0, 4.0), Vec2::new(4.0, 4.0), Vec2::new(4.0, 0.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[], 0.0, 2.5);
        assert!(mesh.triangle_count() > 0, "CW outer must produce geometry");
        let area = top_cap_area(&mesh);
        assert!((area - 16.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 16.0");
    }

    #[test]
    fn push_prism_with_holes_cw_hole() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let hole = vec![Vec2::new(1.0, 1.0), Vec2::new(1.0, 2.0), Vec2::new(2.0, 2.0), Vec2::new(2.0, 1.0)];
        let mut mesh = Mesh::new("wall", ArchId(1));
        mesh.push_prism_with_holes(&outer, &[hole], 0.0, 2.5);
        let area = top_cap_area(&mesh);
        assert!((area - 15.0).abs() < 1e-6, "cap area {area} not within 1e-6 of 15.0");
    }

    /// Small helper building a mesh from a concave ring (for the geometric-normal
    /// outward test on non-convex geometry).
    fn mesh_with_concave() -> Mesh {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(1.5, 1.5), Vec2::new(0.0, 4.0)];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&ring, 0.0, 2.5);
        m
    }

    /// Reversing the winding of the same ring must produce an identical mesh:
    /// `push_prism` normalises a CW ring to CCW before any vertex is emitted, so
    /// a CW ring and its CCW reversal feed the identical input to the rest of the
    /// function and must emit bit-identical geometry. Pins the determinism of the
    /// single-`triangulate` p2 change across both winding directions.
    #[test]
    fn push_prism_cw_and_ccw_reversed_rings_produce_identical_meshes() {
        let ccw = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(1.0, 3.0), Vec2::new(0.0, 4.0)];
        let cw: Vec<Vec2> = ccw.iter().rev().cloned().collect();
        let mut m_a = Mesh::new("wall", ArchId(1));
        m_a.push_prism(&cw, 0.0, 2.5);
        let mut m_b = Mesh::new("wall", ArchId(1));
        m_b.push_prism(&ccw, 0.0, 2.5);
        assert_eq!(m_a.positions, m_b.positions, "CW and reversed-CCW rings must emit the same positions");
        assert_eq!(m_a.normals, m_b.normals, "CW and reversed-CCW rings must emit the same normals");
        assert_eq!(m_a.uvs, m_b.uvs, "CW and reversed-CCW rings must emit the same uvs");
        assert_eq!(m_a.indices, m_b.indices, "CW and reversed-CCW rings must emit the same indices");
        assert!(m_a.is_manifold(), "CW-normalised ring must be a closed manifold");
        assert!(m_b.is_manifold(), "CCW ring must be a closed manifold");
    }

    /// A concave (reflex) ring must still yield a closed 2-manifold: the caps
    /// share one `triangulate(&ring)` result and every side quad shares its ring
    /// edge with exactly one cap triangle, so the position-based edge pairing in
    /// `is_manifold` closes up. A 5-gon gives 2 caps × 3 triangles + 5 side quads
    /// × 2 triangles = 16 triangles.
    #[test]
    fn push_prism_concave_ring_is_manifold() {
        let ring = concave_ring();
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&ring, 0.0, 2.5);
        assert!(m.is_manifold(), "concave ring prism must be a closed manifold");
        assert_eq!(m.triangle_count(), 16, "expected 16 triangles for a 5-gon prism, got {}", m.triangle_count());
    }

    /// A non-finite vertex in the ring (like a non-finite `z0`/`z1`) is rejected
    /// before any vertex is emitted, so a direct caller never observes NaN geometry.
    #[test]
    fn push_prism_nan_vertex_in_ring_emits_nothing() {
        let mut ring = square_ring();
        ring[1].y = f64::NAN;
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&ring, 0.0, 2.5);
        assert!(m.positions.is_empty(), "NaN ring vertex must emit no positions");
        assert!(m.normals.is_empty(), "NaN ring vertex must emit no normals");
        assert!(m.uvs.is_empty(), "NaN ring vertex must emit no uvs");
        assert!(m.indices.is_empty(), "NaN ring vertex must emit no indices");
        assert!(m.is_manifold(), "empty mesh must remain a closed manifold");
    }

    /// Huge ring coordinates must be emitted as finite f32 and still form a
    /// closed 2-manifold (the position-key quantisation uses i64, so a 1e6 m
    /// scale is safely representable).
    #[test]
    fn push_prism_huge_coordinates_is_manifold() {
        let s = 1e6;
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(s, 0.0), Vec2::new(s, s), Vec2::new(0.0, s)];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&ring, 0.0, 1e5);
        for p in &m.positions {
            assert!(p[0].is_finite() && p[1].is_finite() && p[2].is_finite(), "huge ring must emit only finite vertices: {:?}", p);
        }
        assert!(m.is_manifold(), "1e6 m square prism must be a closed manifold");
        assert_eq!(m.triangle_count(), 12, "expected 12 triangles for a 4-gon prism, got {}", m.triangle_count());
    }

    #[test]
    fn push_prism_rejects_empty_ring() {
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&[], 0.0, 2.5);
        assert!(m.positions.is_empty(), "empty ring must emit no positions");
        assert!(m.indices.is_empty(), "empty ring must emit no indices");
    }

    #[test]
    fn push_prism_rejects_two_vertex_ring() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&ring, 0.0, 2.5);
        assert!(m.positions.is_empty(), "2-vertex ring must emit no positions");
        assert!(m.indices.is_empty(), "2-vertex ring must emit no indices");
    }

    #[test]
    fn push_prism_rejects_collinear_ring() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0)];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&ring, 0.0, 2.5);
        assert!(m.positions.is_empty(), "collinear ring must emit no positions");
        assert!(m.indices.is_empty(), "collinear ring must emit no indices");
    }

    #[test]
    fn push_prism_rejects_nan_in_ring() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, f64::NAN), Vec2::new(2.0, 1.0)];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&ring, 0.0, 2.5);
        assert!(m.positions.is_empty(), "ring with NaN must emit no positions");
        assert!(m.indices.is_empty(), "ring with NaN must emit no indices");
    }

    #[test]
    fn push_prism_rejects_inf_in_ring() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(f64::INFINITY, 1.0), Vec2::new(2.0, 1.0)];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism(&ring, 0.0, 2.5);
        assert!(m.positions.is_empty(), "ring with Inf must emit no positions");
        assert!(m.indices.is_empty(), "ring with Inf must emit no indices");
    }

    #[test]
    fn push_prism_with_holes_rejects_empty_outer() {
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism_with_holes(&[], &[], 0.0, 2.5);
        assert!(m.positions.is_empty(), "empty outer must emit no positions");
    }

    #[test]
    fn push_prism_with_holes_rejects_two_vertex_outer() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism_with_holes(&outer, &[], 0.0, 2.5);
        assert!(m.positions.is_empty(), "2-vertex outer must emit no positions");
    }

    #[test]
    fn push_prism_with_holes_rejects_nan_in_outer() {
        let outer = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, f64::NAN), Vec2::new(2.0, 1.0)];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism_with_holes(&outer, &[], 0.0, 2.5);
        assert!(m.positions.is_empty(), "outer with NaN must emit no positions");
    }

    #[test]
    fn push_prism_with_holes_ignores_empty_hole() {
        let outer = square_ring();
        let holes = vec![vec![]];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism_with_holes(&outer, &holes, 0.0, 2.5);
        assert!(!m.positions.is_empty(), "empty hole should be ignored, not fail the build");
        assert!(m.is_manifold(), "prism with empty hole must be manifold");
    }

    #[test]
    fn push_prism_with_holes_ignores_two_vertex_hole() {
        let outer = square_ring();
        let holes = vec![vec![Vec2::new(3.5, 3.5), Vec2::new(4.5, 3.5)]];
        let mut m = Mesh::new("wall", ArchId(1));
        m.push_prism_with_holes(&outer, &holes, 0.0, 2.5);
        assert!(!m.positions.is_empty(), "2-vertex hole should be ignored");
        assert!(m.is_manifold(), "prism with 2-vertex hole must be manifold");
    }
}
