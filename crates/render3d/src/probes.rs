//! Irradiance probes: the light that comes back from walls, floors and ceilings, worked out on a
//! grid per room (phase 41, C1). Numbers only: the shaded picture still takes its flat room light
//! until C2.
//!
//! One grid per room (a room with a sloping ceiling has several [`Space`]s, one grid covers them
//! all): cells no larger than 0.8 m, one probe in the middle of each, at most 512 probes, the cells
//! growing by a quarter until it fits. From each probe 512 fixed directions spread evenly over the
//! ball give hits; an 8 x 8 raster on each exit of the room gives the sky through the windows, which
//! the 512 would meet too seldom. A direction of the 512 that goes through the rectangle of an
//! exit belongs to the raster, whatever it hits. A hit's light is worked out once: place, normal,
//! reflectance, room, and the direct light there (sun, lamps and moon, shadows through glass). Pass
//! 0 is the sky of the raster and reflectance over pi times the direct light of the hits; pass `n`
//! adds reflectance over pi times the grid of pass `n - 1` at the hit, moved 5 cm along its normal
//! and trilinear in its own room. Whole passes read only the pass before, so the order of rooms
//! and threads changes nothing, and no ray is cast after the trace. Each probe keeps the light on
//! six faces; a normal takes the faces it looks at, weighted by its squared components.
//!
//! The sky, sun, moon and lamps are the [`Lighting`] the path tracer gets, so they cannot differ:
//! with an environment the light through an exit is the environment's, without one the gradient
//! of `lights.wgsl` `sky_radiance` (see [`sky_gradient`]). Glass takes [`glass_face`] per face, as
//! `shaders/pt/bsdf.wgsl` does, the same for sun, lamps and sky.

use std::collections::BTreeMap;
use std::time::Instant;

use cadcraft_arch3d::copies::{Copies, WORTH_SHARING};
use cadcraft_arch3d::light::direct_illuminance;
use cadcraft_arch3d::pick::field::{Field, Trees};
use cadcraft_arch3d::spaces::Space;
use cadcraft_arch3d::{Scene3d, exits::Exit};
use cadcraft_doc::ArchId;
use cadcraft_geom::{Vec2, Vec3};

use crate::lit_frame::Lighting;
use crate::pathtrace::scene_gpu::{GpuMaterial, MAT_GLASS, MAT_NO_SHADOW, material_for_scene};
use crate::pathtrace::spec_albedo::spec_albedo_terms;
use crate::pathtrace::{SKY_HORIZON_NITS, SKY_ZENITH_NITS};

/// The largest cell of a probe grid, metres.
const CELL: f64 = 0.8;
/// The most probes in one room.
const MAX_PROBES: usize = 512;
/// The directions of one probe, the same for every probe. With 256 some six go through a door, and the room behind it got
/// a quarter too little.
const DIRECTIONS: usize = 512;
/// Raster points across an exit, each way.
const RASTER: usize = 8;
/// Glass faces one ray may pass through.
const GLASS_MAX: usize = 16;
/// Reflectance above this is cut to it, or a hall of mirrors never settles.
const RHO_MAX: f64 = 0.95;
/// The most passes when nothing else is asked.
const MAX_PASSES: u32 = 32;
/// The passes end when none changes a face by more than this part of the room's brightest.
const SETTLED: f64 = 2e-3;
/// Rays leave a surface this far off it.
const OFFSET: f64 = 1e-4;
/// How far a hit is stepped along its normal, the side the ray came from, to learn which room it
/// belongs to. A face in the middle of a wall (a frame, a pane's neighbour) needs more than the
/// wall's half thickness, so the step grows until a room's outline holds the place.
const ROOM_STEPS: [f64; 5] = [0.03, 0.08, 0.15, 0.25, 0.4];
/// How far a hit is stepped along its normal to read the grid of the pass before.
const HIT_STEP: f64 = 0.05;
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
#[derive(Clone, Debug)]
pub struct ProbeOptions {
    /// The most passes after pass 0. They end sooner once the light has settled ([`SETTLED`]), so this is a
    /// limit and not a quality: a white room needs some 30 and a dark one 3.
    pub bounces: u32,
    /// Threads for the trace and the passes; 0 asks for as many as the machine has, up to 8.
    pub threads: usize,
    /// Test hook on a hit's light: replaces its direct light and its reflectance, given the
    /// material's albedo. The energy test makes every face give off 1 through it; `None` in use.
    pub hit_light: Option<fn([f64; 3]) -> ([f64; 3], [f64; 3])>,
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

/// One probe answer: the whole light at the point (`rgb`, and `lux` its luminance), or `rgb: None`
/// with `in_room: false` when the point is in no room or its room has no grid (the caller then
/// gives the direct light).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProbeAnswer {
    pub rgb: Option<[f64; 3]>,
    pub lux: f64,
    pub in_room: bool,
    pub stats: ProbeStats,
}

impl Default for ProbeOptions {
    fn default() -> Self {
        ProbeOptions { bounces: MAX_PASSES, threads: 0, hit_light: None }
    }
}

/// The irradiance probes give at `point` on a surface facing `normal`, the whole light: the grid's
/// bounced light plus the direct light at the point through glass.
pub fn probe_illuminance(scene: &Scene3d, lighting: &Lighting, point: Vec3, normal: Vec3, options: &ProbeOptions) -> ProbeAnswer {
    let start = Instant::now();
    let threads = resolve_threads(options.threads);
    let rooms = room_ids(scene);
    let in_room = point.is_finite() && scene.spaces.iter().any(|s| s.holds(Vec2::new(point.x, point.y), point.z));
    if !in_room {
        return ProbeAnswer {
            in_room: false,
            stats: ProbeStats { seconds: start.elapsed().as_secs_f64(), rooms: rooms.len(), threads, ..ProbeStats::default() },
            ..ProbeAnswer::default()
        };
    }
    let Some(solver) = Solver::build(scene, lighting, options) else {
        return ProbeAnswer {
            in_room: true,
            stats: ProbeStats { seconds: start.elapsed().as_secs_f64(), rooms: rooms.len(), threads, ..ProbeStats::default() },
            ..ProbeAnswer::default()
        };
    };
    let (grids, mut rays) = solver.run(threads);
    let Some(faces) =
        grids.iter().find(|g| g.spaces.iter().any(|s| s.holds(Vec2::new(point.x, point.y), point.z))).and_then(|g| g.interpolate(point))
    else {
        // In a space, but its room has no grid (no ceiling space): the probes cannot answer
        // there, and the caller gives the direct light instead.
        return ProbeAnswer {
            in_room: false,
            stats: ProbeStats {
                seconds: start.elapsed().as_secs_f64(),
                rays,
                probes: grids.iter().map(|g| g.usable.iter().filter(|u| **u).count()).sum(),
                rooms: grids.len(),
                threads,
            },
            ..ProbeAnswer::default()
        };
    };
    let len = normal.len();
    if !(len > 0.0) || !len.is_finite() {
        return ProbeAnswer {
            rgb: Some([0.0; 3]),
            lux: 0.0,
            in_room: true,
            stats: ProbeStats {
                seconds: start.elapsed().as_secs_f64(),
                rays,
                probes: grids.iter().map(|g| g.usable.iter().filter(|u| **u).count()).sum(),
                rooms: grids.len(),
                threads,
            },
            ..ProbeAnswer::default()
        };
    }
    let n = normal * (1.0 / len);
    let mut rgb = weighted_faces(&faces, n);
    let (direct, direct_rays) = solver.direct(point, n);
    rays += direct_rays;
    for k in 0..3 {
        rgb[k] += direct[k];
    }
    ProbeAnswer {
        rgb: Some(rgb),
        lux: luminance(rgb),
        in_room: true,
        stats: ProbeStats {
            seconds: start.elapsed().as_secs_f64(),
            rays,
            probes: grids.iter().map(|g| g.usable.iter().filter(|u| **u).count()).sum(),
            rooms: grids.len(),
            threads,
        },
        ..ProbeAnswer::default()
    }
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

/// The path tracer's sky without an environment: the gradient of `lights.wgsl` `sky_radiance`,
/// from [`SKY_HORIZON_NITS`] at the horizon to [`SKY_ZENITH_NITS`] overhead by the square root of
/// `d.z`, nothing below the horizon. The constants are the shader's, from `pathtrace/mod.rs`.
fn sky_gradient(d: Vec3) -> [f64; 3] {
    if d.z < 0.0 {
        return [0.0; 3];
    }
    let t = d.z.sqrt().clamp(0.0, 1.0);
    let v = f64::from(SKY_HORIZON_NITS) + (f64::from(SKY_ZENITH_NITS) - f64::from(SKY_HORIZON_NITS)) * t;
    [v; 3]
}

/// The radiance of the sky along unit `d`: the environment's when there is one, else the
/// gradient when the path tracer would draw it (a sun is present and the sky is on), else black.
fn sky_radiance(lighting: &Lighting, d: Vec3) -> [f64; 3] {
    if let Some(environment) = &lighting.environment {
        return environment.radiance([d.x as f32, d.y as f32, d.z as f32]).map(f64::from);
    }
    if lighting.sun.is_some() && lighting.look.sky.on { sky_gradient(d) } else { [0.0; 3] }
}

/// What one face of glass lets through of light arriving at cosine `c` and going straight on:
/// `shaders/pt/bsdf.wgsl` `glass_face`, with `trans_fresnel` from `bsdf_trans.wgsl`. The tint and
/// the index are the material's own, the glazing's 1.756 and tint when it is an opening's glass.
fn glass_face(m: &GpuMaterial, c: f64) -> [f64; 3] {
    let ior = if m.ior >= 1.0 { f64::from(m.ior) } else { 1.5 };
    let c = c.clamp(0.0, 1.0);
    let e = 1.0 / ior;
    let sin2t = e * e * (1.0 - c * c).max(0.0);
    let f = if sin2t >= 1.0 {
        1.0
    } else {
        let cost = (1.0 - sin2t).sqrt();
        let rs = (e * c - cost) / (e * c + cost);
        let rp = (c - e * cost) / (c + e * cost);
        0.5 * (rs * rs + rp * rp)
    };
    let transmission = f64::from(m.transmission).clamp(0.0, 1.0);
    [0, 1, 2].map(|k| f64::from(m.albedo[k]) * transmission * ((1.0 - f).max(0.0) / (1.0 + f)).sqrt())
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
}

#[derive(Clone, Copy, Debug)]
struct OwnedExit {
    exit: Exit,
    outward: Vec3,
}

impl RoomGrid {
    fn centre(&self, index: usize) -> Vec3 {
        let (k, j, i) = (index % self.counts[2], index / self.counts[2] % self.counts[1], index / (self.counts[1] * self.counts[2]));
        Vec3::new(
            self.min[0] + (i as f64 + 0.5) * self.cell[0],
            self.min[1] + (j as f64 + 0.5) * self.cell[1],
            self.min[2] + (k as f64 + 0.5) * self.cell[2],
        )
    }

    /// The faces at `p`, trilinearly between the eight probe centres around it. Past the outer
    /// centres the trend of the two nearest centres continues (a wall hit reads less than the
    /// row beside it, not the row itself), never below zero.
    fn interpolate(&self, p: Vec3) -> Option<[[f64; 3]; 6]> {
        let pairs: [(usize, usize, f64, f64); 3] = [0, 1, 2].map(|k| {
            let u = ([p.x, p.y, p.z][k] - self.min[k]) / self.cell[k] - 0.5;
            axis_pair(self.counts[k], u)
        });
        // The trend needs all eight: with one missing (a sloping ceiling, a corner) the weights left can
        // sum to next to nothing, and what they are divided by then blows the light up.
        let whole = (0..8usize).all(|n| {
            let [i, j, k] = [axis_index(pairs[0], n & 1), axis_index(pairs[1], n >> 1 & 1), axis_index(pairs[2], n >> 2)];
            self.usable.get((i * self.counts[1] + j) * self.counts[2] + k).copied().unwrap_or(false)
        });
        let pairs = if whole { pairs } else { pairs.map(|(i, j, a, b)| (i, j, a.clamp(0.0, 1.0), b.clamp(0.0, 1.0))) };
        let mut faces = [[0.0; 3]; 6];
        let mut weight_sum = 0.0;
        for a in 0..2 {
            for b in 0..2 {
                for c in 0..2 {
                    let [i, j, k] = [axis_index(pairs[0], a), axis_index(pairs[1], b), axis_index(pairs[2], c)];
                    let index = (i * self.counts[1] + j) * self.counts[2] + k;
                    if !self.usable.get(index).copied().unwrap_or(false) {
                        continue;
                    }
                    let w = axis_weight(pairs[0], a) * axis_weight(pairs[1], b) * axis_weight(pairs[2], c);
                    weight_sum += w;
                    if let Some(probe_faces) = self.faces.get(index) {
                        for face in 0..6 {
                            for ch in 0..3 {
                                faces[face][ch] += w * probe_faces[face][ch];
                            }
                        }
                    }
                }
            }
        }
        if weight_sum > 1e-9 {
            return Some(faces.map(|f| f.map(|v| (v / weight_sum).max(0.0))));
        }
        // No usable neighbour: the nearest usable probe of this room, or none.
        self.nearest_usable(p)
    }

    /// Whether `next`, the pass after this one, brings nothing worth another.
    fn settled(&self, next: &RoomGrid) -> bool {
        let values = |g: &'_ RoomGrid| g.faces.iter().flatten().flatten().copied().collect::<Vec<f64>>();
        let (a, b) = (values(self), values(next));
        let brightest = b.iter().copied().fold(0.0, f64::max);
        a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= SETTLED * brightest)
    }

    fn nearest_usable(&self, p: Vec3) -> Option<[[f64; 3]; 6]> {
        let mut best: Option<(f64, usize)> = None;
        for (i, usable) in self.usable.iter().enumerate() {
            if *usable {
                let d = (self.centre(i) - p).len();
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
        best.and_then(|(_, i)| self.faces.get(i).copied())
    }
}

/// The two centres an axis's coordinate `u` (0 at the first centre) blends between, with their
/// weights: the bracketing pair inside, the outer pair with a weight past 1 outside, so a linear
/// field is given back everywhere. `(first, second, first weight, second weight)`.
fn axis_pair(count: usize, u: f64) -> (usize, usize, f64, f64) {
    if count <= 1 || !u.is_finite() {
        return (0, 0, 1.0, 0.0);
    }
    let last = count - 1;
    if u <= 0.0 {
        (0, 1, 1.0 - u, u)
    } else if u >= last as f64 {
        (last - 1, last, last as f64 - u, u - (last - 1) as f64)
    } else {
        let i0 = u.floor() as usize;
        let frac = u - i0 as f64;
        (i0, i0 + 1, 1.0 - frac, frac)
    }
}

/// The centre `axis_pair` picks for side `a` (0 = first, 1 = second).
fn axis_index(pair: (usize, usize, f64, f64), a: usize) -> usize {
    if a == 0 { pair.0 } else { pair.1 }
}

/// The weight `axis_pair` gives side `a` (0 = first, 1 = second).
fn axis_weight(pair: (usize, usize, f64, f64), a: usize) -> f64 {
    if a == 0 { pair.2 } else { pair.3 }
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

/// The floor surface of a room: a space starts at the underside of the floor slab, and the grid is the room
/// above the floor, not the slab below it. A room open to the one below has no floor of its own and
/// takes the lowest under it; the floor of a storey above is never this room's.
fn floor_top(scene: &Scene3d, spaces: &[Space]) -> Option<f64> {
    let room = spaces.first()?.room;
    let low = spaces.iter().map(|s| s.low).fold(f64::INFINITY, f64::min);
    let corners = || spaces.iter().flat_map(|s| s.edges.iter().map(move |e| (s, e[0], e[1])));
    let top = corners().map(|(s, x, y)| s.ceiling[0] * x + s.ceiling[1] * y + s.ceiling[2]).fold(f64::NEG_INFINITY, f64::max);
    let span =
        |at: fn(&(&Space, f64, f64)) -> f64| corners().map(|c| at(&c)).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], v| [a.min(v), b.max(v)]);
    let (x, y) = (span(|c| c.1), span(|c| c.2));
    let floors = || {
        let floors = scene.meshes.iter().filter(|m| cadcraft_arch3d::probe::part_of(m) == "floor").map(|m| (m.object, m.bounds()));
        floors.filter(|(_, b)| b.max[2].is_finite() && b.max[2] > low && b.max[2] < top)
    };
    let own = floors().filter(|(object, _)| *object == room).map(|(_, b)| b.max[2]).reduce(f64::max);
    let under = || floors().filter(|(_, b)| b.min[0] < x[1] && b.max[0] > x[0] && b.min[1] < y[1] && b.max[1] > y[0]).map(|(_, b)| b.max[2]);
    own.or_else(|| under().reduce(f64::min))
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
            top = top.max(s.ceiling[0] * x + s.ceiling[1] * y + s.ceiling[2] - cadcraft_arch3d::spaces::CEILING_SLACK);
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
    })
}

/// 512 directions spread evenly over the ball, the same for every probe.
fn sphere_directions() -> Vec<Vec3> {
    let n = DIRECTIONS;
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

/// Where the point (`i`, `j`) of an exit's raster stands, 0 to 1 along its two sides: in its own cell, each
/// row and column shifted by another part of a cell. Points in straight lines miss a window's post
/// altogether from one probe and lose a whole eighth of the window to it from the next.
fn raster_place(i: usize, j: usize) -> [f64; 2] {
    const GOLDEN: f64 = 0.618_033_988_749_894_9;
    let shifted = |cell: usize, other: usize| (cell as f64 + ((other as f64 + 0.5) * GOLDEN).fract()) / RASTER as f64;
    [shifted(i, j), shifted(j, i)]
}

/// What each material sends back of the light that falls on it from all round: its own colour and the gloss over it,
/// as `shaders/pt/bsdf.wgsl` `bsdf_lobes` shares them out. A painted wall sends back some 5 % more than
/// its paint, a black one those 5 %, which over the bounces is a sixth of the light of a room.
fn reflectances(materials: &[GpuMaterial]) -> Vec<[f64; 3]> {
    // Per roughness, the two coefficients of the gloss over the hemisphere, weighted by the cosine: the middle of
    // equal parts of the squared cosine. The coefficients are slow to work out and a house has few roughnesses.
    const PARTS: usize = 4;
    let mut gloss: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
    let finite = |v: f32| if v.is_finite() { f64::from(v).clamp(0.0, 1.0) } else { 0.0 };
    materials
        .iter()
        .map(|m| {
            let (albedo, metal) = (m.albedo.map(finite), finite(m.metallic));
            let dielectric = if m.ior > 0.0 { if m.ior > 1.0 { f64::from((m.ior - 1.0) / (m.ior + 1.0)).powi(2) } else { 0.0 } } else { 0.04 };
            let (a, b) = if dielectric > 0.0 || metal > 0.0 {
                let rough = finite(m.roughness);
                *gloss.entry((rough as f32).to_bits()).or_insert_with(|| {
                    let at = |i: usize| spec_albedo_terms(rough, ((i as f64 + 0.5) / PARTS as f64).sqrt());
                    (0..PARTS).map(at).fold((0.0, 0.0), |sum, (a, b)| (sum.0 + a / PARTS as f64, sum.1 + b / PARTS as f64))
                })
            } else {
                (0.0, 0.0)
            };
            albedo.map(|c| {
                let f0 = dielectric + (c - dielectric) * metal;
                let e = f0 * a + (1.0 - f0) * b;
                (c * (1.0 - metal) * (1.0 - e) + e).clamp(0.0, RHO_MAX)
            })
        })
        .collect()
}

/// The radiance a hit sends back: reflectance over pi times the light that falls on it.
fn radiance_of_hit(albedo: [f64; 3], irradiance: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| albedo[k] / std::f64::consts::PI * irradiance[k])
}

/// A directional light of the path tracer: the sun, or the moon.
#[derive(Clone, Copy, Debug)]
struct Directional {
    dir: Vec3,
    lux: f64,
    shadows: bool,
}

/// What a trace meets: an opaque surface, or the open air past glass.
#[derive(Clone, Copy, Debug)]
enum Traced {
    Hit(HitRecord),
    Escape { weight: [f64; 3] },
}

/// An opaque hit, with its direct light (sun, lamps and moon, shadows through glass) and, when it
/// is outdoors or in no room, the open sky's light on its normal, each worked out once.
#[derive(Clone, Copy, Debug)]
struct HitRecord {
    point: Vec3,
    normal: Vec3,
    albedo: [f64; 3],
    room: Option<usize>,
    weight: [f64; 3],
    direct: [f64; 3],
    open_sky: [f64; 3],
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

struct Solver<'a> {
    scene: &'a Scene3d,
    field: Field,
    materials: Vec<GpuMaterial>,
    /// Per mesh, the part of the light from all round that its material sends back ([`reflectances`]).
    reflectance: Vec<[f64; 3]>,
    lighting: &'a Lighting,
    options: &'a ProbeOptions,
    grids: Vec<RoomGrid>,
    directions: Vec<Vec3>,
    directionals: Vec<Directional>,
    /// Per fixture light of `scene.lights`: its RGB per lux (colour over its luminance) and its place.
    lamps: Vec<([f64; 3], Vec3)>,
}

impl<'a> Solver<'a> {
    fn build(scene: &'a Scene3d, lighting: &'a Lighting, options: &'a ProbeOptions) -> Option<Solver<'a>> {
        let mut grids: Vec<RoomGrid> = Vec::new();
        for room in room_ids(scene) {
            let spaces: Vec<Space> = scene.spaces.iter().filter(|s| s.room == room).cloned().collect();
            let floor = floor_top(scene, &spaces);
            if let Some(grid) = room_grid(&spaces, floor) {
                grids.push(grid);
            }
        }
        if grids.is_empty() {
            return None;
        }
        let materials: Vec<GpuMaterial> = scene.meshes.iter().map(|m| material_for_scene(scene, &m.material)).collect();
        let mut solver = Solver {
            scene,
            reflectance: reflectances(&materials),
            field: Trees::default().over(scene, &Copies::of(scene, WORTH_SHARING)),
            materials,
            lighting,
            options,
            grids,
            directions: sphere_directions(),
            directionals: directionals(lighting),
            lamps: scene
                .lights
                .iter()
                .map(|light| {
                    let lum = luminance(light.color);
                    let tint = if lum.is_finite() && lum > 0.0 { light.color.map(|c| c / lum) } else { [0.0; 3] };
                    (tint, light.position)
                })
                .collect(),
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
        Some(solver)
    }

    fn room_at(&self, p: Vec3) -> Option<usize> {
        self.scene.spaces.iter().find(|s| s.holds(Vec2::new(p.x, p.y), p.z)).and_then(|s| self.grids.iter().position(|g| g.room == s.room))
    }

    /// The triangle's unit normal, from its corners in scene space.
    fn tri_normal(&self, mesh: usize, tri: usize) -> Option<Vec3> {
        let m = self.scene.meshes.get(mesh)?;
        let idx = m.indices.get(tri * 3..tri * 3 + 3)?;
        let at = |k: usize| {
            let p = m.positions.get(idx[k] as usize)?;
            let v = Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            v.is_finite().then_some(v)
        };
        let (a, b, c) = (at(0)?, at(1)?, at(2)?);
        let n = (b - a).cross(c - a);
        let len = n.len();
        (len.is_finite() && len > 0.0).then_some(n * (1.0 / len))
    }

    /// Trace through glass. Returns the outcome and the number of rays cast.
    ///
    /// Every face of glass takes `glass_face`, as `bsdf_sample_pane` does on entry and on
    /// leaving: a pane's two faces together let about 0.80 through, and a second pane takes
    /// it again. The second face of a pane sees the ray at the refracted cosine (Snell), so
    /// its Fresnel loss is smaller than the entry's. Shadow rays in [`clear`](Self::clear)
    /// take it per face at the geometric cosine, as `visibility` does.
    fn trace(&self, origin: Vec3, dir: Vec3, max_t: f64) -> (Traced, u64) {
        let mut count = 0u64;
        let mut from = origin;
        let mut weight = [1.0; 3];
        let mut remaining = max_t;
        let mut glass = 0;
        /// Cosine and normal at the entry face of the pane the ray is inside, or `None` between
        /// panes. A side face of the thin pane box is passed through untouched.
        let mut pane_entry: Option<(f64, Vec3)> = None;
        loop {
            count += 1;
            let Some(hit) = self.field.ray_hit(from, dir, remaining) else {
                return (Traced::Escape { weight }, count);
            };
            let Some(mat) = self.materials.get(hit.mesh) else {
                return (Traced::Escape { weight }, count);
            };
            let normal = self.tri_normal(hit.mesh, hit.tri).unwrap_or(-dir);
            if mat.flags & MAT_NO_SHADOW != 0 {
                from = hit.point + dir * OFFSET;
                remaining = (remaining - hit.distance - OFFSET).max(0.0);
                if remaining <= 0.0 {
                    return (Traced::Escape { weight }, count);
                }
                continue;
            }
            if mat.flags & MAT_GLASS != 0 && glass < GLASS_MAX {
                glass += 1;
                let cos_i = dir.dot(normal).abs();
                // A side face of the thin pane box: the ray goes straight on through the pane,
                // as `bsdf_sample_pane` does for a thin sheet, with no second Fresnel loss.
                if let Some((_, entry_normal)) = pane_entry {
                    if entry_normal.dot(normal).abs() < 0.7 {
                        from = hit.point + dir * OFFSET;
                        remaining = (remaining - hit.distance - OFFSET).max(0.0);
                        if remaining <= 0.0 {
                            return (Traced::Escape { weight }, count);
                        }
                        continue;
                    }
                }
                let cos = match pane_entry.take() {
                    // The second face of the pane the ray entered: the refracted cosine.
                    Some((entry, _)) if hit.distance <= 0.03 => {
                        let ior = if mat.ior >= 1.0 { f64::from(mat.ior) } else { 1.5 };
                        (1.0 - (1.0 - entry * entry).max(0.0) / (ior * ior)).max(0.0).sqrt()
                    }
                    _ => {
                        pane_entry = Some((cos_i, normal));
                        cos_i
                    }
                };
                let face = glass_face(mat, cos);
                for k in 0..3 {
                    weight[k] *= face[k];
                }
                from = hit.point + dir * OFFSET;
                remaining = (remaining - hit.distance - OFFSET).max(0.0);
                if remaining <= 0.0 {
                    return (Traced::Escape { weight }, count);
                }
                continue;
            }
            pane_entry = None;
            let mut normal = normal;
            if normal.dot(dir) > 0.0 {
                normal = -normal;
            }
            let albedo = [f64::from(mat.albedo[0]), f64::from(mat.albedo[1]), f64::from(mat.albedo[2])];
            // The room is on the side the ray came from: along the normal, in growing steps.
            // A face in the wall plane (a header's underside) never leaves the wall that way, so
            // only then step back along the ray, which came from the room. A hit beyond glass
            // (through a window) is outside: one small step along the normal only, so the outer
            // face of the wall is not mistaken for the room behind it.
            let room = if glass > 0 {
                self.room_at(hit.point + normal * ROOM_STEPS[0])
            } else {
                ROOM_STEPS
                    .iter()
                    .find_map(|step| self.room_at(hit.point + normal * *step))
                    .or_else(|| ROOM_STEPS.iter().find_map(|step| self.room_at(hit.point - dir * *step)))
            };
            let (direct, albedo) = match self.options.hit_light {
                Some(hook) => hook(albedo),
                None => (self.direct(hit.point, normal).0, self.reflectance.get(hit.mesh).copied().unwrap_or([0.0; 3])),
            };
            let open_sky = if room.is_none() { self.open_sky(normal) } else { [0.0; 3] };
            return (Traced::Hit(HitRecord { point: hit.point, normal, albedo, room, weight, direct, open_sky }), count);
        }
    }

    /// Whether `from` to `toward` is open: glass lets a share through, an opaque hit blocks.
    /// Returns the share and the number of rays cast.
    fn clear(&self, from: Vec3, toward: Vec3) -> ([f64; 3], u64) {
        let d = toward - from;
        let dist = d.len();
        if !(dist > 0.0) || !dist.is_finite() {
            return ([0.0; 3], 0);
        }
        let dir = d * (1.0 / dist);
        let mut count = 0u64;
        let mut from = from;
        let mut remaining = dist;
        let mut weight = [1.0; 3];
        let mut glass = 0;
        loop {
            count += 1;
            let Some(hit) = self.field.ray_hit(from, dir, remaining) else { return (weight, count) };
            let Some(mat) = self.materials.get(hit.mesh) else { return (weight, count) };
            if mat.flags & MAT_NO_SHADOW != 0 {
                from = hit.point + dir * OFFSET;
                remaining = (remaining - hit.distance - OFFSET).max(0.0);
                if remaining <= 0.0 {
                    return (weight, count);
                }
                continue;
            }
            if mat.flags & MAT_GLASS != 0 && glass < GLASS_MAX {
                glass += 1;
                let normal = self.tri_normal(hit.mesh, hit.tri).unwrap_or(-dir);
                let face = glass_face(mat, dir.dot(normal).abs());
                for k in 0..3 {
                    weight[k] *= face[k];
                }
                from = hit.point + dir * OFFSET;
                remaining = (remaining - hit.distance - OFFSET).max(0.0);
                if remaining <= 0.0 {
                    return (weight, count);
                }
                continue;
            }
            return ([0.0; 3], count);
        }
    }

    /// The direct light falling on `point` facing `normal`: sun, moon and lamps, with shadows
    /// through glass. Returns the light and the number of shadow rays cast.
    fn direct(&self, point: Vec3, normal: Vec3) -> ([f64; 3], u64) {
        let mut out = [0.0; 3];
        let mut rays = 0u64;
        for light in &self.directionals {
            let cos = normal.dot(light.dir).max(0.0);
            if cos <= 0.0 || !light.lux.is_finite() || light.lux <= 0.0 {
                continue;
            }
            let share = if light.shadows {
                let (w, counted) = self.clear(point + normal * OFFSET, point + light.dir * 1e6);
                rays += counted;
                w
            } else {
                [1.0; 3]
            };
            for k in 0..3 {
                out[k] += light.lux * cos * share[k];
            }
        }
        for (light, (tint, position)) in self.scene.lights.iter().zip(&self.lamps) {
            let lux = direct_illuminance(light, point, normal);
            if !(lux > 0.0) || !lux.is_finite() {
                continue;
            }
            let (share, counted) = self.clear(point + normal * OFFSET, *position);
            rays += counted;
            for k in 0..3 {
                out[k] += lux * share[k] * tint[k];
            }
        }
        (out, rays)
    }

    /// The open sky's irradiance on a surface facing `normal`: the sky of every direction of the
    /// 512, weighted by its cosine. For a hit outdoors or in no room, in place of a grid.
    fn open_sky(&self, normal: Vec3) -> [f64; 3] {
        let mut out = [0.0; 3];
        for &d in &self.directions {
            let c = d.dot(normal).max(0.0);
            if c <= 0.0 {
                continue;
            }
            let radiance = sky_radiance(self.lighting, d);
            for k in 0..3 {
                out[k] += radiance[k] * c * 4.0 * std::f64::consts::PI / DIRECTIONS as f64;
            }
        }
        out
    }

    /// Whether the ray from `from` along `dir` goes through the rectangle of any of `exits`:
    /// such a direction belongs to the raster, whatever the ray hits.
    fn through_exit(from: Vec3, dir: Vec3, exits: &[OwnedExit]) -> bool {
        for owned in exits {
            let Exit { corner, along, up } = owned.exit;
            let n = owned.outward;
            let denom = dir.dot(n);
            if !(denom > 0.0) {
                continue;
            }
            let t = (Vec3::new(corner[0] - from.x, corner[1] - from.y, corner[2] - from.z)).dot(n) / denom;
            if !(t > 0.0) || !t.is_finite() {
                continue;
            }
            let p = from + dir * t - Vec3::new(corner[0], corner[1], corner[2]);
            let a = Vec3::new(along[0], along[1], along[2]);
            let b = Vec3::new(up[0], up[1], up[2]);
            let cross = a.cross(b).dot(n);
            if !(cross.abs() > 0.0) {
                continue;
            }
            let u = p.cross(b).dot(n) / cross;
            let v = a.cross(p).dot(n) / cross;
            if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                return true;
            }
        }
        false
    }

    /// Trace one probe once: its 512 directions, less those through its room's exits, and its
    /// exits' rasters. The passes read these.
    fn trace_probe(&self, grid_index: usize, probe: Vec3) -> (ProbeTrace, u64) {
        let mut trace = ProbeTrace { sphere: Vec::new(), raster: Vec::new() };
        let mut rays = 0u64;
        let Some(grid) = self.grids.get(grid_index) else { return (trace, rays) };
        for &d in &self.directions {
            if Self::through_exit(probe, d, &grid.exits) {
                continue;
            }
            let (traced, counted) = self.trace(probe, d, 1e6);
            rays += counted;
            if let Traced::Hit(hit) = traced {
                trace.sphere.push((d, hit));
            }
        }
        for owned in &grid.exits {
            let area = len3(owned.exit.along) * len3(owned.exit.up) / (RASTER as f64 * RASTER as f64);
            for i in 0..RASTER {
                for j in 0..RASTER {
                    let [u, v] = raster_place(i, j);
                    let Exit { corner, along, up } = owned.exit;
                    let [x, y, z] = [0, 1, 2].map(|k| corner[k] + along[k] * u + up[k] * v);
                    let q = Vec3::new(x, y, z);
                    let to = q - probe;
                    let dist = to.len();
                    if !(dist > 0.0) || !dist.is_finite() {
                        continue;
                    }
                    let dir = to * (1.0 / dist);
                    let solid = area * dir.dot(owned.outward).max(0.0) / (dist * dist);
                    if solid <= 0.0 {
                        continue;
                    }
                    let (traced, counted) = self.trace(probe, dir, 1e6);
                    rays += counted;
                    match traced {
                        Traced::Escape { weight } => {
                            let radiance = sky_radiance(self.lighting, dir);
                            trace.raster.push((
                                dir,
                                solid,
                                RasterLight::Sky([radiance[0] * weight[0], radiance[1] * weight[1], radiance[2] * weight[2]]),
                            ));
                        }
                        Traced::Hit(hit) => trace.raster.push((dir, solid, RasterLight::Surface(hit))),
                    }
                }
            }
        }
        (trace, rays)
    }

    /// The irradiance a hit sees in this pass: its direct light, plus the grid of the pass before
    /// at the hit (5 cm along its normal, trilinear in its own room), or the open sky when the
    /// hit is outdoors or in no room. Pass 0 takes the direct light only.
    fn hit_irradiance(&self, hit: &HitRecord, prev: Option<&[RoomGrid]>) -> [f64; 3] {
        let mut light = hit.direct;
        let Some(prev) = prev else { return light };
        match hit.room {
            Some(room) => {
                if let Some(grid) = prev.get(room) {
                    let faces = grid.interpolate(hit.point + hit.normal * HIT_STEP);
                    if let Some(faces) = faces {
                        let w = weighted_faces(&faces, hit.normal);
                        for k in 0..3 {
                            light[k] += w[k];
                        }
                    }
                }
            }
            None => {
                for k in 0..3 {
                    light[k] += hit.open_sky[k];
                }
            }
        }
        light
    }

    /// One probe's faces from its stored trace, reading only `prev` (none for pass 0).
    fn faces_from_trace(&self, trace: &ProbeTrace, prev: Option<&[RoomGrid]>) -> [[f64; 3]; 6] {
        let mut faces = [[0.0; 3]; 6];
        for (d, hit) in &trace.sphere {
            let light = radiance_of_hit(hit.albedo, self.hit_irradiance(hit, prev));
            for (face, axis) in AXES.iter().enumerate() {
                let c = d.dot(*axis);
                if c > 0.0 {
                    for k in 0..3 {
                        faces[face][k] += light[k] * hit.weight[k] * c * 4.0 * std::f64::consts::PI / DIRECTIONS as f64;
                    }
                }
            }
        }
        for (dir, solid, light) in &trace.raster {
            let radiance = match light {
                RasterLight::Sky(radiance) => *radiance,
                RasterLight::Surface(hit) => {
                    let r = radiance_of_hit(hit.albedo, self.hit_irradiance(hit, prev));
                    [0, 1, 2].map(|k| r[k] * hit.weight[k])
                }
            };
            for (face, axis) in AXES.iter().enumerate() {
                let c = dir.dot(*axis);
                if c > 0.0 {
                    for k in 0..3 {
                        faces[face][k] += radiance[k] * c * solid;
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

    /// One whole pass over the stored traces, reading only `prev` (none for pass 0).
    fn pass(&self, traces: &[Vec<Option<ProbeTrace>>], prev: Option<&[RoomGrid]>, threads: usize) -> Vec<RoomGrid> {
        let jobs: Vec<(usize, usize)> = self
            .grids
            .iter()
            .enumerate()
            .flat_map(|(g, grid)| grid.usable.iter().enumerate().filter(|(_, u)| **u).map(move |(i, _)| (g, i)))
            .collect();
        let results = parallel(threads, &jobs, |job| traces[job.0][job.1].as_ref().map_or([[0.0; 3]; 6], |t| self.faces_from_trace(t, prev)));
        let mut next: Vec<RoomGrid> = self.grids.clone();
        for ((grid_index, i), faces) in jobs.iter().zip(results) {
            if let Some(grid) = next.get_mut(*grid_index) {
                if let Some(slot) = grid.faces.get_mut(*i) {
                    *slot = faces;
                }
            }
        }
        next
    }

    fn run(&self, threads: usize) -> (Vec<RoomGrid>, u64) {
        let (traces, rays) = self.trace_all(threads);
        let mut current = self.pass(&traces, None, threads);
        for _ in 1..=self.options.bounces {
            let next = self.pass(&traces, Some(&current), threads);
            let settled = current.iter().zip(&next).all(|(a, b)| a.settled(b));
            current = next;
            if settled {
                break;
            }
        }
        (current, rays)
    }
}

/// The sun and the moon as the path tracer's frame takes them: the sun when it is on, above the
/// horizon and no moon is up, with the look's lux and its shadow flag; the moon when the path
/// tracer has one, always shadowed.
fn directionals(lighting: &Lighting) -> Vec<Directional> {
    let mut out = Vec::new();
    if let Some((dir, lux)) = lighting.moon {
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        if len.is_finite() && len > 0.0 && lux.is_finite() && lux > 0.0 && dir[2] > 0.0 {
            out.push(Directional { dir: Vec3::new(dir[0] / len, dir[1] / len, dir[2] / len), lux: f64::from(lux), shadows: true });
        }
    }
    if lighting.moon.is_none() {
        if let Some(sun) = lighting.sun {
            let d = sun.normalized().dir;
            if lighting.look.sun.on && d[2] > 0.0 {
                let lux = lighting.look.sun.intensity;
                if lux.is_finite() && lux > 0.0 {
                    out.push(Directional {
                        dir: Vec3::new(f64::from(d[0]), f64::from(d[1]), f64::from(d[2])),
                        lux,
                        // The frame casts sun shadows whenever the look has them, default sun or not.
                        shadows: lighting.look.sun.shadows,
                    });
                }
            }
        }
    }
    out
}

fn len3(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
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

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_arch3d::MaterialDef;
    use cadcraft_doc::ArchId;
    use cadcraft_geom::Vec2;

    /// Energy, by hand, through the real solver: a closed box of six faces with a room and its
    /// space. The test hook makes every face give off 1 (direct light pi over reflectance), so
    /// the faces of every usable probe divided by pi are 1, 1.5, 1.75, 1.875 and 1.9375 for
    /// bounces 0 to 4 with reflectance 0.5, and 1, 2, 3, 4, 5 with reflectance 1.
    #[test]
    fn energy_through_the_solver() {
        let box_scene = |rho: f32| {
            let quad = |a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| -> Vec<[f32; 3]> {
                [a, b, c, d].map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).to_vec()
            };
            let faces: [([f64; 3], [f64; 3], [f64; 3], [f64; 3]); 6] = [
                ([-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]),
                ([-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, -1.0, 1.0]),
                ([-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, -1.0, -1.0]),
                ([1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [1.0, -1.0, 1.0]),
                ([-1.0, 1.0, -1.0], [-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0]),
                ([-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, 1.0, 1.0], [-1.0, -1.0, 1.0]),
            ];
            let mut meshes = Vec::new();
            for (i, (a, b, c, d)) in faces.iter().enumerate() {
                let mut m = cadcraft_arch3d::Mesh::new("energy", ArchId(i as u32));
                m.positions = quad(*a, *b, *c, *d).into();
                m.indices = vec![0, 1, 2, 0, 2, 3].into();
                meshes.push(m);
            }
            let ring = vec![Vec2::new(-1.1, -1.1), Vec2::new(1.1, -1.1), Vec2::new(1.1, 1.1), Vec2::new(-1.1, 1.1)];
            let space = Space::new(ArchId(0), &[&ring[..]], -1.1, [0.0, 0.0, 1.1]).unwrap();
            Scene3d {
                meshes,
                spaces: vec![space],
                materials: BTreeMap::from([("energy".to_string(), MaterialDef { base_color: [rho, rho, rho, 1.0], ..Default::default() })]),
                ..Default::default()
            }
        };
        let hook = |albedo: [f64; 3]| {
            let direct = albedo.map(|a| std::f64::consts::PI / a);
            (direct, albedo)
        };
        let check = |rho: f32, wants: [f64; 5]| {
            let scene = box_scene(rho);
            let lighting = Lighting { sun: None, ..Lighting::default() };
            for (bounces, want) in wants.iter().enumerate() {
                let options = ProbeOptions { bounces: bounces as u32, threads: 1, hit_light: Some(hook) };
                let solver = Solver::build(&scene, &lighting, &options).unwrap();
                let (grids, _) = solver.run(1);
                let mut checked = 0;
                for grid in &grids {
                    for (i, usable) in grid.usable.iter().enumerate() {
                        if !*usable {
                            continue;
                        }
                        checked += 1;
                        for face in 0..6 {
                            let got = grid.faces[i][face][0] / std::f64::consts::PI;
                            assert!((got - *want).abs() <= 0.01 * want, "rho {rho}, bounces {bounces}, face {face}: {got} vs {want}");
                        }
                    }
                }
                assert!(checked > 0, "rho {rho}, bounces {bounces}: no usable probe");
            }
        };
        check(0.5, [1.0, 1.5, 1.75, 1.875, 1.9375]);
        check(1.0, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }

    #[test]
    fn trilinear_gives_back_a_linear_function() {
        let mut grid = RoomGrid {
            room: ArchId(0),
            min: [0.0; 3],
            cell: [1.0; 3],
            counts: [3, 3, 3],
            usable: vec![true; 27],
            exits: Vec::new(),
            spaces: Vec::new(),
            faces: vec![[[0.0; 3]; 6]; 27],
        };
        let f = |p: Vec3| 1.5 * p.x + 2.7 * p.y - 0.9 * p.z + 0.3;
        for i in 0..27 {
            let c = grid.centre(i);
            grid.faces[i] = [[f(c); 3]; 6];
        }
        for p in [
            Vec3::new(0.5, 0.5, 0.5),
            Vec3::new(1.3, 0.7, 1.9),
            Vec3::new(2.4, 2.2, 0.6),
            Vec3::new(0.9, 2.5, 1.1),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(2.4, 0.6, 2.4),
            Vec3::new(0.6, 1.8, 0.6),
            Vec3::new(1.7, 1.2, 2.3),
            Vec3::new(2.1, 0.9, 1.4),
            Vec3::new(0.6, 0.6, 2.4),
        ] {
            let got = grid.interpolate(p).unwrap();
            for face in 0..6 {
                for k in 0..3 {
                    assert!((got[face][k] - f(p)).abs() < 1e-9, "{p:?} face {face} channel {k}: {} vs {}", got[face][k], f(p));
                }
            }
        }
    }

    /// Where a probe is missing the light stays between that of its neighbours: two of the eight usable, with
    /// weights that nearly cancel past the outer centres, gave a hundred times as much.
    #[test]
    fn beside_a_missing_probe_nothing_blows_up() {
        let mut grid = RoomGrid {
            room: ArchId(0),
            min: [0.0; 3],
            cell: [1.0; 3],
            counts: [3, 1, 3],
            usable: vec![true; 9],
            exits: Vec::new(),
            spaces: Vec::new(),
            faces: (0..9).map(|i| [[1.0 + i as f64; 3]; 6]).collect(),
        };
        // The topmost probe of the second column is above a sloping ceiling. The values run 1 to 9, and to
        // 10.9 where the trend goes on past the last corner.
        grid.usable[5] = false;
        for n in 0..=300 {
            for z in [2.2, 2.6, 2.9] {
                let p = Vec3::new(f64::from(n) * 0.01, 0.5, z);
                let got = grid.interpolate(p).unwrap()[0][0];
                assert!((1.0..=11.0).contains(&got), "{p:?}: {got}");
            }
        }
    }

    /// A wall sends back its paint and the gloss over it, a black one the gloss alone, a surface without one (an
    /// index of 1) its paint alone, a metal its colour, and none more than it gets.
    #[test]
    fn a_surface_sends_back_its_paint_and_its_gloss() {
        let of = |albedo: f32, metallic: f32, ior: f32| {
            reflectances(&[GpuMaterial { albedo: [albedo; 3], metallic, roughness: 0.6, ior, ..material_for_scene(&Scene3d::default(), "") }])[0][0]
        };
        let black = of(0.0, 0.0, 0.0);
        assert!((0.03..0.08).contains(&black), "{black}");
        let painted = of(0.5, 0.0, 0.0);
        assert!((painted - (0.5 * (1.0 - black) + black)).abs() < 1e-9, "{painted}");
        assert_eq!(of(0.5, 0.0, 1.0), 0.5);
        assert!((0.4..=0.5).contains(&of(0.5, 1.0, 0.0)), "{}", of(0.5, 1.0, 0.0));
        assert!(of(1.0, 0.0, 0.0) <= RHO_MAX);
    }

    /// A post across a window takes its own share of the raster wherever it stands, upright or level.
    #[test]
    fn a_post_takes_its_share_of_the_raster() {
        let places: Vec<[f64; 2]> = (0..RASTER * RASTER).map(|n| raster_place(n / RASTER, n % RASTER)).collect();
        assert!(places.iter().flatten().all(|v| (0.0..1.0).contains(v)));
        for side in 0..2 {
            for at in 0..90 {
                let (from, to) = (f64::from(at) * 0.01, f64::from(at) * 0.01 + 0.06);
                let hidden = places.iter().filter(|p| (from..to).contains(&p[side])).count() as f64 / places.len() as f64;
                assert!((hidden - 0.06).abs() < 0.05, "side {side}, post at {from}: {hidden}");
            }
        }
    }

    /// The Rust gradient is the shader's: at the zenith and the horizon it reads the constants,
    /// its up-facing irradiance is 2 pi times 1500, and the path tracer outdoors, up, sun 0
    /// gives the same (9401 lux, tried).
    #[test]
    fn gradient_sky_matches_the_shader() {
        assert_eq!(sky_gradient(Vec3::new(0.0, 0.0, 1.0)), [f64::from(SKY_ZENITH_NITS); 3]);
        assert_eq!(sky_gradient(Vec3::new(1.0, 0.0, 0.0)), [f64::from(SKY_HORIZON_NITS); 3]);
        assert_eq!(sky_gradient(Vec3::new(0.0, 0.0, -1.0)), [0.0; 3]);
        // Irradiance of an up-facing surface: rings of equal area over the hemisphere.
        let rings = 2000;
        let mut total = 0.0;
        for i in 0..rings {
            let z = (i as f64 + 0.5) / rings as f64;
            let d = Vec3::new((1.0 - z * z).sqrt(), 0.0, z);
            total += sky_gradient(d)[0] * z;
        }
        let integral = 2.0 * std::f64::consts::PI * total / rings as f64;
        assert!((integral - 2.0 * std::f64::consts::PI * 1500.0).abs() <= 0.01 * integral, "integral {integral}");
        let Some(gpu) = crate::gputest::shared_compute() else { return };
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.on = true;
        look.sun.intensity = 0.0;
        look.sky.on = true;
        let lighting = Lighting { sun: Some(crate::light::Light::DEFAULT), look, ..Lighting::default() };
        // The sky reaches a probe through a bounce, not at bounces 0.
        let opts = crate::pathtrace::PathOptions { spp: 8192, bounces: 4, seed: 1, ..crate::pathtrace::PathOptions::default() };
        let out = crate::pathtrace::irradiance(&gpu, &Scene3d::default(), &lighting, false, &[[[0.0; 3], [0.0, 0.0, 1.0]]], &opts).unwrap();
        let lux = f64::from(crate::pathtrace::luminance(out[0]));
        assert!((lux - integral).abs() <= 0.03 * integral, "path {lux} vs gradient {integral}");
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

    /// A point in no room says so.
    #[test]
    fn outside_a_room_says_so() {
        let answer = probe_illuminance(&Scene3d::default(), &Lighting::default(), Vec3::new(1.0, 1.0, 1.0), Vec3::Z, &ProbeOptions::default());
        assert!(!answer.in_room && answer.rgb.is_none() && answer.lux == 0.0);
    }
}
