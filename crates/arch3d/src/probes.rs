//! Irradiance probes: the light that comes back from walls, floors and ceilings, worked out on a grid per
//! room (phase 41, C1). Numbers only: the shaded picture still takes its flat room light until C2.
//!
//! One grid per room (a room with a sloping ceiling has several [`Space`]s, one grid covers them all):
//! cells no larger than 0.8 m, one probe in the middle of each, at most 512 probes, the cells growing by a
//! quarter until it fits. From each probe 256 fixed directions spread evenly over the ball give hits; an
//! 8 x 8 raster on each exit of the room gives the sky through the windows, which the 256 would meet too
//! seldom. A hit's radiance is its reflectance over pi times the direct sun and lamps there plus the
//! bounced light the previous pass left at that place; whole passes read only the pass before, so the
//! order of rooms and threads changes nothing. Each probe keeps the light on six faces; a normal takes the
//! faces it looks at, weighted by its squared components. The grid holds only light that came through an
//! exit from the sky or bounced at least once: direct sun and lamps at the asked point are added by the
//! caller, as in the direct method.

use std::time::Instant;

use cadcraft_doc::ArchId;
use cadcraft_geom::{Vec2, Vec3};

use crate::spaces::Space;
use crate::{Scene3d, exits::Exit, sky::SkyModel};

/// The largest cell of a probe grid, metres.
const CELL: f64 = 0.8;
/// The most probes in one room.
const MAX_PROBES: usize = 512;
/// The directions of one probe, the same for every probe.
const DIRECTIONS: usize = 256;
/// Raster points across an exit, each way.
const RASTER: usize = 8;
/// Glass lets this share of the light through.
const GLASS: f64 = 0.80;
/// Glass crossings one ray makes at most.
const GLASS_MAX: usize = 8;
/// Reflectance above this is cut to it, or a hall of mirrors never settles.
const RHO_MAX: f64 = 0.95;
/// Rays leave a surface this far off it.
const OFFSET: f64 = 1e-4;
/// How far a hit is stepped towards the room to learn which room it belongs to.
const ROOM_STEP: f64 = 0.03;
/// The faces, in order: +x, -x, +y, -y, +z, -z.
const AXES: [Vec3; 6] = [
    Vec3::new(1.0, 0.0, 0.0),
    Vec3::new(-1.0, 0.0, 0.0),
    Vec3::new(0.0, 1.0, 0.0),
    Vec3::new(0.0, -1.0, 0.0),
    Vec3::new(0.0, 0.0, 1.0),
    Vec3::new(0.0, 0.0, -1.0),
];

/// What the light is measured under, as the path tracer's request resolved it.
#[derive(Clone, Debug, Default)]
pub struct ProbeSettings {
    /// Unit direction toward the sun, or `None` for night.
    pub sun: Option<Vec3>,
    /// The sun's lux on a surface facing it.
    pub sun_lux: f64,
    /// Whether the sun casts shadows.
    pub sun_shadows: bool,
    /// Whether the sky lights the scene.
    pub sky: bool,
    /// The sky's turbidity.
    pub turbidity: f64,
    /// Threads for the passes; 0 asks for as many as the machine has, up to 8.
    pub threads: usize,
}

/// The work a probe answer cost.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProbeStats {
    pub seconds: f64,
    pub rays: u64,
    pub probes: usize,
    pub rooms: usize,
    pub threads: usize,
}

/// One probe answer: the grid's irradiance at the point, or `rgb: None` with `in_room: false` when the
/// point is in no room (the caller then gives the direct light).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProbeAnswer {
    pub rgb: Option<[f64; 3]>,
    pub lux: f64,
    pub in_room: bool,
    pub stats: ProbeStats,
}

/// The irradiance probes give at `point` on a surface facing `normal`.
pub fn probe_illuminance(scene: &Scene3d, point: Vec3, normal: Vec3, settings: &ProbeSettings) -> ProbeAnswer {
    let start = Instant::now();
    let threads = resolve_threads(settings.threads);
    let rooms = room_ids(scene);
    let in_room = point.is_finite() && scene.spaces.iter().any(|s| s.holds(Vec2::new(point.x, point.y), point.z));
    if !in_room {
        return ProbeAnswer {
            lux: 0.0,
            in_room: false,
            stats: ProbeStats { seconds: start.elapsed().as_secs_f64(), rooms: rooms.len(), threads, ..ProbeStats::default() },
            ..ProbeAnswer::default()
        };
    }
    let Some(grid) = build(scene, settings, threads) else {
        return ProbeAnswer {
            in_room: true,
            stats: ProbeStats { seconds: start.elapsed().as_secs_f64(), rooms: rooms.len(), threads, ..ProbeStats::default() },
            ..ProbeAnswer::default()
        };
    };
    let Some(rgb) = grid.at(point, normal) else {
        // In a space, but its room has no grid (no ceiling space): the probes cannot answer
        // there, and the caller gives the direct light instead.
        return ProbeAnswer { in_room: false, stats: grid.stats(start.elapsed().as_secs_f64(), threads), ..ProbeAnswer::default() };
    };
    ProbeAnswer { rgb: Some(rgb), lux: luminance(rgb), in_room: true, stats: grid.stats(start.elapsed().as_secs_f64(), threads) }
}

fn luminance(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn resolve_threads(asked: usize) -> usize {
    if cfg!(target_arch = "wasm32") {
        return 1;
    }
    if asked > 0 {
        return asked.clamp(1, 8);
    }
    std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 8))
}

/// The distinct rooms of `scene`, in first-appearance order.
fn room_ids(scene: &Scene3d) -> Vec<ArchId> {
    let mut ids: Vec<ArchId> = Vec::new();
    for s in &scene.spaces {
        if !ids.contains(&s.room) {
            ids.push(s.room);
        }
    }
    ids
}

/// A room's grid: its box, its cells, which probes are usable, and the light of the last pass.
#[derive(Clone, Debug)]
struct RoomGrid {
    room: ArchId,
    min: [f64; 3],
    cell: [f64; 3],
    counts: [usize; 3],
    usable: Vec<bool>,
    exits: Vec<OwnedExit>,
    /// The spaces of this room.
    spaces: Vec<Space>,
    /// Per probe, the six faces, RGB irradiance in lux.
    faces: Vec<[[f64; 3]; 6]>,
    /// The source faces (sun, lamps and sky only).
    source: Vec<[[f64; 3]; 6]>,
    /// The one-bounce faces. Bounce passes borrow `faces - first` from the grid: what is
    /// left after one bounce is smooth, so borrowing it from the probe beside a hit does
    /// not cost the sharp sun patch.
    first: Vec<[[f64; 3]; 6]>,
}

#[derive(Clone, Copy, Debug)]
struct OwnedExit {
    exit: Exit,
    outward: Vec3,
}

impl RoomGrid {
    fn index(&self, p: Vec3) -> Option<usize> {
        let i = |k: usize| {
            let v = (([p.x, p.y, p.z][k] - self.min[k]) / self.cell[k]).floor() as i64;
            usize::try_from(v.clamp(0, self.counts[k].saturating_sub(1) as i64)).ok()
        };
        Some((i(0)? * self.counts[1] + i(1)?) * self.counts[2] + i(2)?)
    }

    fn centre(&self, index: usize) -> Vec3 {
        let (k, j, i) = (index % self.counts[2], index / self.counts[2] % self.counts[1], index / (self.counts[1] * self.counts[2]));
        Vec3::new(
            self.min[0] + (i as f64 + 0.5) * self.cell[0],
            self.min[1] + (j as f64 + 0.5) * self.cell[1],
            self.min[2] + (k as f64 + 0.5) * self.cell[2],
        )
    }

    /// The faces of `faces` at `p`, from the cell that holds it, or from the nearest usable probe.
    fn faces_in(&self, faces: &[[[f64; 3]; 6]], p: Vec3) -> Option<[[f64; 3]; 6]> {
        let Some(index) = self.index(p) else { return None };
        if self.usable.get(index).copied().unwrap_or(false) {
            return faces.get(index).copied();
        }
        let mut best: Option<(f64, usize)> = None;
        for (i, usable) in self.usable.iter().enumerate() {
            if *usable {
                let d = (self.centre(i) - p).len();
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
        best.and_then(|(_, i)| faces.get(i).copied())
    }

    /// The faces at `p`, from the cell that holds it, or from the nearest usable probe of this room.
    fn faces_at(&self, p: Vec3) -> Option<[[f64; 3]; 6]> {
        self.faces_in(&self.faces, p)
    }

    /// The faces at `p`, trilinearly between the eight probe centres around it. Near a window the
    /// light falls off across one cell, and the nearest probe alone would misplace it.
    fn interpolate(&self, p: Vec3) -> Option<[[f64; 3]; 6]> {
        let mut faces = [[0.0; 3]; 6];
        let mut weight_sum = 0.0;
        for dx in 0..=1 {
            for dy in 0..=1 {
                for dz in 0..=1 {
                    let cell = [0, 1, 2].map(|k| {
                        let u = ([p.x, p.y, p.z][k] - self.min[k]) / self.cell[k] - 0.5;
                        let base = u.floor() as i64 + dx as i64;
                        usize::try_from(base.clamp(0, self.counts[k].saturating_sub(1) as i64)).unwrap_or(0)
                    });
                    let index = (cell[0] * self.counts[1] + cell[1]) * self.counts[2] + cell[2];
                    if !self.usable.get(index).copied().unwrap_or(false) {
                        continue;
                    }
                    let w = [0, 1, 2]
                        .iter()
                        .map(|&k| {
                            let u = ([p.x, p.y, p.z][k] - self.min[k]) / self.cell[k] - 0.5;
                            let frac = (u - u.floor()).clamp(0.0, 1.0);
                            if dx == 1 { frac } else { 1.0 - frac }
                        })
                        .product::<f64>();
                    weight_sum += w;
                    if let Some(probe_faces) = self.faces.get(index) {
                        for face in 0..6 {
                            for k in 0..3 {
                                faces[face][k] += w * probe_faces[face][k];
                            }
                        }
                    }
                }
            }
        }
        if weight_sum > 0.0 {
            return Some(faces.map(|f| f.map(|v| v / weight_sum)));
        }
        // No usable neighbour: the nearest usable probe of this room, or none.
        self.faces_at(p)
    }

    /// The first-pass faces at `p`.
    fn first_faces_at(&self, p: Vec3) -> Option<[[f64; 3]; 6]> {
        self.faces_in(&self.first, p)
    }

    /// The source faces at `p`.
    fn source_faces_at(&self, p: Vec3) -> Option<[[f64; 3]; 6]> {
        self.faces_in(&self.source, p)
    }
}

/// The light of a face-weighted normal: the faces it looks at, weighted by squared components.
fn weighted_faces(faces: &[[f64; 3]; 6], n: Vec3) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (axis, face) in [(0usize, 0usize), (0, 1), (1, 2), (1, 3), (2, 4), (2, 5)] {
        let c = [n.x, n.y, n.z][axis];
        if c != 0.0 && (face % 2 == 0) == (c > 0.0) {
            for k in 0..3 {
                out[k] += c * c * faces[face][k];
            }
        }
    }
    out
}

/// The floor surface of a room, from its floor meshes: a space starts at the underside of the floor
/// slab, and the grid is the room above the floor, not the slab below it.
fn floor_top(scene: &Scene3d, spaces: &[Space]) -> Option<f64> {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for s in spaces {
        for e in &s.edges {
            min[0] = min[0].min(e[0]).min(e[2]);
            max[0] = max[0].max(e[0]).max(e[2]);
            min[1] = min[1].min(e[1]).min(e[3]);
            max[1] = max[1].max(e[1]).max(e[3]);
        }
    }
    scene
        .meshes
        .iter()
        .filter(|m| crate::probe::part_of(m) == "floor")
        .filter_map(|m| {
            let b = m.bounds();
            (b.min[0] < max[0] && b.max[0] > min[0] && b.min[1] < max[1] && b.max[1] > min[1] && b.max[2].is_finite()).then_some(b.max[2])
        })
        .fold(None, |best: Option<f64>, z| Some(best.map_or(z, |b| b.max(z))))
}

/// One room's grid from its spaces, or `None` when it has no box.
fn room_grid(spaces: &[Space], floor: Option<f64>) -> Option<RoomGrid> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for s in spaces {
        min[2] = min[2].min(s.low);
        for e in &s.edges {
            min[0] = min[0].min(e[0]).min(e[2]);
            max[0] = max[0].max(e[0]).max(e[2]);
            min[1] = min[1].min(e[1]).min(e[3]);
            max[1] = max[1].max(e[1]).max(e[3]);
        }
    }
    max[2] = 0.0;
    let mut top = f64::NEG_INFINITY;
    for s in spaces {
        for [x, y] in [[min[0], min[1]], [min[0], max[1]], [max[0], min[1]], [max[0], max[1]]] {
            // The ceiling plane stands this far above the ceiling; the grid is the room's.
            top = top.max(s.ceiling[0] * x + s.ceiling[1] * y + s.ceiling[2] - crate::spaces::CEILING_SLACK);
        }
    }
    let (min, max) = ([min[0], min[1], floor.unwrap_or(min[2])], [max[0], max[1], top]);
    if !min.iter().chain(&max).all(|v| v.is_finite()) || max[0] <= min[0] || max[1] <= min[1] || max[2] <= min[2] {
        return None;
    }
    let mut size = CELL;
    let counts = loop {
        // A box that is 4.8 m wide in the document is 4.800000000000001 in floats: snap to the whole
        // number of cells it plainly is, and only then round up.
        let c = [0, 1, 2].map(|k| {
            let n = (max[k] - min[k]) / size;
            let whole = if (n - n.round()).abs() < 1e-6 { n.round() } else { n.ceil() };
            whole.max(1.0) as usize
        });
        if c[0] * c[1] * c[2] <= MAX_PROBES {
            break c;
        }
        size *= 1.25;
    };
    let cell = [0, 1, 2].map(|k| (max[k] - min[k]) / counts[k] as f64);
    let n = counts[0] * counts[1] * counts[2];
    let usable = (0..n).map(|i| {
        let centre = Vec3::new(
            min[0] + ((i / (counts[1] * counts[2])) as f64 + 0.5) * cell[0],
            min[1] + ((i / counts[2] % counts[1]) as f64 + 0.5) * cell[1],
            min[2] + ((i % counts[2]) as f64 + 0.5) * cell[2],
        );
        spaces.iter().any(|s| s.holds(Vec2::new(centre.x, centre.y), centre.z))
    });
    Some(RoomGrid {
        room: spaces.first()?.room,
        min,
        cell,
        counts,
        usable: usable.collect(),
        exits: Vec::new(),
        spaces: spaces.to_vec(),
        faces: vec![[[0.0; 3]; 6]; n],
        source: vec![[[0.0; 3]; 6]; n],
        first: vec![[[0.0; 3]; 6]; n],
    })
}

/// 256 directions spread evenly over the ball, the same for every probe.
fn sphere_directions() -> Vec<Vec3> {
    sphere_directions_n(DIRECTIONS)
}

fn sphere_directions_n(n: usize) -> Vec<Vec3> {
    let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    (0..n)
        .map(|i| {
            let z = 1.0 - (i as f64 + 0.5) * 2.0 / n as f64;
            let r = (1.0 - z * z).max(0.0).sqrt();
            let theta = golden * i as f64;
            Vec3::new(r * theta.cos(), r * theta.sin(), z)
        })
        .collect()
}

/// The radiance a hit sends back: reflectance over pi times the light that falls on it.
fn radiance_of_hit(albedo: [f64; 3], irradiance: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| albedo[k] / std::f64::consts::PI * irradiance[k])
}

/// Face irradiance from a radiance that is the same in every direction: the sum the passes make.
fn face_irradiance(directions: &[Vec3], radiance: impl Fn(Vec3) -> [f64; 3]) -> [[f64; 3]; 6] {
    let mut out = [[0.0; 3]; 6];
    for d in directions {
        let l = radiance(*d);
        for (face, axis) in AXES.iter().enumerate() {
            let c = d.dot(*axis);
            if c > 0.0 {
                for k in 0..3 {
                    out[face][k] += l[k] * c * 4.0 * std::f64::consts::PI / directions.len() as f64;
                }
            }
        }
    }
    out
}

#[derive(Debug)]
struct Tri {
    a: Vec3,
    b: Vec3,
    c: Vec3,
    normal: Vec3,
    mesh: usize,
}

#[derive(Debug)]
struct Node {
    min: [f64; 3],
    max: [f64; 3],
    start: usize,
    count: usize,
    left: u32,
    right: u32,
}

#[derive(Debug)]
struct Hit {
    distance: f64,
    point: Vec3,
    /// Geometric normal, turned to face against the ray.
    normal: Vec3,
    mesh: usize,
}

/// A small BVH over the scene's triangles in scene space. Non-finite and degenerate triangles are
/// skipped, so a hostile mesh leaves the rest of the scene answerable.
struct Rays {
    tris: Vec<Tri>,
    order: Vec<u32>,
    nodes: Vec<Node>,
    materials: Vec<MaterialInfo>,
}

#[derive(Clone, Debug)]
struct MaterialInfo {
    glass: bool,
    albedo: [f64; 3],
}

impl Rays {
    fn over(scene: &Scene3d) -> Rays {
        let mut tris = Vec::new();
        let materials = scene.meshes.iter().map(|m| MaterialInfo { glass: is_glass(m), albedo: albedo(scene, m) }).collect();
        for (mesh, m) in scene.meshes.iter().enumerate() {
            for g in m.indices.chunks_exact(3) {
                let at = |k: usize| {
                    let p = m.positions.get(g[k] as usize)?;
                    let v = Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
                    v.is_finite().then_some(v)
                };
                let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) else { continue };
                let n = (b - a).cross(c - a);
                let len = n.len();
                if !(len > 0.0) || !len.is_finite() {
                    continue;
                }
                tris.push(Tri { a, b, c, normal: n * (1.0 / len), mesh });
            }
        }
        let n = tris.len();
        let mut rays = Rays { tris, order: (0..n).map(|i| u32::try_from(i).unwrap_or(0)).collect(), nodes: Vec::new(), materials };
        if n > 0 {
            rays.split(0, n, 0);
        }
        rays
    }

    fn split(&mut self, lo: usize, hi: usize, depth: usize) -> Option<u32> {
        let id = u32::try_from(self.nodes.len()).ok()?;
        let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let (mut cmin, mut cmax) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &i in self.order.get(lo..hi)? {
            let t = self.tris.get(i as usize)?;
            for p in [t.a, t.b, t.c] {
                for k in 0..3 {
                    min[k] = min[k].min([p.x, p.y, p.z][k]);
                    max[k] = max[k].max([p.x, p.y, p.z][k]);
                }
            }
            let cen = (t.a + t.b + t.c) * (1.0 / 3.0);
            for k in 0..3 {
                cmin[k] = cmin[k].min([cen.x, cen.y, cen.z][k]);
                cmax[k] = cmax[k].max([cen.x, cen.y, cen.z][k]);
            }
        }
        self.nodes.push(Node { min, max, start: lo, count: hi - lo, left: 0, right: 0 });
        let ext = [cmax[0] - cmin[0], cmax[1] - cmin[1], cmax[2] - cmin[2]];
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
            0
        } else if ext[1] >= ext[2] {
            1
        } else {
            2
        };
        if hi - lo <= 4 || depth >= 32 || !(ext[axis] > 0.0) {
            return Some(id);
        }
        let mut part: Vec<u32> = self.order[lo..hi].to_vec();
        let comp = |t: &Tri| [t.a.x + t.b.x + t.c.x, t.a.y + t.b.y + t.c.y, t.a.z + t.b.z + t.c.z][axis];
        part.sort_by(|a, b| self.tris.get(*a as usize).map_or(0.0, comp).total_cmp(&self.tris.get(*b as usize).map_or(0.0, comp)));
        self.order[lo..hi].copy_from_slice(&part);
        let mid = (lo + hi) / 2;
        let left = self.split(lo, mid, depth + 1)?;
        let right = self.split(mid, hi, depth + 1)?;
        self.nodes.get_mut(id as usize)?.count = 0;
        self.nodes.get_mut(id as usize)?.left = left;
        self.nodes.get_mut(id as usize)?.right = right;
        Some(id)
    }

    /// The nearest hit of `origin + t * dir`, `0 < t <= max_t`; `dir` is normalised first.
    fn ray(&self, origin: Vec3, dir: Vec3, max_t: f64) -> Option<Hit> {
        if !origin.is_finite() || !dir.is_finite() || !max_t.is_finite() || max_t <= 0.0 {
            return None;
        }
        let len = dir.len();
        if !(len > 0.0) || !len.is_finite() {
            return None;
        }
        let d = dir * (1.0 / len);
        let mut best: Option<Hit> = None;
        let mut limit = max_t;
        let mut stack: Vec<u32> = if self.nodes.is_empty() { Vec::new() } else { vec![0] };
        while let Some(ni) = stack.pop() {
            let Some(node) = self.nodes.get(ni as usize) else { continue };
            if !box_hit(node, origin, d, limit) {
                continue;
            }
            if node.count == 0 {
                stack.push(node.right);
                stack.push(node.left);
                continue;
            }
            for slot in node.start..node.start + node.count {
                let Some(&ti) = self.order.get(slot) else { continue };
                let Some(tri) = self.tris.get(ti as usize) else { continue };
                if let Some(t) = tri_hit(tri, origin, d) {
                    if t <= limit {
                        limit = t;
                        let mut n = tri.normal;
                        if n.dot(d) > 0.0 {
                            n = -n;
                        }
                        best = Some(Hit { distance: t, point: origin + d * t, normal: n, mesh: tri.mesh });
                    }
                }
            }
        }
        best
    }
}

fn len3(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn box_hit(node: &Node, o: Vec3, d: Vec3, t_max: f64) -> bool {
    let mut t0: f64 = 0.0;
    let mut t1 = t_max;
    for k in 0..3 {
        let (oc, dc, lo, hi) = ([o.x, o.y, o.z][k], [d.x, d.y, d.z][k], node.min[k], node.max[k]);
        if dc == 0.0 {
            if oc < lo || oc > hi {
                return false;
            }
            continue;
        }
        let mut a = (lo - oc) / dc;
        let mut b = (hi - oc) / dc;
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

fn is_glass(m: &crate::Mesh) -> bool {
    m.material.to_ascii_lowercase().contains("glass")
}

/// The Lambert albedo of a mesh, cut to [`RHO_MAX`]. A material definition in the scene (a paint)
/// wins; a finish (`floor-wood`, `wall-brick`, …) takes the mean linear colour of its texture, as the
/// path tracer does; otherwise the same rows the path tracer's `material_albedo` uses.
fn albedo(scene: &Scene3d, m: &crate::Mesh) -> [f64; 3] {
    let cut = |c: [f64; 3]| c.map(|v| if v.is_finite() { v.clamp(0.0, RHO_MAX) } else { 0.0 });
    if let Some(def) = scene.materials.get(&m.material) {
        return cut([f64::from(def.base_color[0]), f64::from(def.base_color[1]), f64::from(def.base_color[2])]);
    }
    if let Some(finish) = finish_of(&m.material) {
        return cut(crate::texture::mean_linear(&crate::texture::texture(finish)).map(f64::from));
    }
    cut(albedo_row(&m.material.to_ascii_lowercase()))
}

/// The finish of a material name, as the renderer's `finish_of`: a board finish, or a `wall-` / `roof-`
/// / `floor-` / `window-roof-` name whose rest is a finish.
fn finish_of(material: &str) -> Option<cadcraft_doc::arch::Finish> {
    if let Some(f) = crate::texture::board_finish(material) {
        return Some(f);
    }
    let m = material.to_ascii_lowercase();
    let rest = ["wall-", "roof-", "floor-", "window-roof-"].iter().find_map(|p| m.strip_prefix(p))?;
    cadcraft_doc::arch::Finish::parse(rest)
}

fn albedo_row(m: &str) -> [f64; 3] {
    const TABLE: [(&str, [f64; 3]); 15] = [
        ("wall", [0.80, 0.78, 0.74]),
        ("floor", [0.55, 0.42, 0.30]),
        ("ceiling", [0.92, 0.92, 0.90]),
        ("glass", [0.55, 0.70, 0.80]),
        ("frame", [0.90, 0.90, 0.88]),
        ("sill", [0.90, 0.90, 0.88]),
        ("sash", [0.90, 0.90, 0.88]),
        ("mullion", [0.90, 0.90, 0.88]),
        ("seat", [0.90, 0.90, 0.88]),
        ("headboard", [0.90, 0.90, 0.88]),
        ("door", [0.50, 0.35, 0.22]),
        ("leaf", [0.50, 0.35, 0.22]),
        ("roof", [0.35, 0.30, 0.28]),
        ("fascia", [0.50, 0.42, 0.34]),
        ("soffit", [0.80, 0.80, 0.76]),
    ];
    if m == "terrain" {
        return crate::site::GRASS.map(f64::from);
    }
    if let Some(part) = m.strip_prefix("window-").or_else(|| m.strip_prefix("door-")).filter(|p| !p.is_empty()) {
        const PARTS: [(&str, [f64; 3]); 10] = [
            ("glass", [0.10, 0.16, 0.22]),
            ("frame", [0.93, 0.93, 0.91]),
            ("casing", [0.93, 0.93, 0.91]),
            ("grille", [0.86, 0.86, 0.84]),
            ("sill", [0.93, 0.93, 0.91]),
            ("sash", [0.93, 0.93, 0.91]),
            ("mullion", [0.93, 0.93, 0.91]),
            ("seat", [0.93, 0.93, 0.91]),
            ("headboard", [0.93, 0.93, 0.91]),
            ("roof", [0.35, 0.30, 0.28]),
        ];
        if let Some((_, c)) = PARTS.iter().find(|(name, _)| part.starts_with(name)) {
            return *c;
        }
    }
    if m.starts_with("light-lens") {
        return [0.98, 0.96, 0.90];
    }
    if m.starts_with("light-") {
        return [0.92, 0.92, 0.90];
    }
    if m.starts_with("plant-") {
        return [0.20, 0.40, 0.16];
    }
    TABLE.iter().find(|(name, _)| m.starts_with(name)).map_or([0.75, 0.75, 0.75], |(_, c)| *c)
}

/// A traced ray: an opaque surface, or the open air past glass.
#[derive(Clone, Copy, Debug)]
enum Traced {
    Hit { point: Vec3, normal: Vec3, albedo: [f64; 3], room: Option<usize>, weight: f64 },
    Escape { weight: f64 },
}

/// An opaque hit, with the sky light on it worked out once, its source (sun, lamps and sky),
/// and its one-bounce irradiance: the source plus one bounce of direct light.
#[derive(Clone, Copy, Debug)]
struct HitRecord {
    point: Vec3,
    normal: Vec3,
    albedo: [f64; 3],
    room: Option<usize>,
    weight: f64,
    source: [f64; 3],
    first: [f64; 3],
}

/// What an exit-raster ray meets past the exit plane: the open sky, or a surface beyond it.
#[derive(Clone, Copy, Debug)]
enum RasterLight {
    Sky([f64; 3]),
    Surface(HitRecord),
}

/// One probe's fixed rays, traced once and read by every pass.
#[derive(Clone, Debug)]
struct ProbeTrace {
    sphere: Vec<(Vec3, HitRecord)>,
    raster: Vec<(Vec3, f64, RasterLight)>,
}

/// Which level of a hit's light a pass takes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PassKind {
    /// Sun, lamps and sky only.
    Source,
    /// The source plus one bounce of direct light (exact at the hit).
    First,
    /// The source at the hit plus the bounce of the pass before, borrowed from the grid.
    Total,
}

struct Solver<'a> {
    scene: &'a Scene3d,
    rays: Rays,
    settings: &'a ProbeSettings,
    /// The sky's sun and turbidity; each worker makes its own `SkyModel` from them.
    sky: Option<(Vec3, f64)>,
    grids: Vec<RoomGrid>,
    directions: Vec<Vec3>,
    /// The directions of a hit's one-bounce sub-trace.
    sub_directions: Vec<Vec3>,
}

impl<'a> Solver<'a> {
    fn build(scene: &'a Scene3d, settings: &'a ProbeSettings) -> Solver<'a> {
        let mut grids: Vec<RoomGrid> = Vec::new();
        for room in room_ids(scene) {
            let spaces: Vec<Space> = scene.spaces.iter().filter(|s| s.room == room).cloned().collect();
            let floor = floor_top(scene, &spaces);
            if let Some(grid) = room_grid(&spaces, floor) {
                grids.push(grid);
            }
        }
        let mut solver = Solver {
            scene,
            rays: Rays::over(scene),
            settings,
            sky: settings.sky.then(|| (settings.sun.unwrap_or(Vec3::new(0.0, 0.0, 1.0)), settings.turbidity)),
            grids,
            directions: sphere_directions(),
            sub_directions: sphere_directions_n(64),
        };
        for exit in &scene.exits {
            if !exit.corner.iter().chain(&exit.along).chain(&exit.up).all(|v| v.is_finite()) {
                continue;
            }
            let outward = Vec3::new(exit.along[0], exit.along[1], exit.along[2]).cross(Vec3::new(exit.up[0], exit.up[1], exit.up[2]));
            let len = outward.len();
            if !(len > 0.0) || !len.is_finite() {
                continue;
            }
            let outward = outward * (1.0 / len);
            let centre = Vec3::new(
                exit.corner[0] + exit.along[0] * 0.5 + exit.up[0] * 0.5,
                exit.corner[1] + exit.along[1] * 0.5 + exit.up[1] * 0.5,
                exit.corner[2] + exit.along[2] * 0.5 + exit.up[2] * 0.5,
            );
            // The exit plane stands in the wall's thickness; step in past it, in growing amounts,
            // until a room's outline holds the place.
            for step in [0.08, 0.15, 0.25, 0.4] {
                if let Some(room) = solver.room_at(centre - outward * step) {
                    if let Some(grid) = solver.grids.get_mut(room) {
                        grid.exits.push(OwnedExit { exit: *exit, outward });
                    }
                    break;
                }
            }
        }
        solver
    }

    fn room_at(&self, p: Vec3) -> Option<usize> {
        self.scene.spaces.iter().find(|s| s.holds(Vec2::new(p.x, p.y), p.z)).and_then(|s| self.grids.iter().position(|g| g.room == s.room))
    }

    /// Trace through glass at most [`GLASS_MAX`] times. Returns the outcome and the number of rays cast.
    fn trace(&self, origin: Vec3, dir: Vec3, max_t: f64) -> (Traced, u64) {
        let mut count = 0u64;
        let mut from = origin;
        let mut weight = 1.0;
        let mut glass = 0;
        loop {
            count += 1;
            let Some(hit) = self.rays.ray(from, dir, max_t) else {
                return (Traced::Escape { weight }, count);
            };
            let info = self.rays.materials.get(hit.mesh);
            if info.is_some_and(|m| m.glass) && glass < GLASS_MAX {
                glass += 1;
                // Glass lets GLASS through at normal incidence, less at a steep angle:
                // Schlick's approximation of Fresnel at the glazing IOR.
                let cos_i = (-hit.normal.dot(dir)).clamp(0.0, 1.0);
                let f0: f64 = ((1.756_f64 - 1.0) / (1.756_f64 + 1.0)).powi(2);
                let fresnel = f0 + (1.0 - f0) * (1.0 - cos_i).powi(5);
                weight *= GLASS * (1.0 - fresnel) / (1.0 - f0);
                from = hit.point + dir * OFFSET;
                continue;
            }
            let albedo = info.map_or([0.75; 3], |m| m.albedo);
            // The surface's room: into the surface first (a face seen through a door belongs to
            // the room behind it), then towards the probe (a face seen from its own room).
            let room = [-hit.normal, hit.normal].iter().find_map(|n| self.room_at(hit.point + *n * ROOM_STEP));
            return (Traced::Hit { point: hit.point, normal: hit.normal, albedo, room, weight }, count);
        }
    }

    /// Whether `from` to `toward` is open: glass lets a share through, an opaque hit blocks.
    fn clear(&self, from: Vec3, toward: Vec3) -> (f64, u64) {
        let d = toward - from;
        let dist = d.len();
        if !(dist > 0.0) || !dist.is_finite() {
            return (0.0, 0);
        }
        let dir = d * (1.0 / dist);
        let mut count = 0u64;
        let mut from = from;
        let mut weight = 1.0;
        let mut glass = 0;
        loop {
            count += 1;
            let Some(hit) = self.rays.ray(from, dir, dist - OFFSET) else { return (weight, count) };
            if self.rays.materials.get(hit.mesh).is_some_and(|m| m.glass) && glass < GLASS_MAX {
                glass += 1;
                weight *= GLASS;
                from = hit.point + dir * OFFSET;
                continue;
            }
            return (0.0, count);
        }
    }

    /// The direct light falling on a hit: sun and lamps, with shadows. Returns the light and the
    /// number of shadow rays cast.
    fn direct(&self, point: Vec3, normal: Vec3) -> ([f64; 3], u64) {
        let mut out = [0.0; 3];
        let mut rays = 0u64;
        if let Some(sun) = self.settings.sun {
            let cos = normal.dot(sun).max(0.0);
            if cos > 0.0 && self.settings.sun_lux.is_finite() && self.settings.sun_lux > 0.0 {
                let share = if self.settings.sun_shadows {
                    let (w, counted) = self.clear(point + normal * OFFSET, point + sun * 1e6);
                    rays += counted;
                    w
                } else {
                    1.0
                };
                for k in 0..3 {
                    out[k] += self.settings.sun_lux * cos * share;
                }
            }
        }
        for light in &self.scene.lights {
            let lux = crate::light::direct_illuminance(light, point, normal);
            if !(lux > 0.0) || !lux.is_finite() {
                continue;
            }
            let (share, counted) = self.clear(point + normal * OFFSET, light.position);
            rays += counted;
            if share > 0.0 {
                for k in 0..3 {
                    out[k] += lux * share * light.color[k];
                }
            }
        }
        (out, rays)
    }

    /// A hit of `trace`, with the sky light on it worked out from its room's exits, and its
    /// one-bounce irradiance: the source on it plus one bounce of direct light.
    fn make_hit(&self, hit: &Traced) -> HitRecord {
        let Traced::Hit { point, normal, albedo, room, weight } = *hit else {
            return HitRecord { point: Vec3::ZERO, normal: Vec3::Z, albedo: [0.0; 3], room: None, weight: 0.0, source: [0.0; 3], first: [0.0; 3] };
        };
        let sky = self.sky_at_hit(point, normal, room).0;
        let (mut direct, _) = self.direct(point, normal);
        for k in 0..3 {
            direct[k] += sky[k];
        }
        let bounce = self.first_bounce(point, normal, room);
        let first = [0, 1, 2].map(|k| direct[k] + bounce[k]);
        HitRecord { point, normal, albedo, room, weight, source: direct, first }
    }

    /// One bounce of direct light on a surface at `point` facing `normal`: 64 directions, each
    /// taking the source light of the surface it meets, weighted by its cosine.
    fn first_bounce(&self, point: Vec3, normal: Vec3, room: Option<usize>) -> [f64; 3] {
        let mut out = [0.0; 3];
        for &d in &self.sub_directions {
            let c = d.dot(normal);
            if c <= 0.0 {
                continue;
            }
            let (traced, _) = self.trace(point + normal * OFFSET, d, 1e6);
            if let Traced::Hit { point: sub_point, normal: sub_normal, albedo, weight, .. } = traced {
                // The sub-hit may be in another room (through a door): its sky comes from there.
                let sub_room = [-sub_normal, sub_normal].iter().find_map(|n| self.room_at(sub_point + *n * ROOM_STEP)).or(room);
                let (mut direct, _) = self.direct(sub_point, sub_normal);
                for k in 0..3 {
                    direct[k] += self.sky_at_hit_coarse(sub_point, sub_normal, sub_room).0[k];
                }
                let light = radiance_of_hit(albedo, direct);
                for k in 0..3 {
                    out[k] += light[k] * weight * c * 4.0 * std::f64::consts::PI / self.sub_directions.len() as f64;
                }
            }
        }
        out
    }

    /// The sky's irradiance on a surface, from a 2 x 2 raster on each exit of its room: the sky
    /// is smooth, so four points carry it well enough for a bounce.
    fn sky_at_hit_coarse(&self, point: Vec3, normal: Vec3, room: Option<usize>) -> ([f64; 3], u64) {
        let Some(exits) = room.and_then(|r| self.grids.get(r)).map(|g| &g.exits) else {
            return ([0.0; 3], 0);
        };
        let Some((sun, turbidity)) = self.sky else { return ([0.0; 3], 0) };
        let sky = SkyModel::new([sun.x, sun.y, sun.z], turbidity);
        let mut out = [0.0; 3];
        let mut rays = 0u64;
        for owned in exits {
            let area = len3(owned.exit.along) * len3(owned.exit.up) / 4.0;
            for i in 0..2 {
                for j in 0..2 {
                    let q = Vec3::new(
                        owned.exit.corner[0] + owned.exit.along[0] * (f64::from(i) + 0.5) / 2.0 + owned.exit.up[0] * (f64::from(j) + 0.5) / 2.0,
                        owned.exit.corner[1] + owned.exit.along[1] * (f64::from(i) + 0.5) / 2.0 + owned.exit.up[1] * (f64::from(j) + 0.5) / 2.0,
                        owned.exit.corner[2] + owned.exit.along[2] * (f64::from(i) + 0.5) / 2.0 + owned.exit.up[2] * (f64::from(j) + 0.5) / 2.0,
                    );
                    let to = q - point;
                    let dist = to.len();
                    if !(dist > 0.0) || !dist.is_finite() {
                        continue;
                    }
                    let dir = to * (1.0 / dist);
                    let (traced, counted) = self.trace(point + normal * OFFSET, dir, 1e6);
                    rays += counted;
                    if let Traced::Escape { weight } = traced {
                        let c = dir.dot(normal).max(0.0);
                        let solid = area * dir.dot(owned.outward).max(0.0) / (dist * dist);
                        if c > 0.0 && solid > 0.0 {
                            let radiance = sky.radiance([dir.x, dir.y, dir.z]);
                            for k in 0..3 {
                                out[k] += radiance[k] * weight * c * solid;
                            }
                        }
                    }
                }
            }
        }
        (out, rays)
    }

    /// The sky's irradiance on a surface at `point` facing `normal`, through the exits of `room`.
    fn sky_at_hit(&self, point: Vec3, normal: Vec3, room: Option<usize>) -> ([f64; 3], u64) {
        let Some((_, exits)) = room.and_then(|r| self.grids.get(r)).map(|g| ((), &g.exits)) else { return ([0.0; 3], 0) };
        let Some((sun, turbidity)) = self.sky else { return ([0.0; 3], 0) };
        let sky = SkyModel::new([sun.x, sun.y, sun.z], turbidity);
        let mut out = [0.0; 3];
        let mut rays = 0u64;
        for owned in exits {
            let area = len3(owned.exit.along) * len3(owned.exit.up) / (RASTER as f64 * RASTER as f64);
            for i in 0..RASTER {
                for j in 0..RASTER {
                    let q = Vec3::new(
                        owned.exit.corner[0]
                            + owned.exit.along[0] * (i as f64 + 0.5) / RASTER as f64
                            + owned.exit.up[0] * (j as f64 + 0.5) / RASTER as f64,
                        owned.exit.corner[1]
                            + owned.exit.along[1] * (i as f64 + 0.5) / RASTER as f64
                            + owned.exit.up[1] * (j as f64 + 0.5) / RASTER as f64,
                        owned.exit.corner[2]
                            + owned.exit.along[2] * (i as f64 + 0.5) / RASTER as f64
                            + owned.exit.up[2] * (j as f64 + 0.5) / RASTER as f64,
                    );
                    let to = q - point;
                    let dist = to.len();
                    if !(dist > 0.0) || !dist.is_finite() {
                        continue;
                    }
                    let dir = to * (1.0 / dist);
                    // Off the surface, or the ray meets the surface it starts on.
                    let (traced, counted) = self.trace(point + normal * OFFSET, dir, 1e6);
                    rays += counted;
                    if let Traced::Escape { weight } = traced {
                        let c = dir.dot(normal).max(0.0);
                        let solid = area * dir.dot(owned.outward).max(0.0) / (dist * dist);
                        if c > 0.0 && solid > 0.0 {
                            let radiance = sky.radiance([dir.x, dir.y, dir.z]);
                            for k in 0..3 {
                                out[k] += radiance[k] * weight * c * solid;
                            }
                        }
                    }
                }
            }
        }
        (out, rays)
    }

    /// Trace one probe once: its 256 directions and its exits' rasters. The passes read these.
    fn trace_probe(&self, grid_index: usize, probe: Vec3) -> (ProbeTrace, u64) {
        let mut trace = ProbeTrace { sphere: Vec::new(), raster: Vec::new() };
        let mut rays = 0u64;
        #[cfg(debug_assertions)]
        let mut debug_escapes = 0usize;
        for &d in &self.directions {
            let (traced, counted) = self.trace(probe, d, 1e6);
            rays += counted;
            if let Traced::Hit { .. } = traced {
                trace.sphere.push((d, self.make_hit(&traced)));
            }
        }
        let Some(grid) = self.grids.get(grid_index) else { return (trace, rays) };
        let sky = self.sky.map(|(sun, turbidity)| SkyModel::new([sun.x, sun.y, sun.z], turbidity));
        for owned in &grid.exits {
            let area = len3(owned.exit.along) * len3(owned.exit.up) / (RASTER as f64 * RASTER as f64);
            for i in 0..RASTER {
                for j in 0..RASTER {
                    let q = Vec3::new(
                        owned.exit.corner[0]
                            + owned.exit.along[0] * (i as f64 + 0.5) / RASTER as f64
                            + owned.exit.up[0] * (j as f64 + 0.5) / RASTER as f64,
                        owned.exit.corner[1]
                            + owned.exit.along[1] * (i as f64 + 0.5) / RASTER as f64
                            + owned.exit.up[1] * (j as f64 + 0.5) / RASTER as f64,
                        owned.exit.corner[2]
                            + owned.exit.along[2] * (i as f64 + 0.5) / RASTER as f64
                            + owned.exit.up[2] * (j as f64 + 0.5) / RASTER as f64,
                    );
                    let to = q - probe;
                    let dist = to.len();
                    if !(dist > 0.0) || !dist.is_finite() {
                        continue;
                    }
                    let dir = to * (1.0 / dist);
                    let (traced, counted) = self.trace(probe, dir, 1e6);
                    rays += counted;
                    let solid = area * dir.dot(owned.outward).max(0.0) / (dist * dist);
                    if solid <= 0.0 {
                        continue;
                    }
                    match traced {
                        Traced::Escape { weight } => {
                            let light = sky.as_ref().map_or([0.0; 3], |sky| sky.radiance([dir.x, dir.y, dir.z]).map(|v| v * weight));
                            trace.raster.push((dir, solid, RasterLight::Sky(light)));
                        }
                        Traced::Hit { point, .. } => {
                            // A hit before the exit plane is the room itself; the 256 directions count it.
                            if (point - Vec3::new(owned.exit.corner[0], owned.exit.corner[1], owned.exit.corner[2])).dot(owned.outward) <= 0.0 {
                                continue;
                            }
                            trace.raster.push((dir, solid, RasterLight::Surface(self.make_hit(&traced))));
                        }
                    }
                }
            }
        }
        #[cfg(debug_assertions)]
        eprintln!(
            "probe {probe:?} sphere_hits={} raster_sky={} raster_surface={}",
            trace.sphere.len(),
            trace.raster.iter().filter(|(_, _, l)| matches!(l, RasterLight::Sky(_))).count(),
            trace.raster.iter().filter(|(_, _, l)| matches!(l, RasterLight::Surface(_))).count()
        );
        (trace, rays)
    }

    /// The irradiance a hit sees in `kind`, from its own exact levels and the residual the
    /// pass before left at its place in the grid.
    fn hit_irradiance(&self, hit: &HitRecord, kind: PassKind, prev: &[RoomGrid]) -> [f64; 3] {
        match kind {
            PassKind::Source => hit.source,
            PassKind::First => hit.first,
            // The source at the hit, exact, plus the bounce of the pass before borrowed
            // from the grid: `faces` less `source`, the part that is not sharp.
            PassKind::Total => {
                let mut light = hit.source;
                if let Some(room) = hit.room {
                    if let Some(prev_grid) = prev.get(room) {
                        if let (Some(total), Some(source)) = (prev_grid.faces_at(hit.point), prev_grid.source_faces_at(hit.point)) {
                            let total = weighted_faces(&total, hit.normal);
                            let source = weighted_faces(&source, hit.normal);
                            for k in 0..3 {
                                light[k] += (total[k] - source[k]).max(0.0);
                            }
                        }
                    }
                }
                light
            }
        }
    }

    /// One probe's faces from its stored trace, reading only `prev`.
    fn faces_from_trace(&self, trace: &ProbeTrace, kind: PassKind, prev: &[RoomGrid]) -> [[f64; 3]; 6] {
        let mut faces = [[0.0; 3]; 6];
        for (d, hit) in &trace.sphere {
            let light = radiance_of_hit(hit.albedo, self.hit_irradiance(hit, kind, prev));
            for (face, axis) in AXES.iter().enumerate() {
                let c = d.dot(*axis);
                if c > 0.0 {
                    for k in 0..3 {
                        faces[face][k] += light[k] * hit.weight * c * 4.0 * std::f64::consts::PI / DIRECTIONS as f64;
                    }
                }
            }
        }
        for (dir, solid, light) in &trace.raster {
            let light = match light {
                RasterLight::Sky(radiance) => *radiance,
                RasterLight::Surface(hit) => radiance_of_hit(hit.albedo, self.hit_irradiance(hit, kind, prev)).map(|v| v * hit.weight),
            };
            for (face, axis) in AXES.iter().enumerate() {
                let c = dir.dot(*axis);
                if c > 0.0 {
                    for k in 0..3 {
                        faces[face][k] += light[k] * c * solid;
                    }
                }
            }
        }
        faces
    }

    /// Trace every usable probe once.
    fn trace_all(&self, threads: usize) -> (Vec<Vec<Option<ProbeTrace>>>, u64) {
        let jobs: Vec<(usize, usize, Vec3)> = self
            .grids
            .iter()
            .enumerate()
            .flat_map(|(g, grid)| grid.usable.iter().enumerate().filter(|(_, u)| **u).map(move |(i, _)| (g, i, grid.centre(i))))
            .collect();
        let results = parallel(threads, &jobs, |job| self.trace_probe(job.0, job.2));
        let mut traces: Vec<Vec<Option<ProbeTrace>>> = self.grids.iter().map(|g| vec![None; g.usable.len()]).collect();
        let mut total = 0u64;
        for ((grid_index, i, _), (trace, rays)) in jobs.iter().zip(results) {
            total += rays;
            if let Some(slot) = traces.get_mut(*grid_index).and_then(|v| v.get_mut(*i)) {
                *slot = Some(trace);
            }
        }
        (traces, total)
    }

    /// The faces of `kind` for every usable probe, reading only `prev`.
    fn faces_of(&self, traces: &[Vec<Option<ProbeTrace>>], kind: PassKind, prev: &[RoomGrid], threads: usize) -> Vec<Vec<[[f64; 3]; 6]>> {
        let jobs: Vec<(usize, usize)> = self
            .grids
            .iter()
            .enumerate()
            .flat_map(|(g, grid)| grid.usable.iter().enumerate().filter(|(_, u)| **u).map(move |(i, _)| (g, i)))
            .collect();
        let results = parallel(threads, &jobs, |job| traces[job.0][job.1].as_ref().map_or([[0.0; 3]; 6], |t| self.faces_from_trace(t, kind, prev)));
        let mut out: Vec<Vec<[[f64; 3]; 6]>> = self.grids.iter().map(|g| vec![[[0.0; 3]; 6]; g.usable.len()]).collect();
        for ((grid_index, i), faces) in jobs.iter().zip(results) {
            if let Some(slot) = out.get_mut(*grid_index).and_then(|v| v.get_mut(*i)) {
                *slot = faces;
            }
        }
        out
    }

    /// One whole round over the stored traces, reading only `prev`. Round 0 sets the source and
    /// the one-bounce faces; later rounds only move `faces` forward, borrowing what is beyond
    /// one bounce from the round before.
    fn round(&self, traces: &[Vec<Option<ProbeTrace>>], prev: &[RoomGrid], first: bool, threads: usize) -> Vec<RoomGrid> {
        let mut next: Vec<RoomGrid> = self.grids.clone();
        if first {
            let source = self.faces_of(traces, PassKind::Source, prev, threads);
            let first_faces = self.faces_of(traces, PassKind::First, prev, threads);
            for (grid, (source_faces, first_faces)) in next.iter_mut().zip(source.into_iter().zip(first_faces)) {
                for (i, (slot, first_slot)) in grid.source.iter_mut().zip(grid.first.iter_mut()).enumerate() {
                    if grid.usable.get(i).copied().unwrap_or(false) {
                        *slot = source_faces.get(i).copied().unwrap_or([[0.0; 3]; 6]);
                        *first_slot = first_faces.get(i).copied().unwrap_or([[0.0; 3]; 6]);
                    }
                }
                for (i, slot) in grid.faces.iter_mut().enumerate() {
                    if grid.usable.get(i).copied().unwrap_or(false) {
                        *slot = first_faces.get(i).copied().unwrap_or([[0.0; 3]; 6]);
                    }
                }
            }
            return next;
        }
        let faces = self.faces_of(traces, PassKind::Total, prev, threads);
        for ((grid, faces), prev_grid) in next.iter_mut().zip(faces).zip(prev.iter()) {
            for (i, slot) in grid.faces.iter_mut().enumerate() {
                if grid.usable.get(i).copied().unwrap_or(false) {
                    *slot = faces.get(i).copied().unwrap_or([[0.0; 3]; 6]);
                }
            }
            grid.first = prev_grid.first.clone();
            grid.source = prev_grid.source.clone();
        }
        next
    }
}

/// Run `work` over `jobs` in order, on `threads` threads when there are threads. Results come back in
/// job order, so the answer does not depend on how the work was split.
fn parallel<J, T>(threads: usize, jobs: &[J], work: impl Fn(&J) -> T + Sync + Send) -> Vec<T>
where
    J: Sync + Send,
    T: Send,
{
    if threads < 2 || jobs.len() < 2 || cfg!(target_arch = "wasm32") {
        return jobs.iter().map(work).collect();
    }
    let chunks = threads.min(jobs.len());
    let mut out: Vec<Option<T>> = Vec::new();
    out.resize_with(jobs.len(), || None);
    let work = &work;
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..chunks)
            .map(|c| {
                let start = c * jobs.len() / chunks;
                let end = (c + 1) * jobs.len() / chunks;
                scope.spawn(move || (start, (start..end).enumerate().map(|(offset, i)| (offset, work(&jobs[i]))).collect::<Vec<_>>()))
            })
            .collect();
        for h in handles {
            if let Ok((start, done)) = h.join() {
                for (offset, value) in done {
                    if let Some(slot) = out.get_mut(start + offset) {
                        *slot = Some(value);
                    }
                }
            }
        }
    });
    out.into_iter().enumerate().map(|(i, value)| value.unwrap_or_else(|| work(&jobs[i]))).collect()
}

impl Solver<'_> {
    fn run(&self, threads: usize) -> (Vec<RoomGrid>, u64) {
        let (traces, total_rays) = self.trace_all(threads);
        // One round sets the source and the one-bounce faces. Grid-to-grid rounds were tried:
        // borrowing the pass before at a hit's place overstates it by the 0.4 m the probe
        // stands off the surface, and the rounds drift away from the path tracer. The
        // one-bounce sub-trace at each hit is exact geometry, so it is the answer.
        let mut prev = self.grids.clone();
        prev = self.round(&traces, &prev, true, threads);
        (prev, total_rays)
    }
}

struct Grid {
    grids: Vec<RoomGrid>,
    rays: u64,
}

impl Grid {
    fn stats(&self, seconds: f64, threads: usize) -> ProbeStats {
        ProbeStats {
            seconds,
            rays: self.rays,
            probes: self.grids.iter().map(|g| g.usable.iter().filter(|u| **u).count()).sum(),
            rooms: self.grids.len(),
            threads,
        }
    }

    fn at(&self, point: Vec3, normal: Vec3) -> Option<[f64; 3]> {
        let len = normal.len();
        if !(len > 0.0) || !len.is_finite() {
            return Some([0.0; 3]);
        }
        let n = normal * (1.0 / len);
        let grid = self.grids.iter().find(|g| g.spaces.iter().any(|s| s.holds(Vec2::new(point.x, point.y), point.z)))?;
        grid.interpolate(point).map(|faces| weighted_faces(&faces, n))
    }
}

fn build(scene: &Scene3d, settings: &ProbeSettings, threads: usize) -> Option<Grid> {
    let solver = Solver::build(scene, settings);
    if solver.grids.is_empty() {
        return None;
    }
    let (grids, rays) = solver.run(threads);
    Some(Grid { grids, rays })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchModel, Level, Room, Wall};
    use cadcraft_geom::Vec2;

    /// Energy, by hand: a closed box whose faces all give off 1 and reflect 0.5. Radiance with 0, 1, 2, 3
    /// and 4 bounces is 1, 1.5, 1.75, 1.875 and 1.9375, and never above 2. With reflectance 1 each bounce
    /// adds exactly 1: nothing is gained or lost, to 1 %.
    #[test]
    fn energy() {
        let directions = sphere_directions();
        let series = |rho: f64| {
            let mut out = vec![1.0_f64];
            for _ in 1..=4 {
                let prev = *out.last().unwrap();
                let light = radiance_of_hit([rho; 3], [prev; 3]);
                let faces = face_irradiance(&directions, |_| light);
                out.push(1.0 + faces[4][0]);
            }
            out
        };
        let half = series(0.5);
        for (got, want) in half.iter().zip([1.0, 1.5, 1.75, 1.875, 1.9375]) {
            assert!((got - want).abs() <= 0.01 * want, "rho 0.5: {got} vs {want}");
            assert!(*got <= 2.0, "rho 0.5 never above 2: {got}");
        }
        let full = series(1.0);
        for (step, got) in full.iter().enumerate() {
            assert!((got - (1.0 + step as f64)).abs() <= 0.01 * (1.0 + step as f64), "rho 1 adds exactly 1: {got} at step {step}");
        }
    }

    /// A room 4.8 x 3.8 x 2.4 inside gets 6 x 5 x 3 = 90 usable probes.
    #[test]
    fn grid_of_room_r_is_90() {
        let ring = vec![Vec2::new(0.1, 0.1), Vec2::new(4.9, 0.1), Vec2::new(4.9, 3.9), Vec2::new(0.1, 3.9)];
        let space = Space::new(ArchId(0), &[&ring[..]], 0.0, [0.0, 0.0, 2.4]).unwrap();
        let grid = room_grid(&[space], None).unwrap();
        assert_eq!(grid.counts, [6, 5, 3]);
        assert_eq!(grid.usable.iter().filter(|u| **u).count(), 90);
    }

    /// A room 200 m long grows its cells until it fits in 512 probes.
    #[test]
    fn long_room_fits_in_512() {
        let ring = vec![Vec2::new(0.1, 0.1), Vec2::new(199.9, 0.1), Vec2::new(199.9, 3.9), Vec2::new(0.1, 3.9)];
        let space = Space::new(ArchId(0), &[&ring[..]], 0.0, [0.0, 0.0, 2.4]).unwrap();
        let grid = room_grid(&[space], None).unwrap();
        assert!(grid.counts[0] * grid.counts[1] * grid.counts[2] <= 512, "{:?}", grid.counts);
        assert!((grid.counts[0] as f64) * grid.cell[0] <= 200.0);
    }

    /// A mesh with numbers that are not finite leaves the answer finite.
    #[test]
    fn non_finite_mesh_still_answers() {
        let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
        m.rooms = vec![Room {
            id: ArchId(0),
            polygon: vec![Vec2::new(0.1, 0.1), Vec2::new(4.9, 0.1), Vec2::new(4.9, 3.9), Vec2::new(0.1, 3.9)],
            ..Default::default()
        }];
        for (a, b) in [((0.0, 0.0), (5.0, 0.0)), ((5.0, 0.0), (5.0, 4.0)), ((5.0, 4.0), (0.0, 4.0)), ((0.0, 4.0), (0.0, 0.0))] {
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        let mut scene = crate::build(&m);
        let mut bad = crate::Mesh::new("wall", ArchId(99));
        bad.positions = vec![[f64::NAN as f32, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]].into();
        bad.indices = vec![0, 1, 2, 0, 2, 3].into();
        scene.meshes.push(bad);
        let answer = probe_illuminance(&scene, Vec3::new(2.5, 2.0, 1.0), Vec3::Z, &ProbeSettings::default());
        assert!(answer.lux.is_finite() && answer.lux >= 0.0, "{answer:?}");
    }

    /// A room with one window: the exit belongs to its grid, and the sun and sky through it
    /// light the middle of the room; without the window the same question gives nothing.
    #[test]
    fn a_window_lights_its_room() {
        use cadcraft_doc::arch::{Opening, OpeningKind};
        let model = |window: bool| {
            let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
            m.rooms = vec![Room {
                id: ArchId(0),
                polygon: vec![Vec2::new(0.1, 0.1), Vec2::new(4.9, 0.1), Vec2::new(4.9, 3.9), Vec2::new(0.1, 3.9)],
                ..Default::default()
            }];
            for (a, b) in [((0.0, 0.0), (5.0, 0.0)), ((5.0, 0.0), (5.0, 4.0)), ((5.0, 4.0), (0.0, 4.0)), ((0.0, 4.0), (0.0, 0.0))] {
                let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
                w.height = 2.4;
                m.push_wall(w);
            }
            if window {
                m.openings = vec![Opening {
                    id: ArchId(0),
                    host: ArchId(0),
                    offset: 2.5,
                    width: 1.5,
                    height: 1.2,
                    sill: 0.9,
                    kind: OpeningKind::Window,
                    ..Default::default()
                }];
            }
            crate::build(&m)
        };
        let settings = ProbeSettings {
            sun: Some(Vec3::new(-0.2, -0.75, 0.63).normalized()),
            sun_lux: 100_000.0,
            sun_shadows: true,
            sky: true,
            turbidity: 3.0,
            threads: 4,
        };
        let lit = model(true);
        assert_eq!(Solver::build(&lit, &settings).grids[0].exits.len(), 1, "the window is the room's exit");
        let lit = probe_illuminance(&lit, Vec3::new(2.5, 2.0, 1.0), Vec3::Z, &settings);
        assert!(lit.in_room && lit.lux > 500.0 && lit.lux.is_finite(), "{lit:?}");
        let dark = probe_illuminance(&model(false), Vec3::new(2.5, 2.0, 1.0), Vec3::Z, &settings);
        assert_eq!(dark.lux, 0.0, "{dark:?}");
    }

    /// A point in no room says so.
    #[test]
    fn outside_a_room_says_so() {
        let scene = crate::Scene3d::default();
        let answer = probe_illuminance(&scene, Vec3::new(1.0, 1.0, 1.0), Vec3::Z, &ProbeSettings::default());
        assert!(!answer.in_room && answer.rgb.is_none() && answer.lux == 0.0);
    }
}
