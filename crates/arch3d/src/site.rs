//! The site in 3D (phase 9): the terrain solid, draped roads, driveways and sidewalks, and the
//! spans of retaining walls. Plants are in [`crate::plant`].
//!
//! Materials: the terrain solid is `"terrain"`; a path is `"path-{kind}-{material}"` (e.g.
//! `"path-driveway-concrete"`), its mesh `object` being the modifier id; plants are
//! `"plant-crown"` / `"plant-trunk"` with the plant id. `probe::part_of` maps them to the parts
//! `terrain`, `path` and `plant`, and `io::glb` names their nodes `terrain`, `{kind}-tm{id}` and
//! `plant-pl{id}` / `plant-pl{id}-trunk`.

use std::collections::HashMap;

use crate::Mesh;
use cadcraft_arch::terrain::mesh::{SiteMesh, site_mesh};
use cadcraft_arch::terrain::surface::SiteSurface;
use cadcraft_doc::arch::{ArchId, ArchModel, MAX_RING_POINTS, ModifierKind, Surface, TERRAIN_SKIRT, Wall};
use cadcraft_geom::{Vec2, Vec3, point_in_polygon};

/// Everything the site adds to a scene.
#[derive(Clone, Debug, Default)]
pub struct SiteMeshes {
    pub meshes: Vec<Mesh>,
    /// 1 when the terrain solid was built.
    pub terrain: usize,
    pub paths: usize,
    pub plants: usize,
}

/// Whether a mesh material belongs to the site (never reused by `build_dirty`).
pub fn is_site_material(material: &str) -> bool {
    is_terrain_material(material) || is_path_material(material) || material.starts_with("plant-")
}

/// Whether a mesh material is the terrain's, painted or not.
pub fn is_terrain_material(material: &str) -> bool {
    material == "terrain" || material == "paint:terrain/t0"
}

/// Whether a mesh material is a path's, painted or not.
pub fn is_path_material(material: &str) -> bool {
    material.starts_with("path-") || material.starts_with("paint:terrain/tm")
}

/// The linear colour of the unpainted terrain.
pub const GRASS: [f32; 3] = [0.33, 0.45, 0.22];

/// What a path can be made of by name; any other material is a paint on it.
pub const PATH_MATERIALS: [&str; 6] = ["asphalt", "concrete", "gravel", "pavers", "brick", "mulch"];

/// The linear colour of an unpainted path of `material`.
pub fn path_colour(material: &str) -> [f32; 3] {
    match material {
        "asphalt" => [0.18, 0.18, 0.19],
        "concrete" => [0.62, 0.61, 0.58],
        "gravel" => [0.52, 0.48, 0.42],
        "pavers" => [0.55, 0.40, 0.32],
        "brick" => [0.55, 0.27, 0.20],
        "mulch" => [0.13, 0.07, 0.04],
        _ => [0.50, 0.50, 0.50],
    }
}

const HORIZON_RADIUS: f64 = 0.95 * crate::camera::FAR_PLANE;

/// How far past the terrain's box the rings of a painted horizon reach (metres).
const HORIZON_RINGS: [f64; 3] = [40.0, 200.0, 1000.0];

/// A flat slab outside the site's boundary at the mean edge elevation.
///
/// The slab is deliberately kept in [`Scene3d::horizon`] rather than in `meshes` so it does not
/// distort the scene bounds, shadow receiver bounds, or camera framing.
pub fn horizon_mesh(model: &ArchModel) -> Option<Mesh> {
    let terrain = model.terrain.as_ref()?;
    if terrain.boundary.len() < 3 {
        return None;
    }
    let surf = SiteSurface::new(model).ok()?;
    let mean = surf.mean_edge_elevation()?;
    let mut centroid = Vec2::new(0.0, 0.0);
    for &p in &terrain.boundary {
        centroid += p;
    }
    let n = terrain.boundary.len() as f64;
    if !n.is_finite() || n <= 0.0 {
        return None;
    }
    centroid = centroid * (1.0 / n);
    // The ring must contain the boundary and reach at least HORIZON_RADIUS from the centroid.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &p in &terrain.boundary {
        if p.x < min_x {
            min_x = p.x;
        }
        if p.x > max_x {
            max_x = p.x;
        }
        if p.y < min_y {
            min_y = p.y;
        }
        if p.y > max_y {
            max_y = p.y;
        }
    }
    // The outer ring must be strictly larger than the boundary so the prism has area.
    let half_x = (max_x - centroid.x).abs().max(centroid.x - min_x).max(HORIZON_RADIUS) + 1.0;
    let half_y = (max_y - centroid.y).abs().max(centroid.y - min_y).max(HORIZON_RADIUS) + 1.0;
    let ring = vec![
        Vec2::new(centroid.x - half_x, centroid.y - half_y),
        Vec2::new(centroid.x + half_x, centroid.y - half_y),
        Vec2::new(centroid.x + half_x, centroid.y + half_y),
        Vec2::new(centroid.x - half_x, centroid.y + half_y),
    ];
    let z0 = mean - TERRAIN_SKIRT;
    let z1 = mean;
    let mut mesh = Mesh::new("terrain", ArchId(0));
    mesh.push_prism_with_holes(&ring, &[terrain.boundary.clone()], z0, z1);
    if mesh.positions.is_empty() {
        return None;
    }
    mesh.level_elevation = mean;
    if model.paints.contains_key(&Surface::Terrain.key()) {
        let ring_at = |margin: f64| {
            let (lo, hi) = (Vec2::new(min_x - margin, min_y - margin), Vec2::new(max_x + margin, max_y + margin));
            let inside = hi.x - lo.x < 2.0 * half_x && hi.y - lo.y < 2.0 * half_y;
            inside.then(|| vec![lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)])
        };
        let rings = HORIZON_RINGS.into_iter().filter_map(ring_at).chain([ring]).collect();
        mesh = crate::paint::painted_horizon(model, in_rings(&mesh, terrain.boundary.clone(), rings, (z0, z1)));
    }
    Some(mesh)
}

/// The slab `mesh` around `hole` with its top cut into `rings`, each around the one before: a picture on
/// triangles of kilometres would swim beside the site.
fn in_rings(mesh: &Mesh, mut hole: Vec<Vec2>, rings: Vec<Vec<Vec2>>, (z0, z1): (f64, f64)) -> Mesh {
    let mut out = Mesh { positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), indices: Vec::new(), ..mesh.clone() };
    add_faces(&mut out, mesh, |up| up <= 0.9);
    for ring in rings {
        let mut part = Mesh::new("terrain", ArchId(0));
        part.push_prism_with_holes(&ring, &[hole], z0, z1);
        add_faces(&mut out, &part, |up| up > 0.9);
        hole = ring;
    }
    out
}

/// Add the faces of `part` to `mesh` whose normals rise as `takes` says.
fn add_faces(mesh: &mut Mesh, part: &Mesh, takes: impl Fn(f32) -> bool) {
    let taken = |t: &&[u32]| t.iter().all(|i| part.normals.get(*i as usize).is_some_and(|n| takes(n[2])));
    let base = mesh.positions.len() as u32;
    mesh.positions.extend(&part.positions);
    mesh.normals.extend(&part.normals);
    mesh.uvs.extend(&part.uvs);
    mesh.indices.extend(part.indices.chunks_exact(3).filter(taken).flatten().map(|i| base + i));
}

/// The site's meshes: the terrain solid and its paths (`p9-arch3d-terrain-solid`) plus the
/// plants (`crate::plant::plant_meshes`).
pub fn site_meshes(model: &ArchModel) -> SiteMeshes {
    let plants = crate::plant::plant_meshes(model);
    // A tree is a crown and a trunk: count the plants, not their meshes.
    let n = plants.iter().map(|m| m.object).collect::<std::collections::BTreeSet<_>>().len();
    let mut out = SiteMeshes { meshes: Vec::new(), terrain: 0, paths: 0, plants: n };
    if let Some((terrain, paths)) = terrain_and_paths(model) {
        out.terrain = 1;
        out.paths = paths.len();
        out.meshes.push(terrain);
        out.meshes.extend(paths);
    }
    out.meshes.extend(plants);
    out
}

/// Two levels closer than this at one vertex are the same level.
const LEVEL_EPS: f64 = 1e-7;
/// Corner elevations differing by more than this on an edge make a step.
const STEP_EPS: f64 = 1e-9;

/// Why the model's terrain cannot be drawn, for the user; `None` when it can or there is none.
/// [`site_meshes`] then has no ground and no paths.
pub fn terrain_fault(model: &ArchModel) -> Option<String> {
    model.terrain.as_ref()?;
    let why = ground(model).err()?;
    Some(format!("The terrain is not drawn: {why}."))
}

/// The site's surface mesh and its solid.
fn ground(model: &ArchModel) -> Result<(SiteMesh, Mesh), String> {
    let surf = SiteSurface::new(model).map_err(|e| e.to_string())?;
    let mesh = site_mesh(&surf).map_err(|e| e.to_string())?;
    let solid = terrain_solid(&mesh).ok_or("it has no surface")?;
    Ok((mesh, solid))
}

fn terrain_and_paths(model: &ArchModel) -> Option<(Mesh, Vec<Mesh>)> {
    let terrain_data = model.terrain.as_ref()?;
    let (mesh, terrain) = ground(model).ok()?;
    let mut paths = Vec::new();
    // Where paths cross, the later one lies there and the earlier one stops at it.
    let mut covered = vec![false; mesh.triangles.len()];
    for m in terrain_data.modifiers.iter().rev() {
        if let ModifierKind::Path { kind, polygon, thickness, material } = &m.kind
            && let Some(p) = path_mesh(&mesh, polygon, *thickness, &format!("path-{}-{}", kind.name(), material), m.id, &mut covered)
        {
            paths.push(p);
        }
    }
    paths.reverse();
    Some((terrain, paths))
}

/// The distinct elevations present at each mesh vertex (sorted, merged within `LEVEL_EPS`), so
/// walls can be split at them and every vertical segment is shared by exactly two faces.
struct Levels(Vec<Vec<f64>>);

impl Levels {
    fn new(vertices: usize, samples: impl Iterator<Item = (usize, f64)>) -> Levels {
        let mut per: Vec<Vec<f64>> = vec![Vec::new(); vertices];
        for (v, z) in samples {
            if let Some(l) = per.get_mut(v) {
                l.push(z);
            }
        }
        for l in &mut per {
            l.sort_by(|a, b| a.total_cmp(b));
            let mut merged: Vec<f64> = Vec::with_capacity(l.len());
            for &z in l.iter() {
                if merged.last().is_none_or(|&m| z - m > LEVEL_EPS) {
                    merged.push(z);
                }
            }
            *l = merged;
        }
        Levels(per)
    }

    /// The canonical level at vertex `v` nearest `z`.
    fn snap(&self, v: usize, z: f64) -> f64 {
        let Some(l) = self.0.get(v) else { return z };
        l.iter().copied().min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs())).unwrap_or(z)
    }

    /// The levels at `v` from `from` to `to` inclusive, in that order.
    fn chain(&self, v: usize, from: f64, to: f64) -> Vec<f64> {
        let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
        let mut c: Vec<f64> =
            self.0.get(v).map(|l| l.iter().copied().filter(|z| *z >= lo - LEVEL_EPS && *z <= hi + LEVEL_EPS).collect()).unwrap_or_default();
        if c.is_empty() {
            c = vec![lo, hi];
        }
        if from > to {
            c.reverse();
        }
        c
    }
}

/// Append one flat-shaded triangle; with `hint` the winding is flipped to face that way.
fn tri(mesh: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, hint: Option<Vec3>) {
    let n = (b - a).cross(c - a);
    let (b, c, n) = match hint {
        Some(h) if n.dot(h) < 0.0 => (c, b, Vec3::new(-n.x, -n.y, -n.z)),
        _ => (b, c, n),
    };
    let len = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
    let n = if len > 1e-30 { Vec3::new(n.x / len, n.y / len, n.z / len) } else { Vec3::new(0.0, 0.0, 1.0) };
    let base = mesh.positions.len() as u32;
    for p in [a, b, c] {
        mesh.positions.push([p.x as f32, p.y as f32, p.z as f32]);
        mesh.normals.push([n.x as f32, n.y as f32, n.z as f32]);
        let uv = if n.z.abs() > 0.5 {
            [p.x, p.y]
        } else if n.x.abs() > n.y.abs() {
            [p.y, p.z]
        } else {
            [p.x, p.z]
        };
        mesh.uvs.push([uv[0] as f32, uv[1] as f32]);
    }
    mesh.indices.extend([base, base + 1, base + 2]);
}

/// A vertical wall between two vertices, spanning `za` at `a` and `zb` at `b`, split at every
/// level of each vertex and facing `hint` (a horizontal direction).
fn wall(mesh: &mut Mesh, lv: &Levels, (a, pa): (usize, Vec2), (b, pb): (usize, Vec2), za: (f64, f64), zb: (f64, f64), hint: Vec2) {
    let left = lv.chain(a, za.0, za.1);
    let right = lv.chain(b, zb.0, zb.1);
    let (p, q) = (left.len().saturating_sub(1), right.len().saturating_sub(1));
    if p == 0 && q == 0 {
        return;
    }
    let h = Some(Vec3::new(hint.x, hint.y, 0.0));
    let pt = |v: Vec2, z: f64| Vec3::new(v.x, v.y, z);
    let (mut i, mut j) = (0usize, 0usize);
    while i < p || j < q {
        let (Some(&l0), Some(&r0)) = (left.get(i), right.get(j)) else { return };
        if i < p && (j == q || (i + 1) * q <= (j + 1) * p) {
            let Some(&l1) = left.get(i + 1) else { return };
            tri(mesh, pt(pa, l0), pt(pb, r0), pt(pa, l1), h);
            i += 1;
        } else {
            let Some(&r1) = right.get(j + 1) else { return };
            tri(mesh, pt(pa, l0), pt(pb, r0), pt(pb, r1), h);
            j += 1;
        }
    }
}

type Tri = ([usize; 3], [f64; 3]);

/// Triangle `t` of the site mesh: corner indices and elevations; `None` when malformed.
fn corners(m: &SiteMesh, t: usize) -> Option<Tri> {
    let idx = *m.triangles.get(t)?;
    let z = *m.z.get(t)?;
    if idx.iter().any(|&i| xy(m, i).is_none()) || z.iter().any(|v| !v.is_finite()) {
        return None;
    }
    Some((idx, z))
}

fn xy(m: &SiteMesh, i: usize) -> Option<Vec2> {
    m.xy.get(i).copied().filter(|p| p.is_finite())
}

/// Right-hand (outward for a counter-clockwise ring) normal of `a -> b`.
fn right_of(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(b.y - a.y, a.x - b.x)
}

/// Directed edge `(a, b)` -> `(triangle, corner)`; `None` when an edge is used twice the same way.
fn directed_edges(tris: &[Tri]) -> Option<HashMap<(usize, usize), (usize, usize)>> {
    let mut directed = HashMap::new();
    for (t, (idx, _)) in tris.iter().enumerate() {
        for k in 0..3 {
            let a = *idx.get(k)?;
            let b = *idx.get((k + 1) % 3)?;
            if directed.insert((a, b), (t, k)).is_some() {
                return None;
            }
        }
    }
    Some(directed)
}

/// The terrain solid: top (with step walls), skirt and flat bottom.
fn terrain_solid(m: &SiteMesh) -> Option<Mesh> {
    if m.triangles.is_empty() || m.triangles.len() != m.z.len() {
        return None;
    }
    let z_b = m.lowest()? - TERRAIN_SKIRT;
    let tris: Vec<Tri> = (0..m.triangles.len()).map(|t| corners(m, t)).collect::<Option<_>>()?;
    let lv =
        Levels::new(m.xy.len(), tris.iter().flat_map(|(i, z)| i.iter().copied().zip(z.iter().copied())).chain((0..m.xy.len()).map(|v| (v, z_b))));
    let mut mesh = Mesh::new("terrain", ArchId(0));
    let directed = directed_edges(&tris)?;
    let mut boundary: HashMap<usize, usize> = HashMap::new();
    for (t, (idx, z)) in tris.iter().enumerate() {
        let mut top = [Vec3::default(); 3];
        for k in 0..3 {
            let v = *idx.get(k)?;
            let p = xy(m, v)?;
            *top.get_mut(k)? = Vec3::new(p.x, p.y, lv.snap(v, *z.get(k)?));
        }
        tri(&mut mesh, *top.first()?, *top.get(1)?, *top.get(2)?, Some(Vec3::new(0.0, 0.0, 1.0)));
        for k in 0..3 {
            let (a, b) = (*idx.get(k)?, *idx.get((k + 1) % 3)?);
            let (pa3, pb3) = (*top.get(k)?, *top.get((k + 1) % 3)?);
            let (pa, pb) = (Vec2::new(pa3.x, pa3.y), Vec2::new(pb3.x, pb3.y));
            match directed.get(&(b, a)) {
                None => {
                    if boundary.insert(a, b).is_some() {
                        return None;
                    }
                    wall(&mut mesh, &lv, (a, pa), (b, pb), (pa3.z, z_b), (pb3.z, z_b), right_of(pa, pb));
                }
                Some(&(u, m2)) if u > t => {
                    let (_, uz) = tris.get(u)?;
                    let zb2 = lv.snap(b, *uz.get(m2)?);
                    let za2 = lv.snap(a, *uz.get((m2 + 1) % 3)?);
                    if (pa3.z - za2).abs() > STEP_EPS || (pb3.z - zb2).abs() > STEP_EPS {
                        let toward_other = if (pa3.z - za2) + (pb3.z - zb2) > 0.0 { right_of(pa, pb) } else { right_of(pb, pa) };
                        wall(&mut mesh, &lv, (a, pa), (b, pb), (pa3.z, za2), (pb3.z, zb2), toward_other);
                    }
                }
                Some(_) => {}
            }
        }
    }
    // Bottom: the boundary loop at z_b, facing down.
    let first = *boundary.keys().min()?;
    let mut ring_ix = vec![first];
    let mut cur = *boundary.get(&first)?;
    while cur != first {
        if ring_ix.len() > boundary.len() {
            return None;
        }
        ring_ix.push(cur);
        cur = *boundary.get(&cur)?;
    }
    if ring_ix.len() != boundary.len() {
        return None;
    }
    let ring: Vec<Vec2> = ring_ix.iter().map(|&i| xy(m, i)).collect::<Option<_>>()?;
    let bottom = crate::mesh::triangulate_simple(&ring);
    if bottom.is_empty() {
        return None;
    }
    let down = Some(Vec3::new(0.0, 0.0, -1.0));
    for t in bottom {
        let p = |k: usize| -> Option<Vec3> {
            let r = ring.get(*t.get(k)? as usize)?;
            Some(Vec3::new(r.x, r.y, z_b))
        };
        tri(&mut mesh, p(0)?, p(1)?, p(2)?, down);
    }
    Some(mesh)
}

/// One path: the surface triangles inside `polygon` that are not `covered` by another, lifted by
/// `thickness`, with sides and an underside on the surface. Its triangles are then covered.
fn path_mesh(m: &SiteMesh, polygon: &[Vec2], thickness: f64, material: &str, id: u32, covered: &mut [bool]) -> Option<Mesh> {
    if !thickness.is_finite() || thickness <= 0.0 || polygon.len() < 3 || polygon.len() > MAX_RING_POINTS {
        return None;
    }
    if polygon.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let mut patch: Vec<Tri> = Vec::new();
    let mut own = Vec::new();
    for t in (0..m.triangles.len()).filter(|t| covered.get(*t) == Some(&false)) {
        let (idx, z) = corners(m, t)?;
        let (a, b, c) = (xy(m, *idx.first()?)?, xy(m, *idx.get(1)?)?, xy(m, *idx.get(2)?)?);
        let centroid = Vec2::new((a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0);
        if point_in_polygon(polygon, centroid) {
            patch.push((idx, z));
            own.push(t);
        }
    }
    if patch.is_empty() {
        return None;
    }
    let lv = Levels::new(
        m.xy.len(),
        patch.iter().flat_map(|(i, z)| i.iter().copied().zip(z.iter().copied())).flat_map(|(v, z)| [(v, z), (v, z + thickness)]),
    );
    let directed = directed_edges(&patch)?;
    let mut mesh = Mesh::new(material, ArchId(id));
    let up = Some(Vec3::new(0.0, 0.0, 1.0));
    let down = Some(Vec3::new(0.0, 0.0, -1.0));
    for (t, (idx, z)) in patch.iter().enumerate() {
        let mut lo = [Vec3::default(); 3];
        let mut top = [Vec3::default(); 3];
        for k in 0..3 {
            let v = *idx.get(k)?;
            let p = xy(m, v)?;
            let base = lv.snap(v, *z.get(k)?);
            *lo.get_mut(k)? = Vec3::new(p.x, p.y, base);
            *top.get_mut(k)? = Vec3::new(p.x, p.y, lv.snap(v, base + thickness));
        }
        tri(&mut mesh, *top.first()?, *top.get(1)?, *top.get(2)?, up);
        tri(&mut mesh, *lo.first()?, *lo.get(1)?, *lo.get(2)?, down);
        for k in 0..3 {
            let (a, b) = (*idx.get(k)?, *idx.get((k + 1) % 3)?);
            let (la, lb) = (*lo.get(k)?, *lo.get((k + 1) % 3)?);
            let (ta, tb) = (*top.get(k)?, *top.get((k + 1) % 3)?);
            let (pa, pb) = (Vec2::new(la.x, la.y), Vec2::new(lb.x, lb.y));
            match directed.get(&(b, a)) {
                None => wall(&mut mesh, &lv, (a, pa), (b, pb), (la.z, ta.z), (lb.z, tb.z), right_of(pa, pb)),
                Some(&(u, m2)) if u > t => {
                    let (_, uz) = patch.get(u)?;
                    let zb2 = lv.snap(b, *uz.get(m2)?);
                    let za2 = lv.snap(a, *uz.get((m2 + 1) % 3)?);
                    if (la.z - za2).abs() > STEP_EPS || (lb.z - zb2).abs() > STEP_EPS {
                        let (to_lower, to_higher) = if (la.z - za2) + (lb.z - zb2) > 0.0 {
                            (right_of(pa, pb), right_of(pb, pa))
                        } else {
                            (right_of(pb, pa), right_of(pa, pb))
                        };
                        let (ta2, tb2) = (lv.snap(a, za2 + thickness), lv.snap(b, zb2 + thickness));
                        wall(&mut mesh, &lv, (a, pa), (b, pb), (ta.z, ta2), (tb.z, tb2), to_lower);
                        wall(&mut mesh, &lv, (a, pa), (b, pb), (la.z, za2), (lb.z, zb2), to_higher);
                    }
                }
                Some(_) => {}
            }
        }
    }
    for t in own {
        if let Some(c) = covered.get_mut(t) {
            *c = true;
        }
    }
    Some(mesh)
}

/// `(base, top)` of a retaining wall from the ground on each side, or `None` (then the wall
/// keeps its level span).
pub fn retaining_span(model: &ArchModel, w: &Wall) -> Option<(f64, f64)> {
    cadcraft_arch::terrain::retaining::retaining_span(model, w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scene3d;
    use cadcraft_doc::arch::{PathKind, Terrain, TerrainModifier};

    /// Every named path material has its own colour, and mulch is a dark brown.
    #[test]
    fn no_path_material_is_drawn_in_the_grey_of_an_unknown_one() {
        let unknown = path_colour("nothing");
        for (i, name) in PATH_MATERIALS.iter().enumerate() {
            let c = path_colour(name);
            assert_ne!(c, unknown, "{name}");
            assert!(PATH_MATERIALS[..i].iter().all(|o| path_colour(o) != c), "{name}");
        }
        let [r, g, b] = path_colour(PathKind::Bed.default_material());
        assert!(r > g && g > b && r < 0.25, "{r} {g} {b}");
    }

    fn site() -> Terrain {
        Terrain {
            boundary: vec![Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0), Vec2::new(40.0, 30.0), Vec2::new(0.0, 30.0)],
            points: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 2.0), Vec3::new(40.0, 30.0, 2.0), Vec3::new(0.0, 30.0, 0.0)],
            pad: false,
            ..Default::default()
        }
    }

    fn model_with(modifiers: Vec<ModifierKind>) -> ArchModel {
        let mut t = site();
        for (i, kind) in modifiers.into_iter().enumerate() {
            t.modifiers.push(TerrainModifier { id: i as u32, kind });
        }
        ArchModel { terrain: Some(t), ..Default::default() }
    }

    fn scene(model: &ArchModel) -> Scene3d {
        Scene3d { meshes: site_meshes(model).meshes, ..Default::default() }
    }

    type Key = Vec<i64>;

    /// Every undirected edge (welded at 1e-6) is used exactly twice.
    fn closed(mesh: &Mesh) -> bool {
        let key = |i: u32| -> Key {
            let p = mesh.positions.get(i as usize).copied().unwrap_or([0.0; 3]);
            p.iter().map(|v| (f64::from(*v) * 1e6).round() as i64).collect()
        };
        let mut count: HashMap<(Key, Key), u32> = HashMap::new();
        for t in mesh.indices.chunks(3) {
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (key(t[i]), key(t[j]));
                let k = if a <= b { (a, b) } else { (b, a) };
                *count.entry(k).or_insert(0) += 1;
            }
        }
        !count.is_empty() && count.values().all(|&c| c == 2)
    }

    fn part(s: &Scene3d, x: f64, y: f64, z: f64) -> Option<String> {
        s.probe(Vec3::new(x, y, z)).map(|h| h.part)
    }

    #[test]
    fn horizon_slab_at_mean_edge_elevation_outside_boundary() {
        let model = model_with(Vec::new());
        let mesh = horizon_mesh(&model).unwrap();
        let mean = SiteSurface::new(&model).unwrap().mean_edge_elevation().unwrap();
        assert_eq!(mesh.material, "terrain");
        assert_eq!(mesh.object, ArchId(0));
        assert!((mesh.level_elevation - mean).abs() < 1e-6);
        let z = mesh.bounds();
        assert!((z.min[2] - (mean - TERRAIN_SKIRT)).abs() < 1e-6);
        assert!((z.max[2] - mean).abs() < 1e-6);
        assert!(z.min[0] < 0.0 && z.max[0] > 40.0);
        assert!(z.min[1] < 0.0 && z.max[1] > 30.0);
    }

    #[test]
    fn horizon_not_in_bounds_or_meshes_and_none_without_terrain() {
        let model = model_with(Vec::new());
        let scene = Scene3d::build(&model);
        assert!(scene.horizon.is_some());
        assert_eq!(scene.meshes.iter().filter(|m| m.material == "terrain").count(), 1);
        assert!(scene.bounds.min[0] > -1.0 && scene.bounds.max[0] < 41.0);
        assert!(scene.bounds.min[1] > -1.0 && scene.bounds.max[1] < 31.0);
        assert!(Scene3d::build(&ArchModel::default()).horizon.is_none());
    }

    #[test]
    fn terrain_solid_is_closed() {
        let model = model_with(Vec::new());
        let out = site_meshes(&model);
        assert_eq!((out.terrain, out.paths), (1, 0));
        let terrain = &out.meshes[0];
        assert_eq!(terrain.material, "terrain");
        assert!(closed(terrain));
        let s = scene(&model);
        assert_eq!(part(&s, 25.0, 12.0, 1.2).as_deref(), Some("terrain"));
        assert_eq!(part(&s, 25.0, 12.0, 1.3), None);
    }

    #[test]
    fn terrain_solid_skirt_reaches_one_metre_below() {
        let s = scene(&model_with(Vec::new()));
        assert_eq!(part(&s, 5.0, 5.0, -0.95).as_deref(), Some("terrain"));
        assert_eq!(part(&s, 5.0, 5.0, -1.05), None);
    }

    #[test]
    fn terrain_solid_closes_a_step() {
        let square = vec![Vec2::new(10.0, 10.0), Vec2::new(20.0, 10.0), Vec2::new(20.0, 20.0), Vec2::new(10.0, 20.0)];
        let model = model_with(vec![ModifierKind::Flat { polygon: square, elevation: 3.0, margin: 0.0 }]);
        let out = site_meshes(&model);
        assert_eq!(out.terrain, 1);
        assert!(closed(&out.meshes[0]));
        let s = scene(&model);
        assert!(part(&s, 15.0, 15.0, 2.9).is_some());
        assert_eq!(part(&s, 15.0, 15.0, 3.1), None);
    }

    #[test]
    fn paths_drape_on_the_surface_with_their_thickness() {
        let poly = vec![Vec2::new(18.5, 0.0), Vec2::new(21.5, 0.0), Vec2::new(21.5, 10.0), Vec2::new(18.5, 10.0)];
        let model = model_with(vec![ModifierKind::Path { kind: PathKind::Driveway, polygon: poly, thickness: 0.1, material: "concrete".into() }]);
        let out = site_meshes(&model);
        assert_eq!((out.terrain, out.paths), (1, 1));
        let path = &out.meshes[1];
        assert_eq!(path.material, "path-driveway-concrete");
        assert_eq!(path.object, ArchId(0));
        assert!(closed(path));
        let s = scene(&model);
        assert_eq!(part(&s, 20.0, 5.0, 1.05).as_deref(), Some("path"));
        assert_eq!(part(&s, 20.0, 5.0, 1.15), None);
    }

    #[test]
    fn no_terrain_builds_no_site_meshes() {
        let out = site_meshes(&ArchModel::default());
        assert!(out.meshes.is_empty());
        assert_eq!((out.terrain, out.paths, out.plants), (0, 0, 0));
    }

    #[test]
    fn plants_count_plants_not_their_meshes() {
        // A tree is a crown and a trunk: three trees are three plants (check 07's build3d `plants`).
        let plant = |id: u32, x: f64| cadcraft_doc::arch::Plant {
            id: ArchId(id),
            species: "Colorado Blue Spruce".into(),
            position: Vec2::new(x, 10.0),
            age: 15.0,
            ..Default::default()
        };
        let model = ArchModel { plants: vec![plant(0, 10.0), plant(1, 20.0), plant(2, 30.0)], ..Default::default() };
        let out = site_meshes(&model);
        assert_eq!(out.meshes.len(), 6, "crown and trunk each");
        assert_eq!(out.plants, 3);
    }

    #[test]
    fn horizon_mesh_none_on_nan_boundary() {
        let mut m = model_with(Vec::new());
        if let Some(t) = m.terrain.as_mut() {
            t.boundary[0].x = f64::NAN;
        }
        assert!(horizon_mesh(&m).is_none(), "horizon should be None with NaN boundary");
    }

    #[test]
    fn horizon_mesh_with_huge_boundary() {
        let boundary = vec![Vec2::new(0.0, 0.0), Vec2::new(1e6, 0.0), Vec2::new(1e6, 1e6), Vec2::new(0.0, 1e6)];
        let points = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(1e6, 0.0, 0.0), Vec3::new(1e6, 1e6, 0.0), Vec3::new(0.0, 1e6, 0.0)];
        let terrain = Terrain { boundary, points, ..Terrain::default() };
        let m = ArchModel { terrain: Some(terrain), ..ArchModel::default() };
        let mesh = horizon_mesh(&m);
        assert!(mesh.is_some(), "horizon should be Some with huge boundary");
    }
}
