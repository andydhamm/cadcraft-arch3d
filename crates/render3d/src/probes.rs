//! Irradiance probes: the light that comes back from walls, floors and ceilings, worked out on a
//! grid per room (phase 41, C1). The shaded picture reads the same grids through
//! [`pack_probe_texture`] (C2); [`probe_illuminance`] and the picture share [`solve_grids`], the
//! one solver.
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
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cadcraft_arch3d::copies::{Copies, WORTH_SHARING};
use cadcraft_arch3d::light::{SceneLight, direct_illuminance, is_owned_by};
use cadcraft_arch3d::pick::field::{Field, Trees};
use cadcraft_arch3d::spaces::Space;
use cadcraft_arch3d::{Bounds3, Scene3d, exits::Exit};
use cadcraft_doc::ArchId;
use cadcraft_geom::{Vec2, Vec3};
use web_time::Instant;

use crate::lit_frame::Lighting;
use crate::pathtrace::scene_gpu::{GpuMaterial, MAT_GLASS, MAT_NO_SHADOW, material_for_scene};
use crate::pathtrace::spec_albedo::spec_albedo_terms;
use crate::pathtrace::{SKY_HORIZON_NITS, SKY_ZENITH_NITS};

/// How far short of a lamp a ray to it ends (metres), as the path tracer's to a strip of light.
const LAMP_SHORT: f64 = 0.03;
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
    let (grids, mut rays) = solve_grids(scene, lighting, options, threads);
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
    let (direct, direct_rays) = direct_light(scene, lighting, point, n);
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

/// Solve every room's grid of `scene` under `lighting`, the finished faces of the last pass.
/// The one solver: [`probe_illuminance`] and the shaded picture's texture both call it, so the
/// numbers cannot drift apart. Empty when no room has a grid.
pub fn solve_grids(scene: &Scene3d, lighting: &Lighting, options: &ProbeOptions, threads: usize) -> (Vec<RoomGrid>, u64) {
    // One group at a time, through the same build the window's job uses, so a
    // still and the window have the same numbers to the bit.
    let mut grids = Vec::new();
    let mut rays = 0u64;
    for group in room_groups(scene) {
        let (mut group_grids, group_rays) = solve_group(scene, lighting, options, threads, &group);
        grids.append(&mut group_grids);
        rays += group_rays;
    }
    (grids, rays)
}

/// Solve the grids of one group of rooms (see [`room_groups`]) on exactly the
/// scene [`group_scene`] cuts for it, under the lighting that scene is solved
/// with: a closed group sees no sun and no sky. The same build the window's
/// [`GridJob`] steps.
pub fn solve_group(scene: &Scene3d, lighting: &Lighting, options: &ProbeOptions, threads: usize, rooms: &[ArchId]) -> (Vec<RoomGrid>, u64) {
    let (group_scene, closed) = group_scene_parts(scene, rooms);
    let lighting = group_lighting(lighting, closed);
    let Some(mut solver) = Solver::build_group(&group_scene, &lighting, options, rooms) else {
        return (Vec::new(), 0);
    };
    if options.hit_light.is_none() {
        let (patches, rays) = solver.patches();
        solver.patches = patches;
        let (grids, traced) = solver.run(threads);
        return (grids, rays + traced);
    }
    solver.run(threads)
}

/// The groups of rooms, from the drawing before any trace: two rooms are
/// joined by a hole in the wall between them (a closed door, an inner
/// window, a cased opening or a pass-through all count, and so does a gap
/// above or beside a wall), by an exit whose rectangle straddles both
/// outlines, by a stair bridging their storeys, or by a hole in the floors
/// and ceilings between two storeys. A hole is read from the meshes of the
/// wall, the floor and the ceiling, not from the names of the parts drawn
/// in it ([`uncovered`]). Rooms come out sorted by id, groups by their
/// first room, so the partition does not depend on the order of
/// `scene.spaces` or `scene.meshes`.
///
/// No pair of rooms is looked at unless their boxes come within a wall's
/// thickness of each other ([`PlanCells`]).
pub fn room_groups(scene: &Scene3d) -> Vec<Vec<ArchId>> {
    let mut rooms: Vec<ArchId> = scene.spaces.iter().map(|s| s.room).collect();
    rooms.sort_by_key(|r| r.0);
    rooms.dedup();
    let mut parent: Vec<usize> = (0..rooms.len()).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let join = |parent: &mut [usize], a: usize, b: usize| {
        let (a, b) = (find(parent, a), find(parent, b));
        if a != b {
            parent[a] = b;
        }
    };
    // Every space that has a volume, with its room and its box. One that has none joins nobody.
    let volumes: Vec<(usize, &Space, Bounds3)> =
        scene.spaces.iter().filter_map(|s| Some((rooms.binary_search_by_key(&s.room.0, |r| r.0).ok()?, s, space_box(s)?))).collect();
    let cells = PlanCells::new(volumes.iter().map(|(_, _, b)| *b));
    // Everything that touches the box joins: an exit in the wall between two rooms serves both, and so does a stair
    // that goes from one storey to another.
    let mut touch = |b: &Bounds3, plan: f64| {
        let touched: Vec<usize> =
            cells.near(b, plan).into_iter().filter(|i| boxes_meet(b, &volumes[*i].2, [plan, plan, 0.05])).map(|i| volumes[i].0).collect();
        touched.windows(2).for_each(|pair| join(&mut parent, pair[0], pair[1]));
    };
    for exit in &scene.exits {
        let at = |a: f64, b: f64| -> [f64; 3] { std::array::from_fn(|i| exit.corner[i] + a * exit.along[i] + b * exit.up[i]) };
        if let Some(b) = box_of(&[at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0)]) {
            touch(&b, 0.25);
        }
    }
    for mesh in scene.meshes.iter().filter(|m| cadcraft_arch3d::probe::part_of(m) == "stair") {
        if let Some(b) = Some(mesh.bounds()).filter(bounded) {
            touch(&b, 0.05);
        }
    }
    let walls = Barriers::of(scene, &["wall"]);
    let decks = Barriers::of(scene, DECKS);
    for (i, (room_a, a, box_a)) in volumes.iter().enumerate() {
        for j in cells.near(box_a, THICKEST_WALL) {
            let (room_b, b, box_b) = &volumes[j];
            if j <= i || find(&mut parent, *room_a) == find(&mut parent, *room_b) || !boxes_meet(box_a, box_b, [THICKEST_WALL; 3]) {
                continue;
            }
            if hole_in_wall(scene, a, b, &walls) || hole_in_deck(a, box_a, b, box_b, &decks) {
                join(&mut parent, *room_a, *room_b);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<ArchId>> = std::collections::BTreeMap::new();
    for (i, room) in rooms.iter().enumerate() {
        groups.entry(find(&mut parent, i)).or_default().push(*room);
    }
    let mut groups: Vec<Vec<ArchId>> = groups.into_values().collect();
    groups.sort_by_key(|g| g.first().map_or(0, |r| r.0));
    groups
}

/// What lies over a room or under it.
const DECKS: &[&str] = &["floor", "ceiling", "roof", "slab"];
/// A wall between two rooms is at most this thick, in metres, and what lies between two storeys too.
const THICKEST_WALL: f64 = 0.8;
/// Farther from the origin than this, in metres, nothing is a room, a wall or an exit.
const FARTHEST: f64 = 1e6;

/// Whether all of `b` is at a place a house can be.
fn bounded(b: &Bounds3) -> bool {
    b.min.iter().chain(&b.max).all(|v| v.abs() <= FARTHEST)
}

/// The box around `points`, `None` when one of them is nowhere.
fn box_of(points: &[[f64; 3]]) -> Option<Bounds3> {
    let first = *points.first()?;
    let mut b = Bounds3::new(first, first);
    for p in points {
        if !p.iter().all(|v| v.abs() <= FARTHEST) {
            return None;
        }
        for k in 0..3 {
            b.min[k] = b.min[k].min(p[k]);
            b.max[k] = b.max[k].max(p[k]);
        }
    }
    Some(b)
}

/// The box around the volume of `space`, `None` when it has none.
fn space_box(space: &Space) -> Option<Bounds3> {
    let corners: Vec<[f64; 3]> = space
        .edges
        .iter()
        .flat_map(|e| [[e[0], e[1]], [e[2], e[3]]])
        .flat_map(|p| [[p[0], p[1], space.low], [p[0], p[1], ceiling_at(space, p).max(space.low)]])
        .collect();
    box_of(&corners).filter(|_| corners.iter().all(|c| !ceiling_at(space, [c[0], c[1]]).is_nan()))
}

/// Whether two boxes come within `reach` of each other along every axis.
fn boxes_meet(a: &Bounds3, b: &Bounds3, reach: [f64; 3]) -> bool {
    (0..3).all(|k| a.max[k] + reach[k] >= b.min[k] && b.max[k] + reach[k] >= a.min[k])
}

/// Boxes by the cells of the plan they lie in, so that only those near a place are looked at. One that lies in very
/// many cells is kept apart and looked at each time: no coordinate makes this slow.
struct PlanCells {
    cells: std::collections::HashMap<(i64, i64), Vec<usize>>,
    large: Vec<usize>,
    count: usize,
}

impl PlanCells {
    const SIZE: f64 = 2.0;
    const MOST: f64 = 1024.0;

    fn new(boxes: impl Iterator<Item = Bounds3>) -> Self {
        let mut all = PlanCells { cells: std::collections::HashMap::new(), large: Vec::new(), count: 0 };
        for (i, b) in boxes.enumerate() {
            all.count += 1;
            match Self::range(&b, 0.0) {
                Some(([x0, x1], [y0, y1])) => {
                    for x in x0..=x1 {
                        for y in y0..=y1 {
                            all.cells.entry((x, y)).or_default().push(i);
                        }
                    }
                }
                None => all.large.push(i),
            }
        }
        all
    }

    fn range(b: &Bounds3, reach: f64) -> Option<([i64; 2], [i64; 2])> {
        let cell = |v: f64| (v / Self::SIZE).floor();
        let (x, y) = ([cell(b.min[0] - reach), cell(b.max[0] + reach)], [cell(b.min[1] - reach), cell(b.max[1] + reach)]);
        // Not true for a number that is none, either.
        ((x[1] - x[0] + 1.0) * (y[1] - y[0] + 1.0) <= Self::MOST).then(|| (x.map(|v| v as i64), y.map(|v| v as i64)))
    }

    /// Those that may be within `reach` of `b`, in order, each once.
    fn near(&self, b: &Bounds3, reach: f64) -> Vec<usize> {
        let Some(([x0, x1], [y0, y1])) = Self::range(b, reach) else { return (0..self.count).collect() };
        let mut found = self.large.clone();
        for x in x0..=x1 {
            for y in y0..=y1 {
                found.extend(self.cells.get(&(x, y)).into_iter().flatten());
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// The meshes of a scene that stand or lie between rooms.
struct Barriers<'a> {
    meshes: Vec<(&'a cadcraft_arch3d::Mesh, Bounds3)>,
    cells: PlanCells,
}

/// A triangle as it is seen along a direction: its corners across it, and how deep each lies.
struct Seen {
    at: [[f64; 2]; 3],
    deep: [f64; 3],
}

impl<'a> Barriers<'a> {
    fn of(scene: &'a Scene3d, parts: &[&str]) -> Self {
        let meshes: Vec<(&cadcraft_arch3d::Mesh, Bounds3)> = scene
            .meshes
            .iter()
            .filter(|m| parts.contains(&cadcraft_arch3d::probe::part_of(m)))
            .map(|m| (m, m.bounds()))
            .filter(|(_, b)| bounded(b))
            .collect();
        let cells = PlanCells::new(meshes.iter().map(|(_, b)| *b));
        Barriers { meshes, cells }
    }

    /// The triangles in `within`, as `see` has them. Those seen edge-on hide nothing.
    fn seen(&self, within: &Bounds3, see: impl Fn([f64; 3]) -> ([f64; 2], f64)) -> Vec<Seen> {
        let mut seen = Vec::new();
        for i in self.cells.near(within, 0.0) {
            let (mesh, bounds) = &self.meshes[i];
            if !boxes_meet(bounds, within, [0.0; 3]) {
                continue;
            }
            for tri in mesh.indices.chunks_exact(3) {
                let corner = |k: usize| mesh.positions.get(tri[k] as usize).map(|p| p.map(f64::from));
                let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else { continue };
                if !box_of(&[a, b, c]).is_some_and(|t| boxes_meet(&t, within, [0.0; 3])) {
                    continue;
                }
                let [a, b, c] = [a, b, c].map(&see);
                let at = [a.0, b.0, c.0];
                if cross2(at).abs() > 1e-6 {
                    seen.push(Seen { at, deep: [a.1, b.1, c.1] });
                }
            }
        }
        seen
    }
}

/// Twice the area of a triangle, with the sign of its turn.
fn cross2([a, b, c]: [[f64; 2]; 3]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

impl Seen {
    /// How deep it lies at `p`, when it is there.
    fn depth(&self, p: [f64; 2]) -> Option<f64> {
        let [a, b, c] = self.at;
        let all = cross2(self.at);
        let w = [cross2([p, b, c]) / all, cross2([a, p, c]) / all, cross2([a, b, p]) / all];
        w.iter().all(|w| *w >= -1e-6).then(|| w.iter().zip(&self.deep).map(|(w, d)| w * d).sum())
    }
}

/// Whether some place of `region` is hidden by none of `seen`, in the depths that `depths` gives for it; where that
/// gives nothing, nobody asks. The corners of the triangles say where a hole begins and ends, so the region is divided
/// there, and then no coarser than `coarse`: a hole is found wherever it is when it is more than twice `fine` wide and high.
fn uncovered(seen: &[Seen], region: [[f64; 2]; 2], fine: f64, coarse: f64, depths: impl Fn([f64; 2]) -> Option<[f64; 2]>) -> bool {
    let cuts = |k: usize| -> Vec<f64> {
        let [from, to] = region[k];
        // A bound on the work, whatever the size.
        let (fine, coarse) = (fine.max((to - from) / 256.0), coarse.max((to - from) / 64.0));
        let mut all: Vec<f64> = seen.iter().flat_map(|t| t.at.map(|p| p[k])).filter(|v| *v > from && *v < to).collect();
        all.sort_by(f64::total_cmp);
        all.push(to);
        let mut cuts = vec![from];
        for v in all {
            let last = cuts[cuts.len() - 1];
            if v - last < fine {
                continue;
            }
            let pieces = ((v - last) / coarse).ceil().max(1.0);
            (1..=pieces as usize).for_each(|i| cuts.push(last + (v - last) * i as f64 / pieces));
        }
        cuts
    };
    if !region.iter().all(|[from, to]| to - from >= fine) {
        return false;
    }
    let across = cuts(0);
    for row in cuts(1).windows(2) {
        let v = (row[0] + row[1]) * 0.5;
        let here: Vec<&Seen> = seen.iter().filter(|t| t.at.iter().any(|p| p[1] <= v) && t.at.iter().any(|p| p[1] >= v)).collect();
        for u in across.windows(2).map(|c| (c[0] + c[1]) * 0.5) {
            let Some([near, far]) = depths([u, v]) else { continue };
            if !here.iter().any(|t| t.depth([u, v]).is_some_and(|d| d >= near && d <= far)) {
                return true;
            }
        }
    }
    false
}

/// An edge of an outline as a place to look through the wall from: along it, and across.
struct WallView {
    from: [f64; 2],
    along: [f64; 2],
    length: f64,
}

impl WallView {
    fn of(e: &[f64; 4]) -> Option<Self> {
        let length = (e[2] - e[0]).hypot(e[3] - e[1]);
        (length > 0.05 && length.is_finite()).then(|| WallView {
            from: [e[0], e[1]],
            along: [(e[2] - e[0]) / length, (e[3] - e[1]) / length],
            length,
        })
    }

    /// Along the edge, and across it.
    fn see(&self, p: [f64; 2]) -> [f64; 2] {
        let d = [p[0] - self.from[0], p[1] - self.from[1]];
        [d[0] * self.along[0] + d[1] * self.along[1], d[1] * self.along[0] - d[0] * self.along[1]]
    }

    fn place(&self, u: f64, across: f64) -> [f64; 2] {
        [self.from[0] + u * self.along[0] - across * self.along[1], self.from[1] + u * self.along[1] + across * self.along[0]]
    }

    /// The box around the wall before it, from `u` to `v` along it and `near` to `far` across.
    fn slab(&self, [u, v]: [f64; 2], [near, far]: [f64; 2], [low, high]: [f64; 2]) -> Option<Bounds3> {
        let corners = [(u, near), (u, far), (v, near), (v, far)].map(|(u, d)| self.place(u, d));
        box_of(&corners.iter().flat_map(|p| [[p[0], p[1], low], [p[0], p[1], high]]).collect::<Vec<_>>())
    }
}

/// `low` of a space is the underside of its floor: a wall is looked at from this far above it.
const ABOVE_LOW: f64 = 0.5;

/// Whether there is a way through the wall between two rooms: where an edge of the one faces an edge of the other,
/// some place between them has no wall at a height both rooms have.
fn hole_in_wall(scene: &Scene3d, a: &Space, b: &Space, walls: &Barriers) -> bool {
    let low = a.low.max(b.low) + ABOVE_LOW;
    a.edges.iter().filter_map(WallView::of).any(|view| {
        b.edges.iter().any(|e| {
            let (p, q) = (view.see([e[0], e[1]]), view.see([e[2], e[3]]));
            // Facing: side by side, and near all the way.
            if (q[1] - p[1]).abs() > 0.5 * (q[0] - p[0]).abs() {
                return false;
            }
            let (from, to) = (p[0].min(q[0]).max(0.0), p[0].max(q[0]).min(view.length));
            let across = |u: f64| p[1] + (q[1] - p[1]) * (u - p[0]) / (q[0] - p[0]);
            if !(to - from >= 0.05) || across((from + to) * 0.5).abs() > THICKEST_WALL {
                return false;
            }
            let ends = [across(from), across(to)];
            // The outlines may be the faces of the wall or its middle.
            let beside = (0.2 - ends[0].abs().min(ends[1].abs())).max(0.05);
            let (near, far) = (ends[0].min(ends[1]).min(0.0) - beside, ends[0].max(ends[1]).max(0.0) + beside);
            let high = [from, to].map(|u| ceiling_at(a, view.place(u, 0.0)).min(ceiling_at(b, view.place(u, 0.0))));
            let high = high[0].max(high[1]);
            let Some(slab) = view.slab([from, to], [near, far], [low, high.max(low)]) else { return false };
            let seen = walls.seen(&slab, |p| {
                let [u, d] = view.see([p[0], p[1]]);
                ([u, p[2]], d)
            });
            uncovered(&seen, [[from, to], [low, high]], 0.05, 0.3, |[u, z]| {
                let middle = view.place(u, across(u) * 0.5);
                // Below both ceilings, and not across a third room between them.
                let under = z < ceiling_at(a, middle).min(ceiling_at(b, middle)) - 0.1;
                let apart = across(u).abs() > 0.3
                    && scene.spaces.iter().any(|s| s.room != a.room && s.room != b.room && s.holds(Vec2::new(middle[0], middle[1]), z));
                (under && !apart).then_some([near, far])
            })
        })
    })
}

/// Whether there is a way through the ceiling and the floor between two storeys: some place inside both outlines has
/// neither between the ceiling of the one and the floor of the other.
fn hole_in_deck(a: &Space, box_a: &Bounds3, b: &Space, box_b: &Bounds3, decks: &Barriers) -> bool {
    let (below, above, box_below, box_above) = if a.low <= b.low { (a, b, box_a, box_b) } else { (b, a, box_b, box_a) };
    let region = [0, 1].map(|k| [box_below.min[k].max(box_above.min[k]), box_below.max[k].min(box_above.max[k])]);
    if above.low > box_below.max[2] + THICKEST_WALL || region.iter().any(|[from, to]| to - from < 0.1) {
        return false;
    }
    let (near, far) = (above.low.min(box_below.min[2] + ABOVE_LOW), above.low + ABOVE_LOW);
    let Some(slab) = box_of(&[[region[0][0], region[1][0], near - 0.1], [region[0][1], region[1][1], far.max(box_below.max[2] + 0.5)]]) else {
        return false;
    };
    let seen = decks.seen(&slab, |p| ([p[0], p[1]], p[2]));
    uncovered(&seen, region, 0.1, 0.25, |p| {
        let (top, low) = (ceiling_at(below, p), above.low);
        // Lying on each other here, not side by side and not one in the other.
        let stacked = (low - top).abs() <= THICKEST_WALL && point_in_outline(&below.edges, p) && point_in_outline(&above.edges, p);
        stacked.then(|| [top.min(low) - 0.1, top.max(low) + ABOVE_LOW])
    })
}

fn ceiling_at(space: &Space, p: [f64; 2]) -> f64 {
    space.ceiling[0] * p[0] + space.ceiling[1] * p[1] + space.ceiling[2]
}

/// Whether `p` lies inside the outline made of `edges` (even-odd, as [`Space`]).
fn point_in_outline(edges: &[[f64; 4]], p: [f64; 2]) -> bool {
    if !p.iter().all(|v| v.is_finite()) {
        return false;
    }
    edges
        .iter()
        .filter(|e| e.iter().all(|v| v.is_finite()) && (e[1] > p[1]) != (e[3] > p[1]) && p[0] < e[0] + (p[1] - e[1]) / (e[3] - e[1]) * (e[2] - e[0]))
        .count()
        % 2
        == 1
}

/// The exits that belong to `rooms`: an exit is a room's when stepping in from
/// its centre reaches that room's outline first, as the build assigns them.
fn group_exits(scene: &Scene3d, rooms: &[ArchId]) -> Vec<Exit> {
    scene
        .exits
        .iter()
        .filter(|exit| {
            let outward = Vec3::new(exit.along[0], exit.along[1], exit.along[2]).cross(Vec3::new(exit.up[0], exit.up[1], exit.up[2]));
            let len = outward.len();
            if !(len > 0.0) || !len.is_finite() {
                return false;
            }
            let centre = Vec3::new(
                exit.corner[0] + exit.along[0] * 0.5 + exit.up[0] * 0.5,
                exit.corner[1] + exit.along[1] * 0.5 + exit.up[1] * 0.5,
                exit.corner[2] + exit.along[2] * 0.5 + exit.up[2] * 0.5,
            );
            [0.08, 0.15, 0.25, 0.4].iter().any(|step| {
                let p = centre - outward * (*step / len);
                scene.spaces.iter().any(|s| rooms.contains(&s.room) && s.holds(Vec2::new(p.x, p.y), p.z))
            })
        })
        .copied()
        .collect()
}

/// How far a room's outline is grown when deciding whether a triangle lies
/// in the room: enough to take the face that stands on the outline, not
/// across the wall.
const VOLUME_GROW: f64 = 0.02;
/// Slack on the floor and ceiling when deciding whether a triangle lies in
/// a room's volume.
const VOLUME_Z_SLACK: f64 = 0.01;
/// Slack below the floor and above the ceiling for a triangle that stands
/// on a room: a floor or ceiling slab.
const ON_Z_SLACK: f64 = 0.3;

/// Whether the point (x, y, z) lies in `space`'s volume: in its outline
/// grown by [`VOLUME_GROW`], between floor and ceiling. A point that is not
/// finite, or a space with no edges, lies in no volume.
fn in_room_volume(x: f64, y: f64, z: f64, space: &Space) -> bool {
    in_room_volume_slack(x, y, z, space, VOLUME_Z_SLACK)
}

/// As [`in_room_volume`], with `slack` on the floor and the ceiling: for a
/// triangle that stands on a room, a slab above or below it.
fn in_room_volume_slack(x: f64, y: f64, z: f64, space: &Space, slack: f64) -> bool {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() || space.edges.is_empty() {
        return false;
    }
    let ceiling = space.ceiling[0] * x + space.ceiling[1] * y + space.ceiling[2];
    if z < space.low - slack || z > ceiling + slack || !ceiling.is_finite() || !space.low.is_finite() {
        return false;
    }
    point_in_outline(&space.edges, [x, y]) || space.edges.iter().any(|e| point_segment_distance([x, y], [e[0], e[1]], [e[2], e[3]]) <= VOLUME_GROW)
}

fn point_segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let denom = ab[0].powi(2) + ab[1].powi(2);
    let t = if denom > 0.0 { ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / denom } else { 0.0 };
    let t = t.clamp(0.0, 1.0);
    ((p[0] - (a[0] + t * ab[0])).powi(2) + (p[1] - (a[1] + t * ab[1])).powi(2)).sqrt()
}

/// Whether every corner of the triangle lies in `space`'s volume.
fn triangle_in_volume(tri: &[[f64; 3]; 3], space: &Space) -> bool {
    tri.iter().all(|p| in_room_volume(p[0], p[1], p[2], space))
}

/// Whether a triangle comes to where `space` is: into the box around it, grown by [`VOLUME_GROW`] in plan and by a
/// slab's thickness below and above. Its corners may all be elsewhere: a wall runs past many rooms.
fn triangle_meets_box(tri: &[[f64; 3]; 3], space: &Bounds3) -> bool {
    box_of(tri).is_some_and(|t| boxes_meet(&t, space, [VOLUME_GROW, VOLUME_GROW, ON_Z_SLACK]))
}

/// Whether a group is closed: no exit of its rooms, and round every one of them walls (or doors in them) and over it a
/// ceiling, without a gap, as the drawing has them. A closed group is solved on only what lies in or on its own rooms,
/// with no sun and no sky. Whatever is not surely closed is not: it is solved with all that is outside.
fn group_closed(scene: &Scene3d, rooms: &[ArchId]) -> bool {
    if !group_exits(scene, rooms).is_empty() {
        return false;
    }
    let own: Vec<&Space> = scene.spaces.iter().filter(|s| rooms.contains(&s.room)).collect();
    // A door of glass is none of these: light comes through it.
    let sides = Barriers::of(scene, &["wall", "door", "leaf", "frame", "casing", "header", "sill", "roof", "floor", "slab"]);
    let decks = Barriers::of(scene, DECKS);
    let inside = |p: [f64; 2], z: f64| own.iter().any(|s| s.holds(Vec2::new(p[0], p[1]), z));
    !own.is_empty()
        && own.iter().all(|space| {
            let Some(around) = space_box(space) else { return false };
            let Some(over) =
                box_of(&[[around.min[0], around.min[1], around.min[2] + ABOVE_LOW], [around.max[0], around.max[1], around.max[2] + THICKEST_WALL]])
            else {
                return false;
            };
            let seen = decks.seen(&over, |p| ([p[0], p[1]], p[2]));
            let sky = uncovered(&seen, [0, 1].map(|k| [around.min[k], around.max[k]]), 0.1, 0.25, |p| {
                let top = ceiling_at(space, p);
                // Open to a room above that is of this group is not open to the sky.
                let over = [0.2, 0.5, THICKEST_WALL].iter().any(|up| inside(p, top + up));
                (point_in_outline(&space.edges, p) && !over).then_some([top - 0.2, top + THICKEST_WALL])
            });
            !sky && !space.edges.iter().filter_map(WallView::of).any(|view| {
                let (low, high) = (space.low + ABOVE_LOW, around.max[2]);
                let Some(slab) = view.slab([0.0, view.length], [-THICKEST_WALL, THICKEST_WALL], [low, high.max(low)]) else { return true };
                let seen = sides.seen(&slab, |p| {
                    let [u, d] = view.see([p[0], p[1]]);
                    ([u, p[2]], d)
                });
                // Which side is out is where the room is not.
                let middle = view.place(view.length * 0.5, 0.01);
                let out = if point_in_outline(&space.edges, middle) { -1.0 } else { 1.0 };
                let beyond = [0.05, 0.1, 0.2, 0.4, THICKEST_WALL];
                uncovered(&seen, [[0.0, view.length], [low, high]], 0.05, 0.3, |[u, z]| {
                    let under = z < ceiling_at(space, view.place(u, 0.0)) - 0.1;
                    let to_own = beyond.iter().any(|d| inside(view.place(u, out * d), z));
                    (under && !to_own).then_some(if out < 0.0 { [-THICKEST_WALL, 0.05] } else { [-0.05, THICKEST_WALL] })
                })
            })
        })
}

/// The lighting a group is solved with: a closed group takes no sun, moon
/// or sky, so rays that get out find nothing; an open group takes the
/// lighting as it is.
fn group_lighting(lighting: &Lighting, closed: bool) -> Arc<Lighting> {
    if !closed {
        return Arc::new(lighting.clone());
    }
    let mut stripped = lighting.clone();
    stripped.sun = None;
    stripped.moon = None;
    stripped.environment = None;
    stripped.look.sky.on = false;
    Arc::new(stripped)
}

/// The scene a group is solved on: everything except what lies in another
/// group's rooms, triangle by triangle. A triangle that lies wholly in the
/// volume of a room of another group (its outline grown by [`VOLUME_GROW`],
/// floor to ceiling) and not wholly in this group's is left out; the far
/// face of a shared wall goes with it, so painting the far side changes
/// nothing here. What stands outdoors stays: a ray through an exit may
/// meet it. Lamps stay when they stand in this group's rooms or outdoors.
/// Exits are this group's. A closed group (see [`group_closed`]) keeps only
/// what lies in or on its own rooms, and no lamp but its own. The meshes
/// come out sorted by their content hash, so the trees are made the same
/// way whatever order the scene had them in.
pub fn group_scene(scene: &Scene3d, lighting: &Lighting, rooms: &[ArchId]) -> Scene3d {
    let _ = lighting;
    group_scene_parts(scene, rooms).0
}

/// [`group_scene`], and whether the group is closed.
fn group_scene_parts(scene: &Scene3d, rooms: &[ArchId]) -> (Scene3d, bool) {
    let (cut, _hashes, closed) = group_scene_parts_hashed(scene, rooms, None);
    (cut, closed)
}

fn group_scene_parts_hashed(scene: &Scene3d, rooms: &[ArchId], known_hashes: Option<&[u64]>) -> (Scene3d, Vec<u64>, bool) {
    let room_set: std::collections::HashSet<ArchId> = rooms.iter().copied().collect();
    let own_spaces: Vec<&Space> = scene.spaces.iter().filter(|s| room_set.contains(&s.room)).collect();
    let other_spaces: Vec<&Space> = scene.spaces.iter().filter(|s| !room_set.contains(&s.room)).collect();
    let closed = group_closed(scene, rooms);
    let boxes = |spaces: &[&Space]| -> Vec<Bounds3> { spaces.iter().filter_map(|s| space_box(s)).collect() };
    let (own_boxes, other_boxes) = (boxes(&own_spaces), boxes(&other_spaces));
    let grown = [VOLUME_GROW, VOLUME_GROW, ON_Z_SLACK];
    let mut meshes: Vec<(u64, cadcraft_arch3d::Mesh)> = Vec::with_capacity(scene.meshes.len());
    for (i, mesh) in scene.meshes.iter().enumerate() {
        if mesh.indices.len() % 3 != 0 || mesh.positions.is_empty() {
            if !mesh.indices.is_empty() {
                meshes.push((mesh_hash(scene, mesh), mesh.clone()));
            }
            continue;
        }
        // Most meshes are nowhere near another room, or near none of these: their triangles need no look.
        let bounds = mesh.bounds();
        let meets = |boxes: &[Bounds3]| boxes.iter().any(|b| boxes_meet(&bounds, b, grown));
        if closed && !meets(&own_boxes) {
            continue;
        }
        if !closed && !meets(&other_boxes) {
            meshes.push((known_hashes.and_then(|h| h.get(i).copied()).unwrap_or_else(|| mesh_hash(scene, mesh)), mesh.clone()));
            continue;
        }
        let keep = |tri: &[[f64; 3]; 3]| {
            if closed {
                own_boxes.iter().any(|b| triangle_meets_box(tri, b))
            } else {
                !(other_spaces.iter().any(|s| triangle_in_volume(tri, s)) && !own_spaces.iter().any(|s| triangle_in_volume(tri, s)))
            }
        };
        match filter_mesh(mesh, &keep) {
            None => {
                let hash = known_hashes.and_then(|h| h.get(i).copied()).unwrap_or_else(|| mesh_hash(scene, mesh));
                meshes.push((hash, mesh.clone()));
            }
            // A mesh left with no triangles is no part of the solve.
            Some(filtered) if !filtered.indices.is_empty() => meshes.push((mesh_hash(scene, &filtered), filtered)),
            Some(_) => {}
        }
    }
    // The solver must not see an order either: by content hash, stable, so
    // equal meshes keep the order they came in.
    meshes.sort_by_key(|(hash, _)| *hash);
    let hashes: Vec<u64> = meshes.iter().map(|(hash, _)| *hash).collect();
    let mut cut = scene.clone();
    cut.meshes = meshes.into_iter().map(|(_, mesh)| mesh).collect();
    cut.spaces = own_spaces.iter().map(|s| (*s).clone()).collect();
    cut.exits = group_exits(scene, rooms);
    cut.lights = scene
        .lights
        .iter()
        .filter(|lamp| {
            let in_own = own_spaces.iter().any(|s| s.holds(Vec2::new(lamp.position.x, lamp.position.y), lamp.position.z));
            in_own || (!closed && !scene.spaces.iter().any(|s| s.holds(Vec2::new(lamp.position.x, lamp.position.y), lamp.position.z)))
        })
        .cloned()
        .collect();
    (cut, hashes, closed)
}

/// A mesh with only the triangles `keep` says, compacted to their corners.
/// `None` when nothing was left out.
fn filter_mesh(mesh: &cadcraft_arch3d::Mesh, keep: &impl Fn(&[[f64; 3]; 3]) -> bool) -> Option<cadcraft_arch3d::Mesh> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut remap: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut dropped = false;
    for tri in mesh.indices.chunks_exact(3) {
        let corners: Option<[[f64; 3]; 3]> =
            tri.iter().map(|&i| mesh.positions.get(i as usize).map(|p| p.map(f64::from))).collect::<Option<Vec<_>>>().map(|v| [v[0], v[1], v[2]]);
        let Some(corners) = corners else {
            dropped = true;
            continue;
        };
        if !keep(&corners) {
            dropped = true;
            continue;
        }
        for &i in tri {
            let next = *remap.entry(i).or_insert_with(|| {
                let at = positions.len() as u32;
                positions.push(mesh.positions[i as usize]);
                if let Some(n) = mesh.normals.get(i as usize) {
                    normals.push(*n);
                }
                if let Some(u) = mesh.uvs.get(i as usize) {
                    uvs.push(*u);
                }
                at
            });
            indices.push(next);
        }
    }
    if !dropped {
        return None;
    }
    let mut out = cadcraft_arch3d::Mesh::new(&mesh.material, mesh.object);
    out.positions = positions.into();
    out.normals = normals.into();
    out.uvs = uvs.into();
    out.indices = indices.into();
    out.level_elevation = mesh.level_elevation;
    // A filtered mesh is no longer the placed symbol's part the field
    // would share: its corners stand as they are.
    out.copy_of = None;
    Some(out)
}

/// A hash of what the solver reads of `mesh`: its triangles, in order,
/// each corner by position (the field's trees and the triangle normals
/// come from them), and its material as the solver reads it, resolved
/// through the scene. Corners no triangle references are not read, so they
/// are not hashed: a face dropped from a mesh keeps its corners in the
/// list. The object id counts only where the solver reads it: a floor's
/// room, and a symbol mesh's owner. Mesh normals and UVs are not read by
/// the solver.
fn mesh_hash(scene: &Scene3d, mesh: &cadcraft_arch3d::Mesh) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut mh = std::collections::hash_map::DefaultHasher::new();
    for tri in mesh.indices.chunks_exact(3) {
        for &i in tri {
            match mesh.positions.get(i as usize) {
                Some(p) => p.map(f32::to_bits).hash(&mut mh),
                None => (u32::MAX, i).hash(&mut mh),
            }
        }
    }
    mesh.indices.len().hash(&mut mh);
    if cadcraft_arch3d::probe::part_of(mesh) == "floor" || mesh.material.starts_with("sym:") {
        mesh.object.0.hash(&mut mh);
    }
    format!("{:?}", material_for_scene(scene, &mesh.material)).hash(&mut mh);
    mh.finish()
}

/// Hashes of every mesh of `scene`, in scene order: one pass per scene, not
/// one per group.
fn mesh_hashes(scene: &Scene3d) -> Vec<u64> {
    scene.meshes.iter().map(|mesh| mesh_hash(scene, mesh)).collect()
}

/// The key of one group's grids: a hash of exactly the scene
/// [`group_scene`] cuts for it and the lighting that scene is solved with,
/// sorted by content. A closed group takes no sun or sky in its key, so
/// another hour touches only groups with an exit, and a lamp only its own
/// group.
pub fn group_key(scene: &Scene3d, lighting: &Lighting, rooms: &[ArchId]) -> u64 {
    group_key_with(scene, lighting, rooms, None)
}

fn group_key_with(scene: &Scene3d, lighting: &Lighting, rooms: &[ArchId], known_hashes: Option<&[u64]>) -> u64 {
    use std::hash::{Hash, Hasher};
    let (cut, hashes, closed) = group_scene_parts_hashed(scene, rooms, known_hashes);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut rooms_sorted = rooms.to_vec();
    rooms_sorted.sort_by_key(|r| r.0);
    rooms_sorted.dedup();
    rooms_sorted.hash(&mut h);
    let mut space_hashes: Vec<u64> = cut
        .spaces
        .iter()
        .map(|space| {
            let mut sh = std::collections::hash_map::DefaultHasher::new();
            (space.low.to_bits(), space.ceiling.map(f64::to_bits), space.edges.len()).hash(&mut sh);
            for e in &space.edges {
                e.map(f64::to_bits).hash(&mut sh);
            }
            sh.finish()
        })
        .collect();
    space_hashes.sort_unstable();
    space_hashes.hash(&mut h);
    let mut exit_hashes: Vec<u64> = cut
        .exits
        .iter()
        .map(|e| {
            let mut eh = std::collections::hash_map::DefaultHasher::new();
            ([e.corner, e.along, e.up].map(|v| v.map(f64::to_bits))).hash(&mut eh);
            eh.finish()
        })
        .collect();
    exit_hashes.sort_unstable();
    exit_hashes.hash(&mut h);
    hashes.hash(&mut h);
    let mut lamps: Vec<String> = cut.lights.iter().map(|lamp| format!("{lamp:?}")).collect();
    lamps.sort();
    lamps.hash(&mut h);
    if !closed {
        let mut light_hashes: Vec<u64> = directionals(lighting)
            .iter()
            .map(|d| {
                let mut lh = std::collections::hash_map::DefaultHasher::new();
                ([d.dir.x, d.dir.y, d.dir.z, d.lux].map(f64::to_bits), d.shadows).hash(&mut lh);
                lh.finish()
            })
            .collect();
        light_hashes.sort_unstable();
        light_hashes.hash(&mut h);
        (lighting.sun.is_some() && lighting.look.sky.on, lighting.environment.as_ref().map(|e| e.key)).hash(&mut h);
    }
    h.finish()
}

/// The groups and their keys of one scene, worked out a piece at a time
/// beside the window: every mesh hashed once, in batches, then the groups
/// from the drawing, then one group's key per step. A step is at most a
/// batch of meshes or one group, so a frame never waits on the whole
/// computation.
pub struct GroupsJob {
    scene: Arc<Scene3d>,
    lighting: Arc<Lighting>,
    /// Mesh hashes, in scene order, as far as they are done.
    hashes: Vec<u64>,
    groups: Option<Vec<Vec<ArchId>>>,
    next_group: usize,
    result: Vec<(u64, Vec<ArchId>)>,
}

impl GroupsJob {
    pub fn new(scene: Arc<Scene3d>, lighting: Arc<Lighting>) -> Self {
        GroupsJob { scene, lighting, hashes: Vec::new(), groups: None, next_group: 0, result: Vec::new() }
    }

    pub fn scene(&self) -> &Arc<Scene3d> {
        &self.scene
    }

    pub fn lighting(&self) -> &Arc<Lighting> {
        &self.lighting
    }

    /// The kind of work the next step does, for timing it.
    pub fn phase(&self) -> &'static str {
        if self.hashes.len() < self.scene.meshes.len() {
            "meshes"
        } else if self.groups.is_none() {
            "groups"
        } else {
            "keys"
        }
    }

    /// Do one piece: the finished groups and their keys when all are done.
    pub fn step(&mut self) -> Option<Vec<(u64, Vec<ArchId>)>> {
        if self.hashes.len() < self.scene.meshes.len() {
            let start = Instant::now();
            while self.hashes.len() < self.scene.meshes.len() {
                let mesh = &self.scene.meshes[self.hashes.len()];
                self.hashes.push(mesh_hash(&self.scene, mesh));
                if self.hashes.len() % 64 == 0 && start.elapsed().as_secs_f64() >= 0.008 {
                    break;
                }
            }
            return None;
        }
        let Some(groups) = &self.groups else {
            self.groups = Some(room_groups(&self.scene));
            return None;
        };
        if self.next_group < groups.len() {
            let group = &groups[self.next_group];
            self.next_group += 1;
            self.result.push((group_key_with(&self.scene, &self.lighting, group, Some(&self.hashes)), group.clone()));
            return None;
        }
        Some(std::mem::take(&mut self.result))
    }
}

/// `(group key, rooms)` for every group of `scene`, in [`room_groups`] order.
/// Every mesh is hashed once, for the whole scene.
pub fn group_keys(scene: &Scene3d, lighting: &Lighting) -> Vec<(u64, Vec<ArchId>)> {
    let hashes = mesh_hashes(scene);
    room_groups(scene).into_iter().map(|group| (group_key_with(scene, lighting, &group, Some(&hashes)), group)).collect()
}

/// What probe grids were solved for: `scene_key` and `light_key`.
pub(crate) type GridKey = (u64, u64);

/// What a step of a [`GridJob`] finished: one room's grid after one pass, or a
/// group done. The group key drops a parcel of a group that is no longer asked
/// for. Groups are known before the first step, from the drawing, so no parcel
/// has to tell who is joined to whom.
#[derive(Clone, Debug)]
pub enum GridParcel {
    Room(u64, ArchId, u32, RoomGrid),
    GroupDone(u64),
    /// Sixty-four traces are in: news for the watcher, not a new picture.
    Progress(u64),
}

/// A hash of what of `scene` the grids depend on: the geometry, what every material sends back and lets
/// through, the rooms, the exits and the lamps with all that says where they shine. The look, the camera and
/// notes do not change it.
pub fn scene_key(scene: &Scene3d) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut seen = std::collections::BTreeSet::new();
    for m in &scene.meshes {
        (&m.material, m.object, m.positions.len(), m.indices.len()).hash(&mut h);
        for p in &m.positions {
            p.map(f32::to_bits).hash(&mut h);
        }
        m.indices.hash(&mut h);
        if seen.insert(m.material.as_str()) {
            format!("{:?}", material_for_scene(scene, &m.material)).hash(&mut h);
        }
    }
    for s in &scene.spaces {
        (s.room, s.low.to_bits(), s.ceiling.map(f64::to_bits), s.edges.len()).hash(&mut h);
        for e in &s.edges {
            e.map(f64::to_bits).hash(&mut h);
        }
    }
    for e in &scene.exits {
        [e.corner, e.along, e.up].map(|v| v.map(f64::to_bits)).hash(&mut h);
    }
    // All of a lamp: where it aims, its cone, its measured distribution.
    for l in &scene.lights {
        format!("{l:?}").hash(&mut h);
    }
    h.finish()
}

/// A hash of what of `lighting` the grids depend on.
pub fn light_key(lighting: &Lighting) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for d in directionals(lighting) {
        ([d.dir.x, d.dir.y, d.dir.z, d.lux].map(f64::to_bits), d.shadows).hash(&mut h);
    }
    (lighting.sun.is_some() && lighting.look.sky.on, lighting.environment.as_ref().map(|e| e.key)).hash(&mut h);
    h.finish()
}

/// The direct light (sun, moon, lamps, shadows through glass) at `point` facing `normal`, with
/// the ray count it cost. The solver's own `direct`, without solving any grid.
pub fn direct_light(scene: &Scene3d, lighting: &Lighting, point: Vec3, normal: Vec3) -> ([f64; 3], u64) {
    let solver = Solver::parts(Arc::new(scene.clone()), Arc::new(lighting.clone()), ProbeOptions::default());
    solver.direct(point, normal)
}

/// Width of the probe texture, texels. The grids' headers live in its first rows, so the
/// `RoomsU` uniform (14,352 of the 16,384 bytes every adapter gives) does not grow.
pub const PROBE_TEX_W: u32 = 1024;
/// Rows the headers take: row 0 the grids, row 1 the space-to-grid map.
pub const PROBE_HEADER_ROWS: u32 = 2;

/// The solved grids as the lit shader reads them: an `Rgba32Float` 2D texture, `textureLoad`
/// only (non-filterable). Row 0, texel 0: `[grid count, 1.0, width, first data row]`; then three
/// texels per grid, in order: `[min.xyz, cell.x]`, `[cell.y, cell.z, counts.x, counts.y]`,
/// `[counts.z, first texel x, first texel y, 0]`. Row 1, texel `x`: the grid of space `x`, or
/// -1 when that space's room has no grid. From row 2, six texels per probe (one per face:
/// `[r, g, b, 0]`, irradiance in lux), in probe order per grid. A probe that stands in no room holds what
/// [`RoomGrid::fill`] gave it, so the shader blends any eight as [`RoomGrid::interpolate`] does.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeTexture {
    pub width: u32,
    pub height: u32,
    /// RGBA texels, row-major.
    pub data: Vec<[f32; 4]>,
}

impl ProbeTexture {
    /// The empty texture: no grids, headers only.
    fn empty() -> Self {
        let mut data = vec![[0.0f32; 4]; (PROBE_TEX_W * PROBE_HEADER_ROWS) as usize];
        data[0] = [0.0, 0.0, PROBE_TEX_W as f32, PROBE_HEADER_ROWS as f32];
        ProbeTexture { width: PROBE_TEX_W, height: PROBE_HEADER_ROWS, data }
    }
}

/// The grids of `grids` the frame whose spaces are `indoors` shows: only grids of rooms
/// those spaces belong to, at most one per room, in first-seen order.
fn kept_grids<'a>(grids: &'a [RoomGrid], indoors: &crate::indoors::Indoors) -> Vec<&'a RoomGrid> {
    let mut kept: Vec<&'a RoomGrid> = Vec::new();
    for grid in grids {
        if grid.lit() && !kept.iter().any(|g| g.room == grid.room) && (0..128).any(|i| indoors.room_of(i) == Some(grid.room)) {
            kept.push(grid);
        }
    }
    kept
}

/// The height of the texture `kept` packs into, headers included.
fn probe_texture_height(kept: &[&RoomGrid]) -> usize {
    let total: usize = kept.iter().map(|g| g.usable.len() * 6).sum();
    PROBE_HEADER_ROWS as usize + total.div_ceil(PROBE_TEX_W as usize)
}

/// Pack `grids` for the frame whose spaces are `indoors` (the `RoomsU` of the same scene).
pub fn pack_probe_texture(grids: &[RoomGrid], indoors: &crate::indoors::Indoors) -> ProbeTexture {
    let kept = kept_grids(grids, indoors);
    if kept.is_empty() {
        return ProbeTexture::empty();
    }
    build_probe_texture(&kept, indoors, probe_texture_height(&kept))
}

/// [`pack_probe_texture`], but `None` when the texture would be wider or taller than `max_dim`:
/// the device's `max_texture_dimension_2d` (2048 under the downlevel WebGL2 limits). A house
/// whose grids do not fit is drawn without bounced light instead of asking for a texture the
/// card cannot hold.
pub fn pack_probe_texture_capped(grids: &[RoomGrid], indoors: &crate::indoors::Indoors, max_dim: u32) -> Option<ProbeTexture> {
    if PROBE_TEX_W > max_dim {
        return None;
    }
    let kept = kept_grids(grids, indoors);
    if kept.is_empty() {
        return Some(ProbeTexture::empty());
    }
    let height = probe_texture_height(&kept);
    if height as u32 > max_dim {
        return None;
    }
    Some(build_probe_texture(&kept, indoors, height))
}

fn build_probe_texture(kept: &[&RoomGrid], indoors: &crate::indoors::Indoors, height: usize) -> ProbeTexture {
    let w = PROBE_TEX_W as usize;
    let mut data = vec![[0.0f32; 4]; w * height];
    data[0] = [kept.len() as f32, 1.0, PROBE_TEX_W as f32, PROBE_HEADER_ROWS as f32];
    let mut offset = 0usize;
    for (gi, grid) in kept.iter().enumerate() {
        let at = 1 + gi * 3;
        data[at] = [grid.min[0] as f32, grid.min[1] as f32, grid.min[2] as f32, grid.cell[0] as f32];
        data[at + 1] = [grid.cell[1] as f32, grid.cell[2] as f32, grid.counts[0] as f32, grid.counts[1] as f32];
        data[at + 2] = [grid.counts[2] as f32, (offset % w) as f32, (PROBE_HEADER_ROWS as usize + offset / w) as f32, 0.0];
        for (pi, faces) in grid.faces.iter().enumerate() {
            let base = PROBE_HEADER_ROWS as usize * w + (offset + pi * 6);
            for (face, [r, g, b]) in faces.iter().enumerate() {
                data[base + face] = [*r as f32, *g as f32, *b as f32, 0.0];
            }
        }
        offset += grid.usable.len() * 6;
    }
    // Row 1: space index -> grid index, or -1.
    for i in 0..128 {
        data[w + i] = [indoors.room_of(i).and_then(|room| kept.iter().position(|g| g.room == room)).map_or(-1.0, |gi| gi as f32), 0.0, 0.0, 0.0];
    }
    ProbeTexture { width: PROBE_TEX_W, height: height as u32, data }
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
/// `env_ok` is the environment's `is_valid()` worked out once by the solver: `radiance` would
/// rescan every texel on each of the thousands of calls a probe makes.
fn sky_radiance(lighting: &Lighting, d: Vec3, env_ok: bool) -> [f64; 3] {
    if let Some(environment) = &lighting.environment {
        return if env_ok { environment.radiance_unchecked([d.x as f32, d.y as f32, d.z as f32]).map(f64::from) } else { [0.0; 3] };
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
/// Public because the shaded picture packs the solved grids into a texture (see
/// [`pack_probe_texture`]) and reads them back with [`RoomGrid::interpolate`].
#[derive(Clone, Debug)]
pub struct RoomGrid {
    /// The room this grid covers.
    pub room: ArchId,
    /// The box's first corner.
    pub min: [f64; 3],
    /// Cell size, metres.
    pub cell: [f64; 3],
    /// Cell counts per axis.
    pub counts: [usize; 3],
    /// Which probes stand in the room, and not inside a piece of furniture. The others have no light of their
    /// own ([`RoomGrid::fill`]).
    pub usable: Vec<bool>,
    pub(crate) exits: Vec<OwnedExit>,
    /// The spaces of this room.
    pub spaces: Vec<Space>,
    /// Per probe, the six faces, RGB irradiance in lux.
    pub faces: Vec<[[f64; 3]; 6]>,
}

#[derive(Clone, Copy, Debug)]
struct OwnedExit {
    exit: Exit,
    outward: Vec3,
}

impl OwnedExit {
    /// The place `u` along it and `v` up it, each 0 to 1.
    fn at(&self, [u, v]: [f64; 2]) -> Vec3 {
        let Exit { corner, along, up } = self.exit;
        let [x, y, z] = [0, 1, 2].map(|k| corner[k] + along[k] * u + up[k] * v);
        Vec3::new(x, y, z)
    }
}

/// A piece of floor or wall in the sun that falls in through an exit.
#[derive(Clone, Copy, Debug)]
struct Patch {
    point: Vec3,
    normal: Vec3,
    /// What it sends back straight up, in candela.
    sent: [f64; 3],
    /// Its area over pi: near it it is a disc and no point.
    spread: f64,
}

impl RoomGrid {
    /// The light on a middling place in the room: half of all there is less than this (lux).
    pub fn middling_light(&self) -> f64 {
        let mut lux: Vec<f64> = self.faces.iter().flatten().map(|f| luminance(*f)).collect();
        let half = lux.len() / 2;
        if lux.is_empty() { 0.0 } else { *lux.select_nth_unstable_by(half, f64::total_cmp).1 }
    }

    /// The centre of probe `index`.
    pub fn centre(&self, index: usize) -> Vec3 {
        let (k, j, i) = (index % self.counts[2], index / self.counts[2] % self.counts[1], index / (self.counts[1] * self.counts[2]));
        Vec3::new(
            self.min[0] + (i as f64 + 0.5) * self.cell[0],
            self.min[1] + (j as f64 + 0.5) * self.cell[1],
            self.min[2] + (k as f64 + 0.5) * self.cell[2],
        )
    }

    /// The faces at `p`, trilinearly between the eight probe centres around it. Past the outer
    /// centres the trend of the two nearest centres continues (a wall hit reads less than the
    /// row beside it, not the row itself), bent as [`eased`] has it.
    pub fn interpolate(&self, p: Vec3) -> Option<[[f64; 3]; 6]> {
        if !self.lit() {
            return None;
        }
        let pairs: [(usize, usize, f64, f64); 3] = [0, 1, 2].map(|k| {
            let u = ([p.x, p.y, p.z][k] - self.min[k]) / self.cell[k] - 0.5;
            axis_pair(self.counts[k], u)
        });
        // The light on the trend, and at the nearest place between the probes.
        let (mut faces, mut near) = ([[0.0; 3]; 6], [[0.0; 3]; 6]);
        for n in 0..8usize {
            let [a, b, c] = [n & 1, n >> 1 & 1, n >> 2];
            let index = (axis_index(pairs[0], a) * self.counts[1] + axis_index(pairs[1], b)) * self.counts[2] + axis_index(pairs[2], c);
            let weights = [axis_weight(pairs[0], a), axis_weight(pairs[1], b), axis_weight(pairs[2], c)];
            let (w, within) = (weights.iter().product::<f64>(), weights.iter().map(|w| w.clamp(0.0, 1.0)).product::<f64>());
            for (face, probe) in self.faces.get(index)?.iter().enumerate() {
                for (k, p) in probe.iter().enumerate() {
                    faces[face][k] += w * p;
                    near[face][k] += within * p;
                }
            }
        }
        for (out, near) in faces.iter_mut().flatten().zip(near.iter().flatten()) {
            *out = eased(*out, *near);
        }
        Some(faces)
    }

    /// Whether any of its probes stands in the room.
    fn lit(&self) -> bool {
        self.usable.contains(&true)
    }

    /// The probes up to one cell away on every axis from probe `index`, with their distances in metres.
    fn around(&self, index: usize) -> impl Iterator<Item = (usize, f64)> + '_ {
        let [_, ny, nz] = self.counts;
        let at = [index / (ny * nz), index / nz % ny, index % nz];
        (0..27usize).filter(|n| *n != 13).filter_map(move |n| {
            let by = [n / 9, n / 3 % 3, n % 3];
            let to = [0, 1, 2].map(|k| (at[k] + by[k]).checked_sub(1).filter(|v| *v < self.counts[k]));
            let [Some(i), Some(j), Some(k)] = to else { return None };
            let far = (0..3).map(|k| if by[k] == 1 { 0.0 } else { self.cell[k] * self.cell[k] }).sum::<f64>();
            Some(((i * ny + j) * nz + k, far.sqrt()))
        })
    }

    /// Give the probes that stand in no room (above a sloping ceiling, in a cupboard, past the corner of an L)
    /// the mean light of those around them, the near ones counting more, from the room outward. Every eight can
    /// then be blended alike: leaving some out made a step in the light along the border of a cell.
    fn fill(&mut self) {
        if !self.lit() {
            return;
        }
        let mut known = self.usable.clone();
        while known.contains(&false) {
            let mut found = Vec::new();
            for index in (0..known.len()).filter(|i| !known[*i]) {
                let (mut sum, mut weight) = ([[0.0; 3]; 6], 0.0);
                for (other, far) in self.around(index).filter(|(o, _)| known[*o]) {
                    weight += 1.0 / far;
                    for (out, probe) in sum.iter_mut().zip(&self.faces[other]) {
                        for (v, p) in out.iter_mut().zip(probe) {
                            *v += p / far;
                        }
                    }
                }
                if weight > 0.0 {
                    found.push((index, sum.map(|f| f.map(|v| v / weight))));
                }
            }
            if found.is_empty() {
                return;
            }
            for (index, faces) in found {
                (self.faces[index], known[index]) = (faces, true);
            }
        }
    }

    /// Whether `next`, the pass after this one, brings nothing worth another.
    fn settled(&self, next: &RoomGrid) -> bool {
        let values = |g: &'_ RoomGrid| g.faces.iter().flatten().flatten().copied().collect::<Vec<f64>>();
        let (a, b) = (values(self), values(next));
        let brightest = b.iter().copied().fold(0.0, f64::max);
        a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= SETTLED * brightest)
    }
}

/// The light where the trend of the two outermost probes says `trend` and the last of them has `near`. Light falls off
/// by a share of itself and not by steps of one size: the straight line comes to nothing soon beside a patch of sun.
/// This starts along it and then bends, to no less than nothing and no more than twice `near`.
fn eased(trend: f64, near: f64) -> f64 {
    let by = trend - near;
    near + near * by / (near + by.abs()).max(1e-20)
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
/// The shader's `grid_light` is this, over the faces [`RoomGrid::interpolate`] gives.
pub fn weighted_faces(faces: &[[f64; 3]; 6], n: Vec3) -> [f64; 3] {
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

/// What one material sends back of the light that falls on it from all round: its own colour and
/// the gloss over it, as `shaders/pt/bsdf.wgsl` `bsdf_lobes` shares them out. A painted wall sends
/// back some 5 % more than its paint, a black one those 5 %, which over the bounces is a sixth of
/// the light of a room. `gloss` caches the coefficients per roughness: they are slow to work out
/// (a 64 x 64 quadrature), and a house has few roughnesses.
fn reflectance_of(m: &GpuMaterial, gloss: &mut BTreeMap<u32, (f64, f64)>) -> [f64; 3] {
    const PARTS: usize = 4;
    let finite = |v: f32| if v.is_finite() { f64::from(v).clamp(0.0, 1.0) } else { 0.0 };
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
}

fn reflectances(materials: &[GpuMaterial]) -> Vec<[f64; 3]> {
    let mut gloss: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
    materials.iter().map(|m| reflectance_of(m, &mut gloss)).collect()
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
    /// What the patches of sun send each face.
    sun: [[f64; 3]; 6],
}

struct Solver {
    scene: Arc<Scene3d>,
    field: Field,
    materials: Vec<GpuMaterial>,
    /// Per mesh, the part of the light from all round that its material sends back ([`reflectances`]).
    reflectance: Vec<[f64; 3]>,
    lighting: Arc<Lighting>,
    options: ProbeOptions,
    grids: Vec<RoomGrid>,
    directions: Vec<Vec3>,
    directionals: Vec<Directional>,
    /// Per fixture light of `scene.lights`: its RGB per lux (colour over its luminance) and its place.
    lamps: Vec<([f64; 3], Vec3)>,
    /// The exits of all rooms.
    exits: Vec<OwnedExit>,
    /// Where the sun falls in through them.
    patches: Vec<Patch>,
    /// Whether the lighting's environment is valid, worked out once (see [`sky_radiance`]).
    env_ok: bool,
}

/// The material of every mesh, read once per distinct name: a material's value depends only on
/// the scene and its name, and a house has many meshes of one material.
fn materials_for(scene: &Scene3d) -> Vec<GpuMaterial> {
    let mut cache: std::collections::HashMap<&str, GpuMaterial> = std::collections::HashMap::new();
    scene.meshes.iter().map(|m| *cache.entry(m.material.as_str()).or_insert_with(|| material_for_scene(scene, &m.material))).collect()
}

/// Materials, reflectances, directionals, lamps and directions of a solver: the first piece of
/// every build. The field and the grids come in steps after it ([`SolverBuild`]).
fn materials_of(scene: &Scene3d, lighting: &Lighting) -> (Vec<GpuMaterial>, Vec<[f64; 3]>, Vec<Vec3>, Vec<Directional>, Vec<([f64; 3], Vec3)>, bool) {
    let materials = materials_for(scene);
    (
        materials.clone(),
        reflectances(&materials),
        sphere_directions(),
        directionals(lighting),
        scene
            .lights
            .iter()
            .map(|light| {
                let lum = luminance(light.color);
                let tint = if lum.is_finite() && lum > 0.0 { light.color.map(|c| c / lum) } else { [0.0; 3] };
                (tint, light.position)
            })
            .collect(),
        lighting.environment.as_deref().is_none_or(|e| e.is_valid()),
    )
}

/// The index of the grid whose room holds `p`, or `None`.
fn grid_at(scene: &Scene3d, grids: &[RoomGrid], p: Vec3) -> Option<usize> {
    scene.spaces.iter().find(|s| s.holds(Vec2::new(p.x, p.y), p.z)).and_then(|s| grids.iter().position(|g| g.room == s.room))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BuildPhase {
    Materials,
    Reflectances,
    Field,
    Rooms,
    Exits,
    ShutIn,
}

/// Builds a [`Solver`] one piece at a time: materials, then the field's trees a
/// [`GROWN_AT_A_TIME`] of corners at a time, then one room, one exit and one shut-in check at
/// a time. [`Solver::build`] runs it to the end; a [`GridJob`] steps it beside the window, so
/// neither copies the other's build.
struct SolverBuild {
    scene: Arc<Scene3d>,
    lighting: Arc<Lighting>,
    options: ProbeOptions,
    /// Rooms of the group being built, when this build solves one group.
    only: Option<Vec<ArchId>>,
    phase: BuildPhase,
    field: Option<Field>,
    field_next: usize,
    materials: Vec<GpuMaterial>,
    reflectance: Vec<[f64; 3]>,
    directions: Vec<Vec3>,
    directionals: Vec<Directional>,
    lamps: Vec<([f64; 3], Vec3)>,
    env_ok: bool,
    rooms: Vec<ArchId>,
    room_index: usize,
    /// Meshes whose material has been read in the Materials phase.
    material_index: usize,
    material_cache: std::collections::HashMap<String, GpuMaterial>,
    reflectance_index: usize,
    gloss: BTreeMap<u32, (f64, f64)>,
    grids: Vec<RoomGrid>,
    exit_index: usize,
    shut_index: usize,
    solver: Option<Solver>,
}

/// Corners whose trees are made in one step of the field.
const GROWN_AT_A_TIME: usize = 100_000;

impl SolverBuild {
    fn new(scene: Arc<Scene3d>, lighting: Arc<Lighting>, options: ProbeOptions) -> Self {
        Self::with_rooms(scene, lighting, options, None)
    }

    /// A build for one group of rooms, when `rooms` is given.
    fn with_rooms(scene: Arc<Scene3d>, lighting: Arc<Lighting>, options: ProbeOptions, rooms: Option<Vec<ArchId>>) -> Self {
        SolverBuild {
            scene,
            lighting,
            options,
            only: rooms,
            phase: BuildPhase::Materials,
            field: None,
            field_next: 0,
            materials: Vec::new(),
            reflectance: Vec::new(),
            directions: Vec::new(),
            directionals: Vec::new(),
            lamps: Vec::new(),
            env_ok: false,
            rooms: Vec::new(),
            room_index: 0,
            material_index: 0,
            material_cache: Default::default(),
            reflectance_index: 0,
            gloss: BTreeMap::new(),
            grids: Vec::new(),
            exit_index: 0,
            shut_index: 0,
            solver: None,
        }
    }

    fn phase_name(&self) -> &'static str {
        match self.phase {
            BuildPhase::Materials => "materials",
            BuildPhase::Reflectances => "reflectances",
            BuildPhase::Field => "field",
            BuildPhase::Rooms => "rooms",
            BuildPhase::Exits => "exits",
            BuildPhase::ShutIn => "shut-in",
        }
    }

    /// Do one piece. `Some` is the finished solver.
    fn step(&mut self) -> Option<Solver> {
        match self.phase {
            BuildPhase::Materials => {
                // A batch of meshes at a time, then the reflectances and the rest.
                let end = (self.material_index + 8).min(self.scene.meshes.len());
                self.materials.extend(
                    self.scene.meshes[self.material_index..end]
                        .iter()
                        .map(|m| *self.material_cache.entry(m.material.clone()).or_insert_with(|| material_for_scene(&self.scene, &m.material))),
                );
                self.material_index = end;
                if self.material_index < self.scene.meshes.len() {
                    return None;
                }
                self.phase = BuildPhase::Reflectances;
                None
            }
            BuildPhase::Reflectances => {
                let Some(m) = self.materials.get(self.reflectance_index).copied() else {
                    self.directions = sphere_directions();
                    self.directionals = directionals(&self.lighting);
                    self.lamps = self
                        .scene
                        .lights
                        .iter()
                        .map(|light| {
                            let lum = luminance(light.color);
                            let tint = if lum.is_finite() && lum > 0.0 { light.color.map(|c| c / lum) } else { [0.0; 3] };
                            (tint, light.position)
                        })
                        .collect();
                    self.env_ok = self.lighting.environment.as_deref().is_none_or(|e| e.is_valid());
                    self.phase = BuildPhase::Field;
                    return None;
                };
                self.reflectance_index += 1;
                self.reflectance.push(reflectance_of(&m, &mut self.gloss));
                None
            }
            BuildPhase::Field => {
                let Some(field) = self.field.as_ref() else {
                    self.field = Some(Trees::default().over(&self.scene, &Copies::of(&self.scene, WORTH_SHARING)));
                    return None;
                };
                let next = field.grow(self.field_next, GROWN_AT_A_TIME);
                self.field_next = next;
                if next < field.len() {
                    return None;
                }
                let mut rooms = match &self.only {
                    Some(only) => room_ids(&self.scene).into_iter().filter(|r| only.contains(r)).collect(),
                    None => room_ids(&self.scene),
                };
                rooms.sort_by_key(|r| r.0);
                self.rooms = rooms;
                self.phase = BuildPhase::Rooms;
                None
            }
            BuildPhase::Rooms => {
                let Some(room) = self.rooms.get(self.room_index).copied() else {
                    if self.grids.is_empty() {
                        return Some(Solver::empty(self.scene.clone(), self.lighting.clone(), self.options.clone()));
                    }
                    self.phase = BuildPhase::Exits;
                    return None;
                };
                self.room_index += 1;
                let spaces: Vec<Space> = self.scene.spaces.iter().filter(|s| s.room == room).cloned().collect();
                let floor = floor_top(&self.scene, &spaces);
                if let Some(grid) = room_grid(&spaces, floor) {
                    self.grids.push(grid);
                }
                None
            }
            BuildPhase::Exits => {
                let Some(exit) = self.scene.exits.get(self.exit_index).copied() else {
                    self.phase = BuildPhase::ShutIn;
                    return None;
                };
                self.exit_index += 1;
                if !exit.corner.iter().chain(&exit.along).chain(&exit.up).all(|v| v.is_finite()) {
                    return None;
                }
                let outward = Vec3::new(exit.along[0], exit.along[1], exit.along[2]).cross(Vec3::new(exit.up[0], exit.up[1], exit.up[2]));
                let len = outward.len();
                if !(len > 0.0) || !len.is_finite() {
                    return None;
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
                    if let Some(room) = grid_at(&self.scene, &self.grids, centre - outward * step) {
                        if let Some(grid) = self.grids.get_mut(room) {
                            grid.exits.push(OwnedExit { exit, outward });
                        }
                        break;
                    }
                }
                None
            }
            BuildPhase::ShutIn => {
                if self.solver.is_none() {
                    self.solver = Some(Solver {
                        scene: self.scene.clone(),
                        field: self.field.take().unwrap_or_default(),
                        materials: std::mem::take(&mut self.materials),
                        reflectance: std::mem::take(&mut self.reflectance),
                        lighting: self.lighting.clone(),
                        options: self.options.clone(),
                        grids: std::mem::take(&mut self.grids),
                        directions: std::mem::take(&mut self.directions),
                        directionals: std::mem::take(&mut self.directionals),
                        lamps: std::mem::take(&mut self.lamps),
                        exits: Vec::new(),
                        patches: Vec::new(),
                        env_ok: self.env_ok,
                    });
                }
                let Some(solver) = self.solver.as_ref() else { return None };
                let Some(grid) = solver.grids.get(self.shut_index) else {
                    let Some(mut solver) = self.solver.take() else { return None };
                    solver.exits = solver.grids.iter().flat_map(|g| &g.exits).copied().collect();
                    return Some(solver);
                };
                let shut = solver.shut_in(grid);
                if let Some(g) = self.solver.as_mut().and_then(|s| s.grids.get_mut(self.shut_index)) {
                    for i in shut {
                        if let Some(u) = g.usable.get_mut(i) {
                            *u = false;
                        }
                    }
                }
                self.shut_index += 1;
                None
            }
        }
    }
}

impl Solver {
    /// A solver with no grids, for a scene whose rooms have no box.
    fn empty(scene: Arc<Scene3d>, lighting: Arc<Lighting>, options: ProbeOptions) -> Solver {
        let (materials, reflectance, directions, directionals, lamps, env_ok) = materials_of(&scene, &lighting);
        Solver {
            field: Trees::default().over(&scene, &Copies::of(&scene, WORTH_SHARING)),
            materials,
            reflectance,
            lighting,
            options,
            grids: Vec::new(),
            exits: Vec::new(),
            patches: Vec::new(),
            directions,
            directionals,
            lamps,
            env_ok,
            scene,
        }
    }

    /// The solver without its grids: field, materials, directionals and lamps. [`build`] adds
    /// the grids and their exits; [`direct_light`] uses this alone.
    fn parts(scene: Arc<Scene3d>, lighting: Arc<Lighting>, options: ProbeOptions) -> Solver {
        Self::empty(scene, lighting, options)
    }

    fn build(scene: &Scene3d, lighting: &Lighting, options: &ProbeOptions) -> Option<Solver> {
        Self::build_arc(Arc::new(scene.clone()), Arc::new(lighting.clone()), options.clone())
    }

    /// [`build`] for one group of rooms, on the scene [`group_scene`] cut for
    /// them: only those rooms get grids.
    fn build_group(scene: &Scene3d, lighting: &Lighting, options: &ProbeOptions, rooms: &[ArchId]) -> Option<Solver> {
        let mut build = SolverBuild::with_rooms(Arc::new(scene.clone()), Arc::new(lighting.clone()), options.clone(), Some(rooms.to_vec()));
        loop {
            if let Some(solver) = build.step() {
                return (!solver.grids.is_empty()).then_some(solver);
            }
        }
    }

    /// The same pieces a [`GridJob`] steps, run to the end. `None` when no room has a box.
    fn build_arc(scene: Arc<Scene3d>, lighting: Arc<Lighting>, options: ProbeOptions) -> Option<Solver> {
        let mut build = SolverBuild::new(scene, lighting, options);
        loop {
            if let Some(solver) = build.step() {
                return (!solver.grids.is_empty()).then_some(solver);
            }
        }
    }

    /// The probes of `grid` that are shut in, in a cupboard or a refrigerator: it is dark there, and a probe there
    /// would darken the faces of the thing it stands in. Of the groups of probes that see one another, step by
    /// step, the largest is the room; another one counts as room too where it sees an exit or a lamp.
    fn shut_in(&self, grid: &RoomGrid) -> Vec<usize> {
        let sees = |a: Vec3, b: Vec3| self.clear(a, b).0 != [0.0; 3];
        let shines = |from: Vec3, (lamp, (_, p)): (&SceneLight, &([f64; 3], Vec3))| self.shines(from, lamp, *p).0 != [0.0; 3];
        let mut left: Vec<bool> = grid.usable.clone();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for start in 0..left.len() {
            if !std::mem::take(&mut left[start]) {
                continue;
            }
            let (mut group, mut next) = (vec![start], 0);
            while let Some(&at) = group.get(next) {
                next += 1;
                for (other, _) in grid.around(at) {
                    if left[other] && sees(grid.centre(at), grid.centre(other)) {
                        left[other] = false;
                        group.push(other);
                    }
                }
            }
            groups.push(group);
        }
        let Some(room) = (0..groups.len()).rev().max_by_key(|g| groups[*g].len()) else { return Vec::new() };
        let lit = |i: &usize| {
            let from = grid.centre(*i);
            let inside = |p: &Vec3| grid.spaces.iter().any(|s| s.holds(Vec2::new(p.x, p.y), p.z));
            grid.exits.iter().any(|e| sees(from, e.at([0.5; 2])))
                || self.scene.lights.iter().zip(&self.lamps).any(|l| inside(&l.1.1) && shines(from, l))
        };
        groups.swap_remove(room);
        groups.into_iter().filter(|g| !g.iter().any(lit)).flatten().collect()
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
                // What falls in through an exit is a patch of its own.
                None => (self.direct_but(hit.point, normal, &self.exits).0, self.reflectance.get(hit.mesh).copied().unwrap_or([0.0; 3])),
            };
            let open_sky = if room.is_none() { self.open_sky(normal) } else { [0.0; 3] };
            return (Traced::Hit(HitRecord { point: hit.point, normal, albedo, room, weight, direct, open_sky }), count);
        }
    }

    /// Whether `from` to `toward` is open: glass lets a share through, an opaque hit blocks.
    /// Returns the share and the number of rays cast.
    fn clear(&self, from: Vec3, toward: Vec3) -> ([f64; 3], u64) {
        self.clear_to(from, toward, None)
    }

    /// Whether the light of `lamp` at `position` reaches `from`, as [`clear`](Self::clear) has it. The ray ends short
    /// of the lamp: one set in a ceiling lies level with the face of the slab above. The lamp's own model, its
    /// shade, lets it pass.
    fn shines(&self, from: Vec3, lamp: &SceneLight, position: Vec3) -> ([f64; 3], u64) {
        let way = position - from;
        let share = (1.0 - LAMP_SHORT / way.len()).max(0.0);
        self.clear_to(from, from + way * share, lamp.owner)
    }

    fn clear_to(&self, from: Vec3, toward: Vec3, own: Option<ArchId>) -> ([f64; 3], u64) {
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
            let own = own.is_some_and(|o| self.scene.meshes.get(hit.mesh).is_some_and(|m| is_owned_by(m, o)));
            if mat.flags & MAT_NO_SHADOW != 0 || own {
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
        self.direct_but(point, normal, &[])
    }

    /// As [`direct`](Self::direct), without the sun and the moon where they come in through one of `exits`.
    fn direct_but(&self, point: Vec3, normal: Vec3, exits: &[OwnedExit]) -> ([f64; 3], u64) {
        let mut out = [0.0; 3];
        let mut rays = 0u64;
        for light in &self.directionals {
            let cos = normal.dot(light.dir).max(0.0);
            if cos <= 0.0 || !light.lux.is_finite() || light.lux <= 0.0 || light.shadows && Self::through_exit(point, light.dir, exits) {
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
            let (share, counted) = self.shines(point + normal * OFFSET, light, *position);
            rays += counted;
            for k in 0..3 {
                out[k] += lux * share[k] * tint[k];
            }
        }
        (out, rays)
    }

    /// Where the sun and the moon fall in through the exits. A patch of sun is small and bright: of a probe's
    /// directions one or none meets it, so it is sought from the window, and lights the probes like a lamp.
    /// One exit of one directional light at a time: a [`GridJob`] steps it, [`Solver::patches`] runs it to the end.
    fn patch_for(&self, light: &Directional, owned: &OwnedExit) -> (Vec<Patch>, u64) {
        let mut out = Vec::new();
        let mut rays = 0u64;
        let across = light.dir.dot(owned.outward);
        if !(across > 0.0) {
            return (out, rays);
        }
        let area = len3(owned.exit.along) * len3(owned.exit.up) / (RASTER * RASTER) as f64;
        for n in 0..RASTER * RASTER {
            let q = owned.at(raster_place(n / RASTER, n % RASTER));
            let (outside, counted) = self.clear(q, q + light.dir * 1e6);
            rays += counted;
            if outside == [0.0; 3] {
                continue;
            }
            let (traced, counted) = self.trace(q, -light.dir, 1e6);
            rays += counted;
            let Traced::Hit(hit) = traced else { continue };
            let cos = hit.normal.dot(light.dir);
            if !(cos > 0.0) {
                continue;
            }
            let sent = [0, 1, 2].map(|k| light.lux * area * across * outside[k] * hit.weight[k] * hit.albedo[k] / std::f64::consts::PI);
            out.push(Patch { point: hit.point, normal: hit.normal, sent, spread: area * across / cos / std::f64::consts::PI });
        }
        (out, rays)
    }

    fn patches(&self) -> (Vec<Patch>, u64) {
        let (mut out, mut rays) = (Vec::new(), 0u64);
        for light in self.directionals.iter().filter(|l| l.shadows && l.lux.is_finite() && l.lux > 0.0) {
            for owned in &self.exits {
                let (more, counted) = self.patch_for(light, owned);
                out.extend(more);
                rays += counted;
            }
        }
        (out, rays)
    }

    /// The `(directional, exit)` pairs [`Solver::patches`] works, in order.
    fn patch_targets(&self) -> Vec<(usize, usize)> {
        self.directionals
            .iter()
            .enumerate()
            .filter(|(_, l)| l.shadows && l.lux.is_finite() && l.lux > 0.0)
            .flat_map(|(di, _)| (0..self.exits.len()).map(move |ei| (di, ei)))
            .collect()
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
            let radiance = sky_radiance(&self.lighting, d, self.env_ok);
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
        let mut trace = ProbeTrace { sphere: Vec::new(), raster: Vec::new(), sun: [[0.0; 3]; 6] };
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
        for patch in &self.patches {
            let to = patch.point - probe;
            let far = to.dot(to);
            let dir = to * (1.0 / far.sqrt().max(OFFSET));
            let cos = -dir.dot(patch.normal);
            if !(cos > 0.0) {
                continue;
            }
            let (share, counted) = self.clear(probe, patch.point + patch.normal * (10.0 * OFFSET));
            rays += counted;
            for (face, axis) in trace.sun.iter_mut().zip(AXES) {
                let falls = cos * dir.dot(axis).max(0.0) / (far + patch.spread);
                for k in 0..3 {
                    face[k] += patch.sent[k] * share[k] * falls;
                }
            }
        }
        for owned in &grid.exits {
            let area = len3(owned.exit.along) * len3(owned.exit.up) / (RASTER as f64 * RASTER as f64);
            for i in 0..RASTER {
                for j in 0..RASTER {
                    let q = owned.at(raster_place(i, j));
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
                            let radiance = sky_radiance(&self.lighting, dir, self.env_ok);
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
        let mut faces = trace.sun;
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
        next.iter_mut().for_each(RoomGrid::fill);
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

/// One probe grid solve beside the window: the same work as [`Solver::run`], but a step at a time.
/// The build comes first, one piece at a time ([`SolverBuild`]); then one exit's sun patches at a
/// time, one probe's trace, and a pass one room at a time. The finished grids are the same
/// numbers as `solve_grids` to the bit: a pass reads only the traces and the pass before it,
/// whatever the order of the steps.
pub struct GridJob {
    /// The groups to solve, in order, each with its key. The caller has
    /// already taken the groups whose key is done or in the stock.
    groups: Vec<(u64, Vec<ArchId>)>,
    /// The group being solved now.
    group_index: usize,
    scene: Arc<Scene3d>,
    lighting: Arc<Lighting>,
    options: ProbeOptions,
    /// Bumped when the scene this job was begun for is no longer the one asked for.
    generation: Arc<AtomicUsize>,
    own: usize,
    /// Test hook: panic on the first step, as a thread that dies mid-solve.
    #[cfg(test)]
    pub(crate) panic_next: bool,
    state: Option<GridState>,
}

struct GridState {
    build: Option<SolverBuild>,
    solver: Option<Solver>,
    phase: GridPhase,
    patch_targets: Vec<(usize, usize)>,
    patch_index: usize,
    traces: Vec<Vec<Option<ProbeTrace>>>,
    jobs: Vec<(usize, usize, Vec3)>,
    next_job: usize,
    /// Traces done in this solve, for the progress parcels.
    traces_done: usize,
    /// The pass before the one being worked out.
    current: Vec<RoomGrid>,
    /// The pass being worked out, one room at a time.
    next: Vec<RoomGrid>,
    pass: u32,
    room: usize,
    probe: usize,
    rays: u64,
    /// The group is done; the next step moves on to the next group.
    finished: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GridPhase {
    Build,
    Patches,
    Trace,
    Pass,
}

fn trace_work(solver: &Solver) -> (Vec<Vec<Option<ProbeTrace>>>, Vec<(usize, usize, Vec3)>) {
    let jobs: Vec<(usize, usize, Vec3)> = solver
        .grids
        .iter()
        .enumerate()
        .flat_map(|(g, grid)| grid.usable.iter().enumerate().filter(|(_, u)| **u).map(move |(i, _)| (g, i, grid.centre(i))))
        .collect();
    (solver.grids.iter().map(|g| vec![None; g.usable.len()]).collect(), jobs)
}

impl GridJob {
    pub fn new(
        scene: Arc<Scene3d>,
        lighting: Arc<Lighting>,
        options: ProbeOptions,
        generation: Arc<AtomicUsize>,
        own: usize,
        groups: Vec<(u64, Vec<ArchId>)>,
    ) -> Self {
        GridJob {
            groups,
            group_index: 0,
            scene,
            lighting,
            options,
            generation,
            own,
            #[cfg(test)]
            panic_next: false,
            state: None,
        }
    }

    /// The key of the group being solved now, or 0 when there is none.
    fn key(&self) -> u64 {
        self.groups.get(self.group_index).map_or(0, |g| g.0)
    }

    /// Begin the next group, or report that there is none. The group's scene
    /// is cut once here, and the build solves on exactly that scene.
    fn next_group(&mut self) -> Option<(u64, Vec<ArchId>)> {
        let (key, rooms) = self.groups.get(self.group_index)?.clone();
        let (group_scene, closed) = group_scene_parts(&self.scene, &rooms);
        let build = SolverBuild::with_rooms(Arc::new(group_scene), group_lighting(&self.lighting, closed), self.options.clone(), Some(rooms.clone()));
        self.state = Some(GridState {
            build: Some(build),
            solver: None,
            phase: GridPhase::Build,
            patch_targets: Vec::new(),
            patch_index: 0,
            traces: Vec::new(),
            jobs: Vec::new(),
            next_job: 0,
            traces_done: 0,
            current: Vec::new(),
            next: Vec::new(),
            pass: 0,
            room: 0,
            probe: 0,
            rays: 0,
            finished: false,
        });
        Some((key, rooms))
    }

    /// The generation this job was begun under, so a parcel it computed before a
    /// newer job took its place can be dropped.
    pub(crate) fn own(&self) -> usize {
        self.own
    }

    /// Whether a newer job has taken this one's place.
    fn stale(&self) -> bool {
        self.generation.load(Ordering::Relaxed) != self.own
    }

    /// The kind of work the next step does, for timing it.
    pub fn phase(&self) -> &'static str {
        match &self.state {
            None => "start",
            Some(state) => match state.phase {
                GridPhase::Build => state.build.as_ref().map_or("build", SolverBuild::phase_name),
                GridPhase::Patches => "patches",
                GridPhase::Trace => "trace",
                GridPhase::Pass => "pass",
            },
        }
    }

    /// Do one step: what finished, and whether there is more. One piece of the build, one
    /// exit's patches, one probe's trace, or one probe's faces is the most a step does.
    pub fn step(&mut self) -> (Option<GridParcel>, bool) {
        if self.stale() {
            return (None, false);
        }
        #[cfg(test)]
        if self.panic_next {
            self.panic_next = false;
            panic!("a grids thread died mid-solve (test hook)");
        }
        if self.state.is_none() {
            if self.next_group().is_some() {
                return (None, true);
            }
            return (None, false);
        }
        if self.state.as_ref().is_some_and(|s| s.finished) {
            self.group_index += 1;
            self.state = None;
            if self.next_group().is_some() {
                return (None, true);
            }
            return (None, false);
        }
        let key = self.key();
        let Some(state) = &mut self.state else { return (None, false) };
        match state.phase {
            GridPhase::Build => {
                let Some(build) = state.build.as_mut() else { return (None, false) };
                let Some(solver) = build.step() else { return (None, true) };
                state.build = None;
                if solver.grids.is_empty() {
                    state.finished = true;
                    return (Some(GridParcel::GroupDone(key)), self.group_index + 1 < self.groups.len());
                }
                if self.options.hit_light.is_none() {
                    state.patch_targets = solver.patch_targets();
                    state.phase = GridPhase::Patches;
                } else {
                    let (traces, jobs) = trace_work(&solver);
                    state.traces = traces;
                    state.jobs = jobs;
                    state.phase = GridPhase::Trace;
                }
                state.solver = Some(solver);
                (None, true)
            }
            GridPhase::Patches => {
                let Some(&(di, ei)) = state.patch_targets.get(state.patch_index) else {
                    let Some(solver) = state.solver.as_ref() else { return (None, false) };
                    let (traces, jobs) = trace_work(solver);
                    state.traces = traces;
                    state.jobs = jobs;
                    state.phase = GridPhase::Trace;
                    return (None, true);
                };
                state.patch_index += 1;
                let Some(solver) = state.solver.as_mut() else { return (None, false) };
                let (more, counted) = solver.patch_for(&solver.directionals[di].clone(), &solver.exits[ei].clone());
                solver.patches.extend(more);
                state.rays += counted;
                (None, true)
            }
            GridPhase::Trace => {
                let Some(&(grid_index, i, centre)) = state.jobs.get(state.next_job) else {
                    // All traces in: on to pass 0. The groups are known already.
                    let Some(solver) = state.solver.as_ref() else { return (None, false) };
                    state.next = solver.grids.clone();
                    state.phase = GridPhase::Pass;
                    return (None, true);
                };
                state.next_job += 1;
                let Some(solver) = state.solver.as_ref() else { return (None, false) };
                let (trace, rays) = solver.trace_probe(grid_index, centre);
                state.rays += rays;
                if let Some(slot) = state.traces.get_mut(grid_index).and_then(|v| v.get_mut(i)) {
                    *slot = Some(trace);
                }
                state.traces_done += 1;
                if state.traces_done % 64 == 0 {
                    return (Some(GridParcel::Progress(key)), true);
                }
                (None, true)
            }
            GridPhase::Pass => {
                let Some(solver) = state.solver.take() else { return (None, false) };
                let result = {
                    if state.room >= solver.grids.len() {
                        // The pass is complete: on to the next, or done, as `run` does.
                        let settled = state.pass > 0 && state.current.iter().zip(&state.next).all(|(a, b)| a.settled(b));
                        if settled || state.pass >= solver.options.bounces {
                            state.finished = true;
                            (Some(GridParcel::GroupDone(key)), self.group_index + 1 < self.groups.len())
                        } else {
                            state.current = std::mem::replace(&mut state.next, solver.grids.clone());
                            state.pass += 1;
                            state.room = 0;
                            state.probe = 0;
                            (None, true)
                        }
                    } else {
                        // The next usable probe of this room.
                        while state.probe < solver.grids[state.room].usable.len() && !solver.grids[state.room].usable[state.probe] {
                            state.probe += 1;
                        }
                        if state.probe >= solver.grids[state.room].usable.len() {
                            state.next[state.room].fill();
                            let parcel = GridParcel::Room(key, solver.grids[state.room].room, state.pass, state.next[state.room].clone());
                            state.room += 1;
                            state.probe = 0;
                            (Some(parcel), true)
                        } else {
                            let i = state.probe;
                            state.probe += 1;
                            let prev: Option<&[RoomGrid]> = (state.pass > 0).then(|| &state.current[..]);
                            let faces = state.traces[state.room][i].as_ref().map_or([[0.0; 3]; 6], |t| solver.faces_from_trace(t, prev));
                            state.next[state.room].faces[i] = faces;
                            (None, true)
                        }
                    }
                };
                state.solver = Some(solver);
                result
            }
        }
    }
}

/// The rooms joined by a hit: probe traces of one room that meet a surface of another. Rooms in
/// one group must show a pass together; groups are independent.
fn joining(traces: &[Vec<Option<ProbeTrace>>]) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..traces.len()).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    for (g, probes) in traces.iter().enumerate() {
        for trace in probes.iter().flatten() {
            let mut link = |h: Option<usize>| {
                if let Some(h) = h.filter(|h| *h != g && *h < traces.len()) {
                    let (a, b) = (find(&mut parent, g), find(&mut parent, h));
                    if a != b {
                        parent[a] = b;
                    }
                }
            };
            trace.sphere.iter().for_each(|(_, hit)| link(hit.room));
            trace.raster.iter().for_each(|(_, _, light)| {
                if let RasterLight::Surface(hit) = light {
                    link(hit.room);
                }
            });
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for x in 0..traces.len() {
        let root = find(&mut parent, x);
        match groups.iter_mut().find(|g| find(&mut parent, g[0]) == root) {
            Some(g) => g.push(x),
            None => groups.push(vec![x]),
        }
    }
    groups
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
        // 10.9 where the trend goes on past the last corner, a little more beside one that is filled in.
        grid.usable[5] = false;
        grid.faces[5] = [[0.0; 3]; 6];
        grid.fill();
        for n in 0..=300 {
            for z in [2.2, 2.6, 2.9] {
                let p = Vec3::new(f64::from(n) * 0.01, 0.5, z);
                let got = grid.interpolate(p).unwrap()[0][0];
                assert!((1.0..=11.5).contains(&got), "{p:?}: {got}");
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

    /// A room without a window under the sun: one grid, no light in it or in its texture.
    #[test]
    fn a_closed_room_has_no_light() {
        use cadcraft_doc::arch::{ArchModel, Level, Room, Wall};
        let mut m = ArchModel::default();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let mut w = Wall::new(Vec2::new(c[k].0, c[k].1), Vec2::new(c[(k + 1) % 4].0, c[(k + 1) % 4].1), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        m.rooms = cadcraft_arch::room::detect_rooms(&m);
        let mut scene = Scene3d::build(&m);
        let mut lighting = Lighting {
            sun: Some(crate::light::Light::from_sun(
                &crate::light::Sun { dir: [0.0, -0.5, 0.866], ..crate::light::Sun::default() },
                crate::light::Light::DEFAULT.ambient,
            )),
            ..Lighting::default()
        };
        lighting.look.sun.shadows = true;
        let (grids, _) = solve_grids(&scene, &lighting, &ProbeOptions { threads: 1, ..ProbeOptions::default() }, 1);
        assert_eq!(grids.len(), 1, "one room, one grid");
        assert!(grids[0].faces.iter().all(|p| p.iter().all(|f| f.iter().all(|v| *v == 0.0))), "a closed room has no light");
        let indoors = crate::indoors::Indoors::of(&scene, None);
        assert_eq!(indoors.room_of(0), Some(ArchId(0)));
        let tex = pack_probe_texture(&grids, &indoors);
        assert_eq!(tex.data[0][0], 1.0);
        assert!(tex.data[2 * PROBE_TEX_W as usize..].iter().all(|t| *t == [0.0; 4]));
    }

    /// A texture taller than the device's longest side is not packed at all: the caller falls
    /// back to today's light instead of asking the card for a texture it cannot hold.
    #[test]
    fn a_probe_texture_taller_than_the_device_is_not_packed() {
        // A scene with one space of room 0, so the grids are kept for the pack.
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)];
        let space = Space::new(ArchId(0), &[&ring[..]], 0.0, [0.0, 0.0, 2.4]).unwrap();
        let ceiling = crate::types::Mesh::new("ceiling", ArchId(0));
        let indoors = crate::indoors::Indoors::of(&Scene3d { meshes: vec![ceiling], spaces: vec![space], ..Default::default() }, None);
        assert_eq!(indoors.room_of(0), Some(ArchId(0)));
        let grid = |probes: usize| RoomGrid {
            room: ArchId(0),
            min: [0.0; 3],
            cell: [0.5; 3],
            counts: [1, 1, 1],
            usable: vec![true; probes],
            exits: Vec::new(),
            spaces: Vec::new(),
            faces: vec![[[0.0; 3]; 6]; probes],
        };
        // 2046 rows of data (the most a 2048-tall texture holds past its headers) is 349 184 probes.
        let fits = vec![grid(349_184)];
        let over = vec![grid(349_185)];
        assert!(pack_probe_texture_capped(&fits, &indoors, 2048).is_some(), "exactly at the limit packs");
        assert!(pack_probe_texture_capped(&over, &indoors, 2048).is_none(), "one probe over the limit does not");
        assert!(pack_probe_texture_capped(&over, &indoors, u32::MAX).is_some(), "the same grid packs without a limit");
        assert!(pack_probe_texture(&over, &indoors).height > 2048, "the uncapped pack is what the limit guards");
        // A width over the limit is refused too, however short the texture.
        assert!(pack_probe_texture_capped(&[grid(1)], &indoors, 512).is_none(), "1024 wide does not fit a 512 limit");
    }

    /// The groups job, stepped one piece at a time as a frame does it without threads, works out
    /// the same groups and keys as the one-shot `group_keys`.
    #[test]
    fn groups_job_stepped_matches_group_keys() {
        let scene = partition_house((0.0, 4.0), 2.4, Some((cadcraft_doc::arch::OpeningKind::Door, 0.0, 2.1)));
        let lighting = Lighting::default();
        let want = group_keys(&scene, &lighting);
        assert!(!want.is_empty());
        let mut job = GroupsJob::new(Arc::new(scene), Arc::new(lighting));
        let mut steps = 0;
        let got = loop {
            steps += 1;
            assert!(steps < 10_000, "the groups job never ends");
            if let Some(result) = job.step() {
                break result;
            }
        };
        assert_eq!(got, want, "stepped and one-shot groups differ");
    }

    /// The finished grids do not depend on how many threads traced them: the same house solved
    /// with four threads and with one gives the same faces to the bit.
    #[test]
    fn solve_grids_with_threads_matches_one_thread_to_the_bit() {
        let mut scene = partition_house((0.0, 4.0), 2.4, Some((cadcraft_doc::arch::OpeningKind::Door, 0.0, 2.1)));
        // A lamp in the first room, so some probe is lit and the equality is not zeros against zeros.
        scene.lights.push(SceneLight {
            kind: cadcraft_arch3d::light::LightKind::Point,
            position: Vec3::new(1.5, 2.0, 1.2),
            direction: Vec3::ZERO,
            intensity: 2000.0,
            color: [1.0; 3],
            cos_inner: -1.0,
            cos_outer: -2.0,
            ..Default::default()
        });
        let lighting = Lighting::default();
        let options = ProbeOptions { bounces: 4, threads: 1, ..ProbeOptions::default() };
        let (one, _) = solve_grids(&scene, &lighting, &options, 1);
        let (many, _) = solve_grids(&scene, &lighting, &options, 4);
        assert!(!one.is_empty(), "the house has grids");
        assert!(one.iter().any(|g| g.faces.iter().any(|f| f.iter().any(|v| v.iter().any(|x| *x != 0.0)))), "the window lights some probe");
        assert_eq!(many.len(), one.len());
        for (got, want) in many.iter().zip(&one) {
            assert_eq!(
                (got.room, got.min, got.cell, got.counts, got.usable.clone()),
                (want.room, want.min, want.cell, want.counts, want.usable.clone())
            );
            assert_eq!(got.faces, want.faces, "room {}: threaded and single-threaded faces differ", got.room.0);
        }
    }

    /// A point in no room says so.
    #[test]
    fn outside_a_room_says_so() {
        let answer = probe_illuminance(&Scene3d::default(), &Lighting::default(), Vec3::new(1.0, 1.0, 1.0), Vec3::Z, &ProbeOptions::default());
        assert!(!answer.in_room && answer.rgb.is_none() && answer.lux == 0.0);
    }

    /// What the shader itself reads from the packed `texture` at places in the rooms `indoors`: for each (number of the
    /// space, place, unit normal) its light in lux.
    fn by_the_shader(gpu: &crate::pathtrace::ComputeGpu, texture: &ProbeTexture, asked: &[(usize, Vec3, Vec3)]) -> Vec<[f32; 3]> {
        let source = format!(
            "@group(0) @binding(0) var probe_tex: texture_2d<f32>;
            @group(0) @binding(1) var<storage, read> asked: array<vec4<f32>>;
            @group(0) @binding(2) var<storage, read_write> told: array<vec4<f32>>;
            {}
            @compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
                let at = asked[2u * id.x];
                let grid = probe_grid(i32(at.w));
                told[id.x] = vec4<f32>(grid_light(grid, at.xyz, asked[2u * id.x + 1u].xyz), f32(grid.first));
            }}",
            crate::lit::PROBE_GRID_WGSL
        );
        let (device, queue) = (&gpu.device, &gpu.queue);
        let module = crate::shader_registry::of_a_test(device, source);
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let words = asked.iter().flat_map(|(space, p, n)| [p.x, p.y, p.z, *space as f64, n.x, n.y, n.z, 0.0]);
        let bytes: Vec<u8> = words.flat_map(|v| (v as f32).to_le_bytes()).collect();
        let size = asked.len() as u64 * 16;
        let buffer = |size, usage| device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        let places = buffer(size * 2, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        queue.write_buffer(&places, 0, &bytes);
        let told = buffer(size, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let read = buffer(size, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let view = crate::lit::upload_probe_texture(device, queue, texture).create_view(&Default::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: places.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: told.as_entire_binding() },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(asked.len() as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&told, 0, &read, 0, size);
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("mapped"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("done");
        let bytes = read.slice(..).get_mapped_range().expect("mapped").to_vec();
        let words: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        words
            .chunks_exact(4)
            .map(|v| {
                assert!(v[3] >= 0.0, "a space without a grid");
                [v[0], v[1], v[2]]
            })
            .collect()
    }

    /// The shader reads what [`RoomGrid::interpolate`] says, in a box, an L-shaped room, a vaulted room and both
    /// storeys of a house, at places in their corners and past the outermost probes too.
    #[test]
    fn the_shader_reads_the_light_as_rust_does() {
        let space = |id: u32, ring: &[(f64, f64)], low: f64, ceiling: [f64; 3]| {
            Space::new(ArchId(id), &[&ring.iter().map(|(x, y)| Vec2::new(*x, *y)).collect::<Vec<_>>()[..]], low, ceiling).unwrap()
        };
        let whole = [(0.1, 0.1), (4.9, 0.1), (4.9, 3.9), (0.1, 3.9)];
        let houses = [
            vec![space(1, &whole, 0.0, [0.0, 0.0, 2.45])],
            vec![space(2, &[(0.1, 0.1), (4.9, 0.1), (4.9, 1.9), (1.9, 1.9), (1.9, 3.9), (0.1, 3.9)], 0.0, [0.0, 0.0, 2.45])],
            vec![
                space(3, &[(0.1, 0.1), (4.9, 0.1), (4.9, 2.0), (0.1, 2.0)], 0.0, [0.0, 0.8, 2.4]),
                space(3, &[(0.1, 2.0), (4.9, 2.0), (4.9, 3.9), (0.1, 3.9)], 0.0, [0.0, -0.8, 5.6]),
            ],
            vec![space(4, &whole, 0.0, [0.0, 0.0, 2.45]), space(5, &whole, 2.7, [0.0, 0.0, 5.15])],
        ];
        let Some(gpu) = crate::gputest::shared_compute() else { return };
        for spaces in houses {
            let mut rooms: Vec<ArchId> = spaces.iter().map(|s| s.room).collect();
            rooms.dedup();
            let grids: Vec<RoomGrid> = rooms
                .iter()
                .map(|room| {
                    let own: Vec<Space> = spaces.iter().filter(|s| s.room == *room).cloned().collect();
                    let mut grid = room_grid(&own, None).unwrap();
                    for i in (0..grid.usable.len()).filter(|i| grid.usable[*i]) {
                        // No two alike, and nothing that runs straight.
                        grid.faces[i] =
                            [0, 1, 2, 3, 4, 5].map(|f| [0, 1, 2].map(|k| 100.0 + f64::from(room.0) + ((i * 7919 + f * 31 + k * 101) % 97) as f64));
                    }
                    grid.fill();
                    grid
                })
                .collect();
            let meshes = rooms.iter().map(|id| crate::types::Mesh::new("ceiling", *id)).collect();
            let indoors = crate::indoors::Indoors::of(&Scene3d { meshes, spaces: spaces.clone(), ..Default::default() }, None);
            let texture = pack_probe_texture(&grids, &indoors);
            let (mut asked, mut want) = (Vec::new(), Vec::new());
            for grid in &grids {
                let number = (0..128).find(|i| indoors.room_of(*i) == Some(grid.room)).unwrap();
                let own = |p: &Vec3| grid.spaces.iter().any(|s| s.holds(Vec2::new(p.x, p.y), p.z));
                let places = (0..1000).map(|n| {
                    let [u, v, w] = [0.618_034, 0.754_878, 0.569_84].map(|g| (f64::from(n) * g).fract());
                    Vec3::new(0.1 + 4.8 * u, 0.1 + 3.8 * v, grid.min[2] + 4.0 * w)
                });
                let found: Vec<Vec3> = places.filter(own).take(50).collect();
                assert_eq!(found.len(), 50);
                for (i, p) in found.into_iter().enumerate() {
                    let normals =
                        [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [0.6, 0.0, -0.8]];
                    let [x, y, z] = normals[i % normals.len()];
                    let n = Vec3::new(x, y, z);
                    asked.push((number, p, n));
                    want.push(weighted_faces(&grid.interpolate(p).unwrap(), n));
                }
            }
            for ((got, want), at) in by_the_shader(&gpu, &texture, &asked).iter().zip(&want).zip(&asked) {
                for k in 0..3 {
                    assert!((f64::from(got[k]) - want[k]).abs() <= 1e-3 * want[k].max(1.0), "{at:?}: {got:?} and not {want:?}");
                }
            }
        }
    }

    /// The light does not jump anywhere in a room under a sloping ceiling, where some of the eight probes stand
    /// above it: a step of a millimetre changes it by no more than the steepest slope between two probes does.
    #[test]
    fn the_light_makes_no_step_under_a_sloping_ceiling() {
        let ring = [(0.1, 0.1), (4.9, 0.1), (4.9, 3.9), (0.1, 3.9)].map(|(x, y)| Vec2::new(x, y));
        let space = Space::new(ArchId(1), &[&ring[..]], 0.0, [0.0, 0.8, 2.0]).unwrap();
        let mut grid = room_grid(&[space], None).unwrap();
        assert!(grid.usable.contains(&false) && grid.usable.contains(&true));
        for i in 0..grid.faces.len() {
            grid.faces[i] = [[if grid.usable[i] { 100.0 + ((i * 37) % 50) as f64 } else { 0.0 }; 3]; 6];
        }
        grid.fill();
        assert!(grid.faces.iter().all(|f| (100.0..150.0).contains(&f[0][0])), "what is filled in lies between its neighbours");
        for z in [0.3, 1.9, 2.3, 3.0, 4.4] {
            let mut before = None;
            for n in 0..3800 {
                let now = grid.interpolate(Vec3::new(0.15, 0.1 + f64::from(n) * 0.001, z)).unwrap()[0][0];
                assert!(before.is_none_or(|b: f64| (b - now).abs() < 2.0), "z {z}, {n} mm: {before:?} to {now}");
                before = Some(now);
            }
        }
    }

    /// A probe inside a closed cupboard is not the room's, one in an open shelf is.
    #[test]
    fn a_probe_shut_in_a_cupboard_is_left_out() {
        let ring = [(0.0, 0.0), (4.8, 0.0), (4.8, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y));
        let space = Space::new(ArchId(1), &[&ring[..]], 0.0, [0.0, 0.0, 2.45]).unwrap();
        let cupboard = |open: bool| {
            // Round the probe at (0.4, 0.4, 1.2) alone.
            let (lo, hi) = ([0.1f32, 0.1, 0.9], [0.7f32, 0.7, 1.5]);
            let mut m = crate::types::Mesh::new("cabinet", ArchId(7));
            m.positions = (0..8).map(|n| [0, 1, 2].map(|k| if n >> k & 1 == 0 { lo[k] } else { hi[k] })).collect();
            let sides: [[u32; 4]; 6] = [[0, 2, 6, 4], [0, 1, 5, 4], [2, 3, 7, 6], [0, 1, 3, 2], [4, 5, 7, 6], [1, 3, 7, 5]];
            m.indices = sides[..if open { 5 } else { 6 }].iter().flat_map(|[a, b, c, d]| [*a, *b, *c, *a, *c, *d]).collect();
            Scene3d { meshes: vec![m], spaces: vec![space.clone()], ..Default::default() }
        };
        let (lighting, options) = (Lighting::default(), ProbeOptions::default());
        for (open, want) in [(true, 90), (false, 89)] {
            let scene = cupboard(open);
            let solver = Solver::build(&scene, &lighting, &options).unwrap();
            assert_eq!(solver.grids[0].usable.iter().filter(|u| **u).count(), want, "open: {open}");
        }
    }

    /// The grids worked out one probe at a time are the same numbers as `solve_grids` to the bit,
    /// whatever the steps: a pass reads only the traces and the pass before it.
    #[test]
    fn incremental_grids_match_solve_grids_to_the_bit() {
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
        let scene = Scene3d {
            meshes,
            spaces: vec![space],
            materials: BTreeMap::from([("energy".to_string(), MaterialDef { base_color: [0.5, 0.5, 0.5, 1.0], ..Default::default() })]),
            ..Default::default()
        };
        let hook = |albedo: [f64; 3]| {
            let direct = albedo.map(|a| std::f64::consts::PI / a);
            (direct, albedo)
        };
        let lighting = Lighting { sun: None, ..Lighting::default() };
        let options = ProbeOptions { bounces: 4, threads: 1, hit_light: Some(hook) };
        let (want, _) = solve_grids(&scene, &lighting, &options, 1);
        assert!(!want.is_empty(), "the box has a grid");
        let groups = group_keys(&scene, &lighting);
        let mut job = GridJob::new(Arc::new(scene), Arc::new(lighting), options, Arc::new(AtomicUsize::new(0)), 0, groups);
        let mut got: Vec<(ArchId, u32, RoomGrid)> = Vec::new();
        let (mut steps, mut parcels) = (0, 0);
        loop {
            let (parcel, more) = job.step();
            steps += 1;
            assert!(steps < 10_000, "the job never ends");
            match parcel {
                Some(GridParcel::Room(_, room, pass, grid)) => {
                    parcels += 1;
                    if let Some(slot) = got.iter_mut().find(|(r, _, _)| *r == room) {
                        assert!(pass > slot.1, "a room's passes come in order");
                        *slot = (room, pass, grid);
                    } else {
                        got.push((room, pass, grid));
                    }
                }
                Some(GridParcel::GroupDone(_)) | Some(GridParcel::Progress(_)) => {}
                None => {}
            }
            if !more {
                break;
            }
        }
        assert!(steps > parcels, "most steps trace a probe and send nothing");
        got.sort_by_key(|(room, _, _)| room.0);
        assert_eq!(got.len(), want.len());
        for ((_, _, grid), want) in got.iter().zip(&want) {
            assert_eq!(
                (grid.room, grid.min, grid.cell, grid.counts, grid.usable.clone()),
                (want.room, want.min, want.cell, want.counts, want.usable.clone())
            );
            assert_eq!(grid.faces, want.faces, "room {}: the incremental faces differ", grid.room.0);
        }
    }

    /// The grids worked out one probe at a time are the same numbers as `solve_grids` to the
    /// bit, in a house that reaches every branch: two rooms joined by a door, a window, a
    /// sun, a lamp, and a cupboard that shuts a probe in.
    #[test]
    fn incremental_grids_match_solve_grids_in_a_lit_house() {
        use cadcraft_doc::ArchModel;
        use cadcraft_doc::arch::{Level, LightFixture, Opening, OpeningKind, Room, Wall};
        let mut m = ArchModel::default();
        let corners = [(-0.1, -0.1), (10.1, -0.1), (10.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let mut w = Wall::new(Vec2::new(corners[k].0, corners[k].1), Vec2::new(corners[(k + 1) % 4].0, corners[(k + 1) % 4].1), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        let mut partition = Wall::new(Vec2::new(5.0, -0.1), Vec2::new(5.0, 4.1), 0.2);
        partition.height = 2.4;
        m.push_wall(partition);
        let mut window = Opening::new(ArchId(0), 2.5, 1.4, 1.3, cadcraft_doc::arch::OpeningKind::Window);
        window.sill = 0.9;
        m.push_opening(window);
        let mut door = Opening::new(ArchId(4), 1.5, 0.9, 2.1, OpeningKind::Door);
        door.sill = 0.0;
        m.push_opening(door);
        let mut fixture = LightFixture::new(ArchId(1), "Recessed pot light", Vec2::new(2.5, 2.0));
        if let Some(t) = cadcraft_arch::light::find_type("Recessed pot light") {
            fixture = cadcraft_arch::light::fixture_from_type(fixture.id, &t, fixture.position);
        }
        m.lights.push(fixture);
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        // The two halves of the house, by their own polygons: a door joins them for light,
        // not for the room list.
        m.rooms.push(Room {
            id: ArchId(0),
            polygon: [(-0.1, -0.1), (5.0, -0.1), (5.0, 4.1), (-0.1, 4.1)].map(|p| Vec2::new(p.0, p.1)).to_vec(),
            ..Default::default()
        });
        m.rooms.push(Room {
            id: ArchId(1),
            polygon: [(5.0, -0.1), (10.1, -0.1), (10.1, 4.1), (5.0, 4.1)].map(|p| Vec2::new(p.0, p.1)).to_vec(),
            ..Default::default()
        });
        let mut scene = Scene3d::build(&m);
        // A closed cupboard in the first room: a probe inside it is shut in.
        let (lo, hi) = ([0.1f32, 0.1, 0.9], [0.7f32, 0.7, 1.5]);
        let mut cupboard = crate::types::Mesh::new("cabinet", ArchId(7));
        cupboard.positions = (0..8).map(|n| [0, 1, 2].map(|k| if n >> k & 1 == 0 { lo[k] } else { hi[k] })).collect();
        let sides: [[u32; 4]; 6] = [[0, 2, 6, 4], [0, 1, 5, 4], [2, 3, 7, 6], [0, 1, 3, 2], [4, 5, 7, 6], [1, 3, 7, 5]];
        cupboard.indices = sides.iter().flat_map(|[a, b, c, d]| [*a, *b, *c, *a, *c, *d]).collect();
        scene.meshes.push(cupboard);
        let mut lighting = Lighting {
            sun: Some(crate::light::Light::from_sun(
                &crate::light::Sun { dir: [0.0, -0.5, 0.866], ..crate::light::Sun::default() },
                crate::light::Light::DEFAULT.ambient,
            )),
            ..Lighting::default()
        };
        lighting.look.sun.shadows = true;
        let options = ProbeOptions { bounces: 4, threads: 1, ..ProbeOptions::default() };
        let (want, _) = solve_grids(&scene, &lighting, &options, 1);
        assert!(want.len() >= 2, "two rooms, two grids: {}", want.len());
        assert!(want.iter().any(|g| g.usable.contains(&false)), "the cupboard shuts a probe in");
        assert!(want.iter().any(|g| g.faces.iter().any(|f| f.iter().any(|v| v.iter().any(|x| *x != 0.0)))), "sun and lamp light some probe");
        let groups = group_keys(&scene, &lighting);
        let mut job = GridJob::new(Arc::new(scene), Arc::new(lighting), options, Arc::new(AtomicUsize::new(0)), 0, groups);
        let mut got: Vec<(ArchId, u32, RoomGrid)> = Vec::new();
        let (mut steps, mut progress, mut since_progress) = (0, 0, 0);
        loop {
            let tracing = job.phase() == "trace";
            let (parcel, more) = job.step();
            steps += 1;
            assert!(steps < 100_000, "the job never ends");
            if tracing {
                since_progress += 1;
            }
            match parcel {
                Some(GridParcel::Progress(_)) => {
                    progress += 1;
                    assert!(since_progress > 0 && since_progress <= 64, "progress after {since_progress} trace steps");
                    since_progress = 0;
                }
                Some(GridParcel::Room(_, room, pass, grid)) => {
                    if let Some(slot) = got.iter_mut().find(|(r, _, _)| *r == room) {
                        assert!(pass > slot.1, "a room's passes come in order");
                        *slot = (room, pass, grid);
                    } else {
                        got.push((room, pass, grid));
                    }
                }
                Some(GridParcel::GroupDone(_)) => {}
                None => {}
            }
            if !more {
                break;
            }
        }
        assert!(progress > 0, "a long trace sends no news");
        got.sort_by_key(|(room, _, _)| room.0);
        assert_eq!(got.len(), want.len());
        for ((_, _, grid), want) in got.iter().zip(&want) {
            assert_eq!(
                (grid.room, grid.min, grid.cell, grid.counts, grid.usable.clone()),
                (want.room, want.min, want.cell, want.counts, want.usable.clone())
            );
            assert_eq!(grid.faces, want.faces, "room {}: the incremental faces differ", grid.room.0);
        }
    }

    /// The grids are worked out again when a wall's paint or anything of a lamp changes, and not for a note.
    #[test]
    fn the_key_knows_paint_and_lamps() {
        let lamp = cadcraft_arch3d::light::SceneLight {
            id: ArchId(1),
            kind: cadcraft_doc::arch::LightKind::Spot,
            position: Vec3::new(1.0, 1.0, 2.0),
            direction: -Vec3::Z,
            intensity: 100.0,
            color: [1.0; 3],
            cos_inner: 0.9,
            cos_outer: 0.8,
            ..Default::default()
        };
        let mut scene = Scene3d { meshes: vec![crate::types::Mesh::new("paint", ArchId(1))], lights: vec![lamp], ..Default::default() };
        scene.materials.insert("paint".into(), Default::default());
        let first = scene_key(&scene);
        scene.revision += 1;
        assert_eq!(scene_key(&scene), first, "a revision alone is no other light");
        let mut other = scene.clone();
        other.lights[0].direction = Vec3::new(1.0, 0.0, 0.0);
        assert_ne!(scene_key(&other), first, "a lamp turned");
        let mut other = scene.clone();
        other.lights[0].cos_outer = 0.5;
        assert_ne!(scene_key(&other), first, "a wider cone");
        scene.materials.insert("paint".into(), cadcraft_arch3d::MaterialDef { base_color: [0.9, 0.1, 0.1, 1.0], ..Default::default() });
        assert_ne!(scene_key(&scene), first, "another paint under the same name");
    }

    // --- C4: groups from the drawing, and a key that holds everything a group reads.

    /// Two rooms side by side, `ox` metres east, with an optional opening in the
    /// partition wall and an optional window in the west room's south wall.
    fn two_rooms(inner: Option<cadcraft_doc::arch::OpeningKind>, window: bool, ox: f64) -> Scene3d {
        two_rooms_at(inner, window, ox, 10, 2.5)
    }

    fn two_rooms_id(inner: Option<cadcraft_doc::arch::OpeningKind>, window: bool, ox: f64, base: u32) -> Scene3d {
        two_rooms_at(inner, window, ox, base, 2.5)
    }

    fn two_rooms_at(inner: Option<cadcraft_doc::arch::OpeningKind>, window: bool, ox: f64, base: u32, window_offset: f64) -> Scene3d {
        use cadcraft_doc::ArchModel;
        use cadcraft_doc::arch::{Level, Opening, Room, Wall};
        let mut m = ArchModel::default();
        let corners = [[ox, 0.0], [ox + 6.0, 0.0], [ox + 6.0, 4.0], [ox, 4.0]];
        for i in 0..4 {
            let mut w = Wall::new(Vec2::new(corners[i][0], corners[i][1]), Vec2::new(corners[(i + 1) % 4][0], corners[(i + 1) % 4][1]), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        let mut partition = Wall::new(Vec2::new(ox + 3.0, 0.0), Vec2::new(ox + 3.0, 4.0), 0.2);
        partition.height = 2.4;
        m.push_wall(partition);
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        if let Some(kind) = inner {
            let mut o = Opening::new(ArchId(4), 1.4, 0.9, 2.1, kind);
            o.sill = 0.0;
            m.push_opening(o);
        }
        if window {
            let mut o = Opening::new(ArchId(0), window_offset, 1.4, 1.3, cadcraft_doc::arch::OpeningKind::Window);
            o.sill = 0.9;
            m.push_opening(o);
        }
        for (id, (x0, x1)) in [(base, (ox + 0.1, ox + 2.9)), (base + 1, (ox + 3.1, ox + 5.9))] {
            let poly = [[x0, 0.1], [x1, 0.1], [x1, 3.9], [x0, 3.9]].map(|p| Vec2::new(p[0], p[1])).to_vec();
            m.rooms.push(Room { id: ArchId(id), polygon: poly, ..Default::default() });
        }
        Scene3d::build(&m)
    }

    fn sun_lighting(dir: [f64; 3]) -> Lighting {
        let mut lighting = Lighting {
            sun: Some(crate::light::Light::from_sun(
                &crate::light::Sun { dir: dir.map(|v| v as f32), ..crate::light::Sun::default() },
                crate::light::Light::DEFAULT.ambient,
            )),
            ..Lighting::default()
        };
        lighting.look.sun.shadows = true;
        lighting
    }

    #[test]
    fn groups_are_from_the_drawing() {
        let ids = |scene: &Scene3d| room_groups(scene).into_iter().map(|g| g.into_iter().map(|r| r.0).collect::<Vec<_>>()).collect::<Vec<_>>();
        assert_eq!(ids(&two_rooms(None, false, 0.0)), vec![vec![10], vec![11]], "closed partition: two groups");
        assert_eq!(ids(&two_rooms(Some(cadcraft_doc::arch::OpeningKind::Door), false, 0.0)), vec![vec![10, 11]], "a closed door joins");
        assert_eq!(ids(&two_rooms(Some(cadcraft_doc::arch::OpeningKind::Window), false, 0.0)), vec![vec![10, 11]], "an inner window joins");
        assert_eq!(ids(&two_rooms(None, true, 0.0)), vec![vec![10, 11]], "a window straddling the partition serves both rooms");
        assert_eq!(ids(&two_rooms_at(None, true, 0.0, 10, 1.5)), vec![vec![10], vec![11]], "a window clear of the partition joins nobody");
        // Two houses 20 m apart: four groups, none shared.
        let mut both = two_rooms(None, true, 0.0);
        let second = two_rooms_id(None, true, 20.0, 30);
        both.meshes.extend(second.meshes);
        both.spaces.extend(second.spaces);
        both.exits.extend(second.exits);
        assert_eq!(ids(&both), vec![vec![10, 11], vec![30, 31]], "houses 20 m apart share no group");
    }

    #[test]
    fn probe_joining_stays_inside_drawing_groups() {
        // What the probes see may only join rooms of one drawing group: solve
        // the whole scene, trace it, and compare the joining with the groups.
        let check = |scene: &Scene3d, lighting: &Lighting| {
            let solver = Solver::build(scene, lighting, &ProbeOptions::default()).expect("a solver");
            let (traces, _) = solver.trace_all(1);
            let joined: Vec<Vec<ArchId>> = joining(&traces).into_iter().map(|g| g.into_iter().map(|i| solver.grids[i].room).collect()).collect();
            let groups = room_groups(scene);
            for joined in &joined {
                assert!(groups.iter().any(|g| joined.iter().all(|r| g.contains(r))), "probes join {joined:?} across drawing groups {groups:?}");
            }
        };
        check(&two_rooms(None, true, 0.0), &sun_lighting([0.0, -0.5, 0.866]));
        check(&two_rooms(Some(cadcraft_doc::arch::OpeningKind::Door), true, 0.0), &sun_lighting([0.0, -0.5, 0.866]));
        check(&two_rooms(Some(cadcraft_doc::arch::OpeningKind::Window), true, 0.0), &sun_lighting([0.5, -0.5, 0.707]));
        let mut both = two_rooms(None, true, 0.0);
        let second = two_rooms_id(None, true, 20.0, 30);
        both.meshes.extend(second.meshes);
        both.spaces.extend(second.spaces);
        both.exits.extend(second.exits);
        check(&both, &sun_lighting([0.0, -0.5, 0.866]));
    }

    #[test]
    fn a_group_key_changes_with_each_input_of_its_solve() {
        // The window is clear of the partition: the east room has no light from outside.
        let scene = two_rooms_at(None, true, 0.0, 10, 1.5);
        let lighting = sun_lighting([0.0, 0.5, 0.866]);
        let (west, east) = (group_key(&scene, &lighting, &[ArchId(10)]), group_key(&scene, &lighting, &[ArchId(11)]));
        assert_ne!(west, east);
        // Order of meshes and of spaces is not an input.
        let mut shuffled = scene.clone();
        shuffled.meshes.reverse();
        shuffled.spaces.reverse();
        assert_eq!(group_key(&shuffled, &lighting, &[ArchId(10)]), west, "mesh and space order");
        // A wall taller: both keys (the wall bounds both rooms).
        let mut taller = scene.clone();
        for mesh in taller.meshes.iter_mut().filter(|m| m.object == ArchId(4)) {
            for p in mesh.positions.iter_mut() {
                p[2] *= 1.1;
            }
        }
        assert_ne!(group_key(&taller, &lighting, &[ArchId(10)]), west, "wall geometry");
        // A mesh moved inside one room only: the other's key stays.
        let mut moved = scene.clone();
        for mesh in moved.meshes.iter_mut().filter(|m| m.object == ArchId(11) && cadcraft_arch3d::probe::part_of(m) == "floor") {
            for p in mesh.positions.iter_mut() {
                p[0] += 0.01;
            }
        }
        assert_eq!(group_key(&moved, &lighting, &[ArchId(10)]), west, "east floor does not touch west");
        assert_ne!(group_key(&moved, &lighting, &[ArchId(11)]), east, "east floor touches east");
        // Another hour of the sun: only the group with an exit.
        let later = sun_lighting([0.5, -0.4, 0.75]);
        assert_ne!(group_key(&scene, &later, &[ArchId(10)]), west, "sun hour");
        assert_eq!(group_key(&scene, &later, &[ArchId(11)]), east, "a closed group takes no sun");
        // A sky of another key: only the group with an exit.
        let mut sky = crate::environment::Environment::uniform([200.0, 220.0, 260.0], 32, 16);
        sky.rekey();
        let mut lit = lighting.clone();
        lit.environment = Some(Arc::new(sky));
        assert_ne!(group_key(&scene, &lit, &[ArchId(10)]), west, "environment");
        assert_eq!(group_key(&scene, &lit, &[ArchId(11)]), east, "a closed group takes no sky");
        // A lamp in one room only.
        let lamp = |x: f64| cadcraft_arch3d::light::SceneLight {
            id: ArchId(50),
            kind: cadcraft_doc::arch::LightKind::Spot,
            position: Vec3::new(x, 2.0, 2.0),
            direction: -Vec3::Z,
            intensity: 100.0,
            color: [1.0; 3],
            cos_inner: 0.9,
            cos_outer: 0.8,
            ..Default::default()
        };
        let mut lamped = scene.clone();
        lamped.lights.push(lamp(1.5));
        assert_ne!(group_key(&lamped, &lighting, &[ArchId(10)]), west, "a lamp in west");
        assert_eq!(group_key(&lamped, &lighting, &[ArchId(11)]), east, "a lamp in west does not touch east");
        let mut brighter = lamped.clone();
        brighter.lights[0].intensity = 200.0;
        assert_ne!(group_key(&brighter, &lighting, &[ArchId(10)]), group_key(&lamped, &lighting, &[ArchId(10)]), "lamp brightness");
        // An outside mesh behind the house does not touch the window group;
        // one in front of the window does.
        let tree = |x: f64, y: f64| {
            let mut mesh = crate::types::Mesh::new("plant-crown", ArchId(60));
            mesh.positions = [
                [x, y, 0.0],
                [x + 2.0, y, 0.0],
                [x + 2.0, y + 2.0, 0.0],
                [x, y + 2.0, 0.0],
                [x, y, 3.0],
                [x + 2.0, y, 3.0],
                [x + 2.0, y + 2.0, 3.0],
                [x, y + 2.0, 3.0],
            ]
            .iter()
            .map(|p| p.map(|v| v as f32))
            .collect();
            mesh.indices = [[0, 1, 5, 0, 5, 4], [1, 2, 6, 1, 6, 5], [2, 3, 7, 2, 7, 6], [3, 0, 4, 3, 4, 7], [4, 5, 6, 4, 6, 7], [0, 3, 2, 0, 2, 1]]
                .iter()
                .flat_map(|t| t.iter().copied())
                .collect();
            mesh
        };
        let mut behind = scene.clone();
        behind.meshes.push(tree(2.0, 25.0));
        // What stands outdoors is in every group with an exit, so a tree
        // behind the house changes the key too: the group is solved on the
        // whole outdoors, not on a guess of what a ray can meet.
        assert_ne!(group_key(&behind, &lighting, &[ArchId(10)]), west, "a tree behind the house");
        let mut front = scene.clone();
        front.meshes.push(tree(2.0, -2.0));
        assert_ne!(group_key(&front, &lighting, &[ArchId(10)]), west, "a tree in front of the window");
    }

    #[test]
    fn painting_one_side_starts_only_its_room() {
        use cadcraft_doc::ArchModel;
        use cadcraft_doc::arch::{Level, Paint, Room, Wall};
        let build = |paint: Option<&str>| {
            let mut m = ArchModel::default();
            let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
            for i in 0..4 {
                let mut w = Wall::new(Vec2::new(corners[i][0], corners[i][1]), Vec2::new(corners[(i + 1) % 4][0], corners[(i + 1) % 4][1]), 0.2);
                w.height = 2.4;
                m.push_wall(w);
            }
            let mut partition = Wall::new(Vec2::new(3.0, 0.0), Vec2::new(3.0, 4.0), 0.2);
            partition.height = 2.4;
            m.push_wall(partition);
            m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
            for (id, (x0, x1)) in [(10u32, (0.1, 2.9)), (11, (3.1, 5.9))] {
                let poly = [[x0, 0.1], [x1, 0.1], [x1, 3.9], [x0, 3.9]].map(|p| Vec2::new(p[0], p[1])).to_vec();
                m.rooms.push(Room { id: ArchId(id), polygon: poly, ..Default::default() });
            }
            if let Some(side) = paint {
                m.paints.insert(
                    format!("wall/w4/{side}"),
                    Paint { material: Some(cadcraft_doc::arch::MaterialRef::Colour([200, 30, 30])), ..Default::default() },
                );
            }
            Scene3d::build(&m)
        };
        let lighting = sun_lighting([0.0, 0.5, 0.866]);
        let plain = build(None);
        let west = group_key(&plain, &lighting, &[ArchId(10)]);
        let east = group_key(&plain, &lighting, &[ArchId(11)]);
        let painted = build(Some("left"));
        assert_ne!(group_key(&painted, &lighting, &[ArchId(10)]), west, "paint on the west face");
        assert_eq!(group_key(&painted, &lighting, &[ArchId(11)]), east, "paint on the west face does not touch east");
    }

    #[test]
    fn solve_group_equals_solve_grids() {
        let scene = two_rooms(Some(cadcraft_doc::arch::OpeningKind::Door), true, 0.0);
        let lighting = sun_lighting([0.0, 0.5, 0.866]);
        let (whole, _) = solve_grids(&scene, &lighting, &ProbeOptions { threads: 1, ..ProbeOptions::default() }, 1);
        let mut by_group = Vec::new();
        for group in room_groups(&scene) {
            by_group.extend(solve_group(&scene, &lighting, &ProbeOptions { threads: 1, ..ProbeOptions::default() }, 1, &group).0);
        }
        assert_eq!(whole.len(), by_group.len());
        for (a, b) in whole.iter().zip(&by_group) {
            assert_eq!((a.room, a.faces.clone()), (b.room, b.faces.clone()), "room {}", a.room.0);
        }
    }

    /// A tree behind the house, from the sun's side: the sun shines from the
    /// south, a probe ray through the north window meets ground whose direct
    /// light the ray asks from the sun through the tree, though no cone or
    /// beam from the exit holds the tree. The key must change with the tree,
    /// and the solve on the group's own scene must give the faces of the whole
    /// scene: the key is a hash of exactly what the solve reads.
    #[test]
    fn a_tree_behind_the_house_changes_the_key_and_the_solve() {
        use cadcraft_doc::ArchModel;
        use cadcraft_doc::arch::{Level, Opening, OpeningKind, Room, Wall};
        let mut m = ArchModel::default();
        let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
        for i in 0..4 {
            let mut w = Wall::new(Vec2::new(corners[i][0], corners[i][1]), Vec2::new(corners[(i + 1) % 4][0], corners[(i + 1) % 4][1]), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let mut o = Opening::new(ArchId(2), 2.5, 1.4, 1.3, OpeningKind::Window);
        o.sill = 0.9;
        m.push_opening(o);
        let poly = [[0.1, 0.1], [5.9, 0.1], [5.9, 3.9], [0.1, 3.9]].map(|p| Vec2::new(p[0], p[1])).to_vec();
        m.rooms.push(Room { id: ArchId(10), polygon: poly, ..Default::default() });
        let mut scene = Scene3d::build(&m);
        let mut ground = crate::types::Mesh::new("ground", ArchId(99));
        ground.positions = [[-4.0, -6.0, 0.0], [10.0, -6.0, 0.0], [10.0, 14.0, 0.0], [-4.0, 14.0, 0.0]].iter().map(|p| p.map(|v| v as f32)).collect();
        ground.indices = [0, 1, 2, 0, 2, 3].iter().copied().collect();
        scene.meshes.push(ground);
        let mut with_tree = scene.clone();
        let mut tree = crate::types::Mesh::new("plant-crown", ArchId(60));
        tree.positions = [
            [2.0, -2.0, 0.0],
            [4.0, -2.0, 0.0],
            [4.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, -2.0, 3.0],
            [4.0, -2.0, 3.0],
            [4.0, 0.0, 3.0],
            [2.0, 0.0, 3.0],
        ]
        .iter()
        .map(|p| p.map(|v| v as f32))
        .collect();
        tree.indices = [[0, 1, 5, 0, 5, 4], [1, 2, 6, 1, 6, 5], [2, 3, 7, 2, 7, 6], [3, 0, 4, 3, 4, 7], [4, 5, 6, 4, 6, 7], [0, 3, 2, 0, 2, 1]]
            .iter()
            .flat_map(|t| t.iter().copied())
            .collect();
        with_tree.meshes.push(tree);
        let lighting = sun_lighting([0.0, 0.5, 0.866]);
        let options = ProbeOptions { threads: 1, ..ProbeOptions::default() };
        assert_ne!(
            group_key(&scene, &lighting, &[ArchId(10)]),
            group_key(&with_tree, &lighting, &[ArchId(10)]),
            "the tree behind the house changes the light through the window, so the key must change"
        );
        let (treed, _) = solve_group(&with_tree, &lighting, &options, 1, &[ArchId(10)]);
        let (whole, _) = solve_grids(&with_tree, &lighting, &options, 1);
        assert_eq!(whole.len(), 1);
        assert_eq!(whole[0].faces, treed[0].faces, "the group solve reads the same scene as the whole solve");
    }

    /// A closed group (no exit, ceiling over it) is solved on only what lies
    /// in or on its rooms, with no sun or sky: the numbers stay within 1%
    /// of the whole-scene solve on the two-room house.
    #[test]
    fn a_closed_group_matches_the_whole_scene_within_one_percent() {
        let scene = two_rooms(None, false, 0.0);
        let lighting = sun_lighting([0.0, -0.5, 0.866]);
        let options = ProbeOptions { threads: 1, ..ProbeOptions::default() };
        assert!(group_closed(&scene, &[ArchId(10)]), "west is closed: no exit, ceiling over it");
        assert!(group_closed(&scene, &[ArchId(11)]), "east is closed too");
        let solver = Solver::build(&scene, &lighting, &options).expect("a solver");
        let (whole, _) = solver.run(1);
        for room in [ArchId(10), ArchId(11)] {
            let (group, _) = solve_group(&scene, &lighting, &options, 1, &[room]);
            assert_eq!(group.len(), 1);
            let want = whole.iter().find(|g| g.room == room).expect("whole grid");
            let scale = want.faces.iter().flatten().flatten().copied().fold(0.0f64, f64::max).max(1.0);
            let diff = group[0]
                .faces
                .iter()
                .zip(&want.faces)
                .flat_map(|(a, b)| a.iter().zip(b).flat_map(|(x, y)| x.iter().zip(y).map(|(u, v)| (*u - *v).abs())))
                .fold(0.0f64, f64::max);
            assert!(diff <= 0.01 * scale, "room {}: closed-group faces differ by {diff} on a scale of {scale}", room.0);
        }
    }

    /// The error of cutting each group out of the whole scene, on two
    /// houses 20 m apart: the group solves against the whole-scene solve.
    #[test]
    fn two_houses_group_solves_match_the_whole_scene() {
        let mut both = two_rooms(None, true, 0.0);
        let second = two_rooms_id(None, true, 20.0, 30);
        both.meshes.extend(second.meshes);
        both.spaces.extend(second.spaces);
        both.exits.extend(second.exits);
        both.lights.extend(second.lights);
        let lighting = sun_lighting([0.0, -0.5, 0.866]);
        let options = ProbeOptions { threads: 1, ..ProbeOptions::default() };
        let mut solver = Solver::build(&both, &lighting, &options).expect("a solver");
        let (patches, _) = solver.patches();
        solver.patches = patches;
        let (whole, _) = solver.run(1);
        let (grouped, _) = solve_grids(&both, &lighting, &options, 1);
        assert_eq!(whole.len(), grouped.len());
        let scale = whole.iter().flat_map(|g| &g.faces).flatten().flatten().copied().fold(0.0f64, f64::max).max(1.0);
        let mut worst = 0.0f64;
        for want in &whole {
            let got = grouped.iter().find(|g| g.room == want.room).expect("group grid");
            let diff = got
                .faces
                .iter()
                .zip(&want.faces)
                .flat_map(|(a, b)| a.iter().zip(b).flat_map(|(x, y)| x.iter().zip(y).map(|(u, v)| (*u - *v).abs())))
                .fold(0.0f64, f64::max);
            worst = worst.max(diff);
            eprintln!("two houses room {}: max face diff {diff:.4} on a scale of {scale:.1} ({:.3}%)", want.room.0, 100.0 * diff / scale);
        }
        assert!(worst <= 0.05 * scale, "group solves differ from the whole scene by {worst} on a scale of {scale}");
    }

    /// Hostile rooms: no edges, three corners, a thousand, zero height,
    /// NaN. `room_groups` and the key must not panic, and a room with no
    /// usable outline stays alone.
    #[test]
    fn room_groups_tolerates_hostile_spaces() {
        let space =
            |id: u32, edges: Vec<[f64; 4]>, low: f64, ceiling: [f64; 3]| Space { room: ArchId(id), edges, low, ceiling, ..Default::default() };
        let rect =
            |x0: f64, y0: f64, x1: f64, y1: f64| -> Vec<[f64; 4]> { vec![[x0, y0, x1, y0], [x1, y0, x1, y1], [x1, y1, x0, y1], [x0, y1, x0, y0]] };
        let mut scene = Scene3d { ..Default::default() };
        scene.spaces = vec![
            space(1, Vec::new(), 0.0, [0.0, 0.0, 2.4]),
            space(2, vec![[0.0, 0.0, 1.0, 0.0], [1.0, 0.0, 1.0, 1.0], [1.0, 1.0, 0.0, 1.0]], 0.0, [0.0, 0.0, 2.4]),
            space(3, (0..1000).map(|i| [i as f64, 0.0, i as f64 + 1.0, 1.0]).collect(), 0.0, [0.0, 0.0, 2.4]),
            space(4, rect(10.0, 0.0, 12.0, 2.0), 2.4, [0.0, 0.0, 2.4]),
            space(5, rect(20.0, 0.0, 22.0, 2.0), 0.0, [0.0, 0.0, f64::NAN]),
            space(6, rect(f64::NAN, 0.0, 32.0, 2.0), 0.0, [0.0, 0.0, 2.4]),
            space(7, rect(40.0, 0.0, 42.0, 2.0), 0.0, [0.0, 0.0, 2.4]),
        ];
        let groups = room_groups(&scene);
        let ids: Vec<Vec<u32>> = groups.iter().map(|g| g.iter().map(|r| r.0).collect()).collect();
        for alone in [1u32, 2, 5, 6, 7] {
            assert!(ids.contains(&vec![alone]), "room {alone} stays alone: {ids:?}");
        }
        assert!(ids.contains(&vec![3, 4]), "the strip and the room at its ceiling join as a floor hole: {ids:?}");
        let lighting = sun_lighting([0.0, 0.5, 0.866]);
        for group in &groups {
            let _ = group_key(&scene, &lighting, group);
            let (cut, _) = group_scene_parts(&scene, group);
            assert!(cut.spaces.iter().all(|s| group.contains(&s.room)));
            // Solving a hostile room must not panic; a room with no usable
            // outline gets no grid, a triangle or a strip gets one.
            let (grids, _) = solve_group(&scene, &lighting, &ProbeOptions { threads: 1, ..ProbeOptions::default() }, 1, group);
            assert!(grids.len() <= 1);
        }
    }

    /// Five hundred rooms and five thousand meshes: the groups come out in
    /// release in 12 ms, in steps beside the window otherwise.
    #[test]
    fn room_groups_of_five_hundred_rooms_is_fast() {
        let mut scene = Scene3d { ..Default::default() };
        // Rooms inset from wall centrelines, with a wall mesh between
        // neighbours: no hole, so no two rooms join.
        let wall = |x0: f64, y0: f64, x1: f64, y1: f64, i: u32| {
            let mut mesh = crate::types::Mesh::new("wall", ArchId(10_000 + i));
            mesh.positions = [[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0], [x0, y0, 2.4], [x1, y0, 2.4], [x1, y1, 2.4], [x0, y1, 2.4]]
                .iter()
                .map(|p| p.map(|v| v as f32))
                .collect();
            mesh.indices = [[0, 1, 5, 0, 5, 4], [1, 2, 6, 1, 6, 5], [2, 3, 7, 2, 7, 6], [3, 0, 4, 3, 4, 7], [4, 5, 6, 4, 6, 7], [0, 3, 2, 0, 2, 1]]
                .iter()
                .flat_map(|t| t.iter().copied())
                .collect();
            mesh
        };
        let mut wi = 0u32;
        for row in 0..20u32 {
            for col in 0..25u32 {
                let (x0, y0) = (col as f64 * 4.4 + 0.1, row as f64 * 4.4 + 0.1);
                scene.spaces.push(Space {
                    room: ArchId(row * 25 + col + 1),
                    edges: vec![
                        [x0, y0, x0 + 4.2, y0],
                        [x0 + 4.2, y0, x0 + 4.2, y0 + 4.2],
                        [x0 + 4.2, y0 + 4.2, x0, y0 + 4.2],
                        [x0, y0 + 4.2, x0, y0],
                    ],
                    low: 0.0,
                    ceiling: [0.0, 0.0, 2.4],
                    ..Default::default()
                });
                scene.meshes.push(wall(col as f64 * 4.4 - 0.1, row as f64 * 4.4, col as f64 * 4.4 + 4.4, row as f64 * 4.4 + 0.2, wi));
                wi += 1;
                scene.meshes.push(wall(col as f64 * 4.4, row as f64 * 4.4 - 0.1, col as f64 * 4.4 + 0.2, row as f64 * 4.4 + 4.4, wi));
                wi += 1;
            }
        }
        for i in 0..5000u32 {
            let mut mesh = crate::types::Mesh::new("wall", ArchId(i));
            let (x, y) = ((i % 100) as f64 * 1.0, (i / 100) as f64 * 1.0);
            mesh.positions = [[x, y, 0.0], [x + 1.0, y, 0.0], [x + 1.0, y, 2.4], [x, y, 2.4]].iter().map(|p| p.map(|v| v as f32)).collect();
            mesh.indices = [0, 1, 2, 0, 2, 3].iter().copied().collect();
            scene.meshes.push(mesh);
        }
        let groups = room_groups(&scene);
        // The best of five: others may be at work on this machine.
        let elapsed = (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                assert_eq!(room_groups(&scene), groups);
                start.elapsed()
            })
            .min()
            .unwrap_or_default();
        eprintln!("room_groups of 500 rooms and 5000 meshes: {:?}, {} groups", elapsed, groups.len());
        assert_eq!(groups.len(), 500, "no wall joins two of the bare rooms");
        if !cfg!(debug_assertions) {
            assert!(elapsed.as_secs_f64() * 1000.0 <= 12.0, "room_groups took {elapsed:?}");
        }
    }

    /// A partition house: two rooms side by side, a partition wall from
    /// `partition.0` to `partition.1` along y, of `height`, with an
    /// optional opening (kind, sill, height) in it.
    fn partition_house(partition: (f64, f64), height: f64, opening: Option<(cadcraft_doc::arch::OpeningKind, f64, f64)>) -> Scene3d {
        use cadcraft_doc::ArchModel;
        use cadcraft_doc::arch::{Level, Opening, Room, Wall};
        let mut m = ArchModel::default();
        let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
        for i in 0..4 {
            let mut w = Wall::new(Vec2::new(corners[i][0], corners[i][1]), Vec2::new(corners[(i + 1) % 4][0], corners[(i + 1) % 4][1]), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        let mut partition = Wall::new(Vec2::new(3.0, partition.0), Vec2::new(3.0, partition.1), 0.2);
        partition.height = height;
        m.push_wall(partition);
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        if let Some((kind, sill, height)) = opening {
            let mut o = Opening::new(ArchId(4), 1.4, 0.9, height, kind);
            o.sill = sill;
            m.push_opening(o);
        }
        for (id, (x0, x1)) in [(10u32, (0.1, 2.9)), (11, (3.1, 5.9))] {
            let poly = [[x0, 0.1], [x1, 0.1], [x1, 3.9], [x0, 3.9]].map(|p| Vec2::new(p[0], p[1])).to_vec();
            m.rooms.push(Room { id: ArchId(id), polygon: poly, ..Default::default() });
        }
        Scene3d::build(&m)
    }

    /// The partition of `scene` is `expected`, and what the probes see
    /// joins only rooms of one group.
    fn assert_partition(scene: &Scene3d, expected: Vec<Vec<u32>>) {
        let got: Vec<Vec<u32>> = room_groups(scene).iter().map(|g| g.iter().map(|r| r.0).collect()).collect();
        assert_eq!(got, expected, "partition");
        let lighting = sun_lighting([0.0, -0.5, 0.866]);
        let solver = Solver::build(scene, &lighting, &ProbeOptions::default()).expect("a solver for the joining check");
        let (traces, _) = solver.trace_all(1);
        let joined: Vec<Vec<u32>> = joining(&traces).into_iter().map(|g| g.into_iter().map(|i| solver.grids[i].room.0).collect()).collect();
        for j in &joined {
            assert!(expected.iter().any(|g| j.iter().all(|r| g.contains(r))), "probes join {j:?} across drawing groups {expected:?}");
        }
    }

    #[test]
    fn groups_by_what_joins_them() {
        use cadcraft_doc::arch::OpeningKind;
        // A cased opening: a hole with no frame, leaf or glass.
        assert_partition(&partition_house((0.0, 4.0), 2.4, Some((OpeningKind::CasedOpening, 0.0, 2.1))), vec![vec![10, 11]]);
        // A pass-through: the hole starts above a counter.
        assert_partition(&partition_house((0.0, 4.0), 2.4, Some((OpeningKind::CasedOpening, 1.0, 1.1))), vec![vec![10, 11]]);
        // A half wall: open above it.
        assert_partition(&partition_house((0.0, 4.0), 1.0, None), vec![vec![10, 11]]);
        // A wall shorter than the room: open beside its end.
        assert_partition(&partition_house((0.0, 2.0), 2.4, None), vec![vec![10, 11]]);
        // A solid wall separates.
        assert_partition(&partition_house((0.0, 4.0), 2.4, None), vec![vec![10], vec![11]]);
    }

    /// A box mesh from (x0, y0, z0) to (x1, y1, z1).
    fn box_mesh(material: &str, object: u32, from: [f64; 3], to: [f64; 3]) -> crate::types::Mesh {
        let mut mesh = crate::types::Mesh::new(material, ArchId(object));
        mesh.positions = [
            [from[0], from[1], from[2]],
            [to[0], from[1], from[2]],
            [to[0], to[1], from[2]],
            [from[0], to[1], from[2]],
            [from[0], from[1], to[2]],
            [to[0], from[1], to[2]],
            [to[0], to[1], to[2]],
            [from[0], to[1], to[2]],
        ]
        .iter()
        .map(|p| p.map(|v| v as f32))
        .collect();
        mesh.indices = [[0, 1, 5, 0, 5, 4], [1, 2, 6, 1, 6, 5], [2, 3, 7, 2, 7, 6], [3, 0, 4, 3, 4, 7], [4, 5, 6, 4, 6, 7], [0, 3, 2, 0, 2, 1]]
            .iter()
            .flat_map(|t| t.iter().copied())
            .collect();
        mesh
    }

    fn rect_space(id: u32, x0: f64, y0: f64, x1: f64, y1: f64, low: f64, ceiling: f64) -> Space {
        Space {
            room: ArchId(id),
            edges: vec![[x0, y0, x1, y0], [x1, y0, x1, y1], [x1, y1, x0, y1], [x0, y1, x0, y0]],
            low,
            ceiling: [0.0, 0.0, ceiling],
            ..Default::default()
        }
    }

    /// Two storeys over one plan, with a stair when `stair` is set.
    fn stacked_scene(stair: bool) -> Scene3d {
        let mut scene = Scene3d { ..Default::default() };
        scene.spaces = vec![rect_space(10, 0.1, 0.1, 5.9, 3.9, 0.0, 2.4), rect_space(11, 0.1, 0.1, 5.9, 3.9, 2.4, 4.8)];
        scene.meshes = vec![
            box_mesh("floor-wood", 10, [0.0, 0.0, -0.15], [6.0, 4.0, 0.0]),
            box_mesh("floor-wood", 11, [0.0, 0.0, 2.4], [6.0, 4.0, 2.55]),
            box_mesh("ceiling", 11, [0.0, 0.0, 4.8], [6.0, 4.0, 4.95]),
            box_mesh("wall", 0, [0.0, -0.1, 0.0], [6.0, 0.1, 4.8]),
            box_mesh("wall", 1, [5.9, 0.0, 0.0], [6.1, 4.0, 4.8]),
            box_mesh("wall", 2, [0.0, 3.9, 0.0], [6.0, 4.1, 4.8]),
            box_mesh("wall", 3, [-0.1, 0.0, 0.0], [0.1, 4.0, 4.8]),
        ];
        if stair {
            scene.meshes.push(box_mesh("stair", 12, [4.0, 0.0, 0.0], [5.5, 2.0, 2.4]));
        }
        scene
    }

    /// Two rooms at different levels, a partition wall of `wall_height`.
    fn split_level_scene(wall_height: f64) -> Scene3d {
        let mut scene = Scene3d { ..Default::default() };
        scene.spaces = vec![rect_space(10, 0.1, 0.1, 2.9, 3.9, 0.0, 2.4), rect_space(11, 3.1, 0.1, 5.9, 3.9, 1.2, 3.6)];
        scene.meshes = vec![
            box_mesh("floor-wood", 10, [0.0, 0.0, -0.15], [6.0, 4.0, 0.0]),
            box_mesh("floor-wood", 11, [0.0, 0.0, 1.05], [6.0, 4.0, 1.2]),
            box_mesh("wall", 0, [0.0, -0.1, 0.0], [6.0, 0.1, 3.6]),
            box_mesh("wall", 1, [5.9, 0.0, 0.0], [6.1, 4.0, 3.6]),
            box_mesh("wall", 2, [0.0, 3.9, 0.0], [6.0, 4.1, 3.6]),
            box_mesh("wall", 3, [-0.1, 0.0, 0.0], [0.1, 4.0, 3.6]),
            box_mesh("wall", 4, [2.9, 0.0, 0.0], [3.1, 4.0, wall_height]),
        ];
        scene
    }

    #[test]
    fn groups_by_stairs_storeys_and_split_levels() {
        // A stair through a hole in the floor.
        assert_partition(&stacked_scene(true), vec![vec![10, 11]]);
        // No stair, and a whole floor between them.
        assert_partition(&stacked_scene(false), vec![vec![10], vec![11]]);
        // A split level with the wall below the upper room's floor: open.
        assert_partition(&split_level_scene(1.8), vec![vec![10, 11]]);
        // A split level with a wall to the upper ceiling: separate.
        assert_partition(&split_level_scene(3.6), vec![vec![10], vec![11]]);
    }

    /// A wall along x from `x0` to `x1` on `y`, 0.2 m thick and 2.4 m high, with a hole from floor to 2.1 m
    /// over `hole`, as the boxes left and right of it and the one over it.
    fn wall_with_hole(object: u32, (x0, x1): (f64, f64), y: f64, hole: Option<(f64, f64)>) -> Vec<crate::types::Mesh> {
        let part = |n: u32, a: f64, b: f64, z: f64| box_mesh("wall", object + n, [a, y - 0.1, z], [b, y + 0.1, 2.4]);
        match hole {
            None => vec![part(0, x0, x1, 0.0)],
            Some((a, b)) => vec![part(0, x0, a, 0.0), part(1, b, x1, 0.0), part(2, a, b, 2.1)],
        }
    }

    /// Two rooms 12 m long behind one another, with the wall between them as given.
    fn long_rooms(hole: Option<(f64, f64)>) -> Scene3d {
        let mut scene = Scene3d { ..Default::default() };
        scene.spaces = vec![rect_space(10, 0.1, 0.1, 11.9, 3.9, 0.0, 2.4), rect_space(11, 0.1, 4.1, 11.9, 7.9, 0.0, 2.4)];
        scene.meshes = vec![
            box_mesh("floor-wood", 10, [0.0, 0.0, -0.15], [12.0, 4.0, 0.0]),
            box_mesh("floor-wood", 11, [0.0, 4.0, -0.15], [12.0, 8.0, 0.0]),
            box_mesh("ceiling", 10, [0.0, 0.0, 2.4], [12.0, 8.0, 2.5]),
            box_mesh("wall", 20, [-0.1, -0.1, 0.0], [0.1, 8.1, 2.4]),
            box_mesh("wall", 21, [11.9, -0.1, 0.0], [12.1, 8.1, 2.4]),
        ];
        scene.meshes.extend(wall_with_hole(30, (0.0, 12.0), 0.0, None));
        scene.meshes.extend(wall_with_hole(40, (0.0, 12.0), 8.0, None));
        scene.meshes.extend(wall_with_hole(50, (0.0, 12.0), 4.0, hole));
        scene
    }

    /// A door joins two rooms wherever it is in a long wall, and the same wall without it does not.
    #[test]
    fn a_door_anywhere_in_a_long_wall_joins() {
        for n in 0..22 {
            let at = 0.3 + 0.5 * f64::from(n);
            assert_partition(&long_rooms(Some((at, at + 0.8))), vec![vec![10, 11]]);
        }
        assert_partition(&long_rooms(None), vec![vec![10], vec![11]]);
    }

    /// Storeys are joined by a hole in what lies between them, and by nothing else.
    #[test]
    fn storeys_are_joined_by_a_hole_and_not_by_lying_on_each_other() {
        let storeys = |hole: bool| {
            let mut scene = stacked_scene(false);
            scene.meshes.retain(|m| m.object != ArchId(11) || !m.material.starts_with("floor"));
            if hole {
                // A void of 1 m by 1 m in a corner.
                scene.meshes.push(box_mesh("floor-wood", 11, [0.0, 0.0, 2.4], [4.9, 4.0, 2.55]));
                scene.meshes.push(box_mesh("floor-wood", 11, [4.9, 1.1, 2.4], [6.0, 4.0, 2.55]));
            } else {
                scene.meshes.push(box_mesh("floor-wood", 11, [0.0, 0.0, 2.4], [6.0, 4.0, 2.55]));
            }
            scene
        };
        assert_partition(&storeys(true), vec![vec![10, 11]]);
        assert_partition(&storeys(false), vec![vec![10], vec![11]]);
    }

    /// Three rooms in a row between two walls that run past all of them: the one in the middle has no corner of
    /// either wall, and they are its walls all the same.
    #[test]
    fn a_closed_room_keeps_the_walls_that_run_past_it() {
        let mut scene = Scene3d { ..Default::default() };
        scene.spaces = (0..3).map(|i| rect_space(10 + i, f64::from(i) * 4.0 + 0.1, 0.1, f64::from(i) * 4.0 + 3.9, 3.9, 0.0, 2.4)).collect();
        scene.meshes =
            (0..3).map(|i| box_mesh("floor-wood", 10 + i, [f64::from(i) * 4.0, 0.0, -0.15], [f64::from(i) * 4.0 + 4.0, 4.0, 0.0])).collect();
        scene.meshes.push(box_mesh("ceiling", 10, [0.0, 0.0, 2.4], [12.0, 4.0, 2.5]));
        scene.meshes.extend(wall_with_hole(30, (-0.1, 12.1), 0.0, None));
        scene.meshes.extend(wall_with_hole(40, (-0.1, 12.1), 4.0, None));
        scene.meshes.extend((0..4).map(|i| box_mesh("wall", 50 + i, [f64::from(i) * 4.0 - 0.1, 0.0, 0.0], [f64::from(i) * 4.0 + 0.1, 4.0, 2.4])));
        let rooms = [ArchId(11)];
        assert!(group_closed(&scene, &rooms));
        let (cut, _) = group_scene_parts(&scene, &rooms);
        for (object, what) in [(30, "south wall"), (40, "north wall"), (10, "ceiling")] {
            let here = cut.meshes.iter().filter(|m| m.object == ArchId(object)).any(|m| m.bounds().min[0] <= 4.0 && m.bounds().max[0] >= 8.0);
            assert!(here, "the room in the middle has lost its {what}");
        }
    }

    /// A room without a wall on one side is not closed, whatever is over it: light comes in there.
    #[test]
    fn a_room_open_to_the_side_is_not_closed() {
        let mut scene = long_rooms(None);
        assert!(group_closed(&scene, &[ArchId(10)]));
        scene.meshes.retain(|m| m.object != ArchId(30));
        assert!(!group_closed(&scene, &[ArchId(10)]), "the south side is open");
        assert!(group_closed(&scene, &[ArchId(11)]));
        // A hole in the ceiling over the other end.
        let mut scene = long_rooms(None);
        scene.meshes.retain(|m| m.material != "ceiling");
        scene.meshes.push(box_mesh("ceiling", 10, [0.0, 0.0, 2.4], [10.0, 8.0, 2.5]));
        assert!(!group_closed(&scene, &[ArchId(10)]), "there is sky over the east end");
    }

    /// Corners very far away are looked at no longer than others.
    #[test]
    fn rooms_and_walls_as_large_as_a_planet_take_no_time() {
        for far in [1e7, 1e12, 1e30] {
            let mut scene = long_rooms(None);
            scene.spaces.push(rect_space(12, 20.0, 0.0, far, far, 0.0, 2.4));
            scene.spaces.push(rect_space(13, -far, -far, far, far, 2.4, far));
            scene.meshes.push(box_mesh("wall", 60, [20.0, 20.0, 0.0], [far, far, far]));
            let start = std::time::Instant::now();
            let groups = room_groups(&scene);
            assert!(groups.iter().flatten().count() == 4);
            assert!(start.elapsed().as_secs_f64() < 2.0, "{far}: {:?}", start.elapsed());
        }
    }
}
