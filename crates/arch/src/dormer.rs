//! Dormers and skylights worked out: the plane they stand in, their walls, their roof, the hole they
//! cut and the line where the two roofs meet.
//!
//! Everything is computed in the frame of the main plane: `u` along its eave, `v` up its slope in plan,
//! both from the middle of the front wall's outer face. Over a point `(u, v)` the main roof is a slab
//! `lift` high in the vertical from `foot + slope * v`. The dormer's roof is given the same vertical
//! height, so the undersides and the tops of the two meet in one plan line, and a cut straight down that
//! line leaves neither a gap nor an overlap.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ArchId, Dormer, DormerKind, PlanePart, Roof, RoofEdge, RoofEdgeKind, RoofPlane, dormer_label};
use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::{Vec2, point_in_polygon};

use crate::roof_shape::{clean, clip, edge_between, shared};

/// How far up the slope a facet is taken before it is cut to the main roof (metres).
const FAR: f64 = 1e3;
/// Strips of a curved dormer.
const STRIPS: usize = 24;
/// The least slope of a roof plane a dormer stands in.
const MIN_SLOPE: f64 = 0.05;
/// The least wall left round a window (metres).
const WINDOW_MARGIN: f64 = 0.05;
/// How far a skylight's frame stands above the roof (metres).
const CURB: f64 = 0.08;
/// Width of a skylight's frame (metres).
const CURB_WIDTH: f64 = 0.06;

/// The plan frame of a dormer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub origin: Vec2,
    /// Along the eave, with the uphill side on its left.
    pub along: Vec2,
    pub up: Vec2,
}

impl Frame {
    pub fn world(&self, p: Vec2) -> Vec2 {
        self.origin + self.along * p.x + self.up * p.y
    }

    pub fn local(&self, p: Vec2) -> Vec2 {
        let d = p - self.origin;
        Vec2::new(d.dot(self.along), d.dot(self.up))
    }

    fn ring(&self, ring: &[Vec2]) -> Vec<Vec2> {
        ring.iter().map(|p| self.world(*p)).collect()
    }
}

/// A height that is linear over the plan: `c + a u + b v`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Linear {
    pub a: f64,
    pub b: f64,
    pub c: f64,
}

impl Piece {
    pub fn new(ring: Vec<Vec2>, under: Linear, top: Linear) -> Piece {
        Piece { ring, under, top }
    }
}

impl Linear {
    pub fn at(&self, p: Vec2) -> f64 {
        self.c + self.a * p.x + self.b * p.y
    }

    fn raised(&self, by: f64) -> Linear {
        Linear { c: self.c + by, ..*self }
    }
}

/// A solid between two linear heights over a plan ring, in the dormer's frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Piece {
    pub ring: Vec<Vec2>,
    pub under: Linear,
    pub top: Linear,
}

/// The front wall: the same outline at its outer and inner face, point for point, as `(u, height)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Front {
    pub outer: Vec<Vec2>,
    pub inner: Vec<Vec2>,
    /// The window's opening `[left, sill, right, head]`, if it has one.
    pub window: Option<[f64; 4]>,
}

/// A dormer or skylight worked out over its roof plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    pub id: ArchId,
    pub kind: DormerKind,
    /// The roof and the plane of it (by index) the dormer stands in.
    pub roof: ArchId,
    pub plane: usize,
    /// The wall under the plane's eave.
    pub eave_wall: Option<ArchId>,
    pub frame: Frame,
    /// The main roof's underside.
    pub main: Linear,
    /// Vertical height of the roof slabs, the main one's and the dormer's.
    pub lift: f64,
    /// The dormer's roof in facets, their undersides.
    pub facets: Vec<(Vec<Vec2>, Linear)>,
    /// The hole in the main roof, in plan (world).
    pub hole: Vec<Vec2>,
    /// What stays of the main roof inside the hole: under the dormer's eaves where its roof dips into the
    /// main one.
    pub rest: Vec<Piece>,
    pub cheeks: Vec<Piece>,
    pub front: Option<Front>,
    /// The clear opening between the walls, in plan (world); a ceiling under it goes up into the dormer.
    pub inside: Vec<Vec2>,
    /// The frame and the pane of a skylight.
    pub curb: Vec<Piece>,
    pub pane: Option<Piece>,
    pub wall_thickness: f64,
}

/// The plane of a roof on `level` over `p`, with its roof.
fn plane_over(model: &ArchModel, level: u32, p: Vec2) -> Option<(&Roof, usize, &RoofPlane)> {
    let roofs = model.roofs.iter().filter(|r| r.level == level);
    roofs
        .flat_map(|r| r.planes.iter().enumerate().map(move |(i, q)| (r, i, q)))
        .find(|(_, _, q)| q.is_covering() && crate::ceiling::ring_holds(&q.ring, p))
}

/// The dormer's roof before it is cut to the main one.
struct Shape {
    /// Convex pieces of the plan with their underside.
    facets: Vec<(Vec<Vec2>, Linear)>,
    /// Half the width over the roof's own eaves.
    reach: f64,
    /// The `u` where its underside bends, from left to right, both ends included.
    bends: Vec<f64>,
}

impl Shape {
    /// The underside over the line `u`, away from the front.
    fn over(&self, u: f64) -> Linear {
        let far = |r: &[Vec2]| r.iter().any(|p| p.y > FAR / 2.0);
        let holds = |r: &[Vec2]| {
            let (lo, hi) = span(r, |p| p.x);
            u >= lo - 1e-9 && u <= hi + 1e-9
        };
        let on = self.facets.iter().filter(|(r, _)| far(r) && holds(r));
        on.map(|(_, z)| *z).min_by(|p, q| p.at(Vec2::new(u, 0.0)).total_cmp(&q.at(Vec2::new(u, 0.0)))).unwrap_or_default()
    }
}

fn span(ring: &[Vec2], of: impl Fn(&Vec2) -> f64) -> (f64, f64) {
    ring.iter().map(of).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

fn strip(from: f64, to: f64, front: f64) -> Vec<Vec2> {
    vec![Vec2::new(from, front), Vec2::new(to, front), Vec2::new(to, FAR), Vec2::new(from, FAR)]
}

/// The dormer's roof over walls whose tops lie at `eave`; an eyebrow starts there too.
fn shape_of(d: &Dormer, eave: f64) -> Result<Shape, String> {
    let half = d.width / 2.0;
    let pitch = d.pitch / 12.0;
    let front = -d.overhang;
    let reach = if d.kind == DormerKind::Eyebrow { half } else { half + d.overhang };
    let side = |sign: f64| Linear { a: -sign * pitch, b: 0.0, c: eave + pitch * half };
    let curve = |points: Vec<[f64; 2]>| {
        let knots: Vec<Vec2> = points.iter().map(|p| Vec2::new(p[0] - half, eave + p[1])).collect();
        let facets = knots.windows(2).map(|w| {
            let a = (w[1].y - w[0].y) / (w[1].x - w[0].x);
            (strip(w[0].x, w[1].x, front), Linear { a, b: 0.0, c: w[0].y - a * w[0].x })
        });
        Shape { facets: facets.collect(), reach, bends: knots.iter().map(|p| p.x).collect() }
    };
    match d.kind {
        DormerKind::Skylight => Err("a skylight has no roof".to_string()),
        DormerKind::Shed => {
            let z = Linear { a: 0.0, b: pitch, c: eave };
            Ok(Shape { facets: vec![(strip(-reach, reach, front), z)], reach, bends: vec![-reach, reach] })
        }
        DormerKind::Gable => {
            let facets = vec![(strip(-reach, 0.0, front), side(-1.0)), (strip(0.0, reach, front), side(1.0))];
            Ok(Shape { facets, reach, bends: vec![-reach, 0.0, reach] })
        }
        DormerKind::Hip => {
            let hip = Linear { a: 0.0, b: pitch, c: eave };
            let below = |ring: Vec<Vec2>, own: Linear, other: Linear| clip(&ring, |p| other.at(p) - own.at(p));
            let (left, right) = (side(-1.0), side(1.0));
            let middle = below(below(strip(-reach, reach, front), hip, left), hip, right);
            let facets =
                vec![(below(strip(-reach, 0.0, front), left, hip), left), (middle, hip), (below(strip(0.0, reach, front), right, hip), right)];
            Ok(Shape { facets, reach, bends: vec![-reach, 0.0, reach] })
        }
        DormerKind::Arched => {
            let far = crate::roof_shape::arch_profile(half, d.rise, d.overhang).map_err(|e| e.to_string())?;
            let back: Vec<[f64; 2]> = far.points.iter().rev().skip(1).map(|p| [d.width - p[0], p[1]]).collect();
            Ok(curve(far.points.into_iter().chain(back).collect()))
        }
        DormerKind::Eyebrow => {
            let wave = |i: usize| {
                let t = i as f64 / STRIPS as f64;
                [d.width * t, d.rise * (1.0 - (std::f64::consts::TAU * t).cos()) / 2.0]
            };
            Ok(curve((0..=STRIPS).map(wave).collect()))
        }
    }
}

/// The dormers over the buildings that stand on `walls` alone, whether they stand or wait for a roof they fit: those
/// within reach of the outline of a building all of whose outside walls are among `walls`.
pub fn on_buildings(model: &ArchModel, walls: &[ArchId]) -> Vec<ArchId> {
    let mut out = Vec::new();
    let mut levels: Vec<u32> = model.dormers.iter().map(|d| d.level).collect();
    levels.sort_unstable();
    levels.dedup();
    for level in levels {
        let whole = crate::roof::outer_footprints(model, level).into_iter().filter(|fp| fp.edges.iter().all(|e| walls.contains(&e.wall)));
        for fp in whole {
            let on = model.dormers.iter().filter(|d| d.level == level && within_reach(model, level, &fp.outer, d.at));
            out.extend(on.map(|d| d.id));
        }
    }
    out
}

/// Whether `at` lies in `outline` or under the overhang of its roof.
fn within_reach(model: &ArchModel, level: u32, outline: &[Vec2], at: Vec2) -> bool {
    let reach = model.roofs.iter().filter(|r| r.level == level).map(|r| r.overhang).fold(0.0, f64::max);
    let ends = outline.iter().zip(outline.iter().cycle().skip(1));
    point_in_polygon(outline, at) || ends.map(|(a, b)| crate::poly::point_segment_dist(at, *a, *b)).any(|d| d <= reach)
}

/// Whether a roof of the dormer's level, or a building one could stand on, is under `d`.
pub fn has_place(model: &ArchModel, d: &Dormer) -> bool {
    let roofed = model.roofs.iter().filter(|r| r.level == d.level).flat_map(|r| &r.planes).any(|p| point_in_polygon(&p.ring, d.at));
    let housed = || crate::roof::outer_footprints(model, d.level).iter().any(|fp| within_reach(model, d.level, &fp.outer, d.at));
    roofed || housed()
}

/// Work out dormer `d` over the roof under it, without looking at other dormers.
pub fn build(model: &ArchModel, d: &Dormer) -> Result<Built, String> {
    d.check()?;
    let (roof, plane, host) = plane_over(model, d.level, d.at).ok_or("there is no roof plane there")?;
    if host.profile.is_some() {
        return Err("a dormer or skylight needs a straight roof plane".to_string());
    }
    if host.part == PlanePart::Deck || !(host.slope > MIN_SLOPE) {
        return Err("the roof there is too flat for a dormer or skylight".to_string());
    }
    let [x0, y0, x1, y1] = host.base_edge;
    let along = Vec2::new(x1 - x0, y1 - y0).normalized();
    let frame = Frame { origin: d.at, along, up: along.perp() };
    let foot = crate::ceiling::underside_z_of(host, d.at).ok_or("the roof plane there has no height")?;
    let lift = host.thickness.max(1e-3) * host.slope.hypot(1.0);
    let main = Linear { a: 0.0, b: host.slope, c: foot };
    let base = Built {
        id: d.id,
        kind: d.kind,
        roof: roof.id,
        plane,
        eave_wall: host.eave_wall,
        frame,
        main,
        lift,
        facets: Vec::new(),
        hole: Vec::new(),
        rest: Vec::new(),
        cheeks: Vec::new(),
        front: None,
        inside: Vec::new(),
        curb: Vec::new(),
        pane: None,
        wall_thickness: d.wall_thickness,
    };
    let built = if d.kind == DormerKind::Skylight { skylight(d, base) } else { standing(d, base)? };
    fits(&host.ring, &built)?;
    Ok(built)
}

/// A framed pane in the slope.
fn skylight(d: &Dormer, base: Built) -> Built {
    let main = base.main;
    let (half, length) = (d.width / 2.0, d.window_height);
    let rect =
        |by: f64| vec![Vec2::new(by - half, by), Vec2::new(half - by, by), Vec2::new(half - by, length - by), Vec2::new(by - half, length - by)];
    let (outer, inner) = (rect(0.0), rect(CURB_WIDTH));
    let top = main.raised(base.lift + CURB);
    let bar = |i: usize| {
        let j = (i + 1) % 4;
        let ring = [outer.get(i), outer.get(j), inner.get(j), inner.get(i)].into_iter().flatten().copied().collect();
        Piece { ring, under: main, top }
    };
    let pane = Piece { ring: inner.clone(), under: main.raised(base.lift + CURB - 0.04), top: main.raised(base.lift + CURB - 0.02) };
    Built { hole: base.frame.ring(&outer), inside: base.frame.ring(&inner), curb: (0..4).map(bar).collect(), pane: Some(pane), ..base }
}

/// A dormer with walls and a roof.
fn standing(d: &Dormer, base: Built) -> Result<Built, String> {
    let main = base.main;
    let (half, wall) = (d.width / 2.0, d.wall_thickness);
    let slab = main.raised(base.lift);
    let waves = d.kind == DormerKind::Eyebrow;
    let eave = if waves { main.c } else { slab.c + d.wall_height };
    if d.kind == DormerKind::Shed && d.pitch / 12.0 > main.b - 0.02 {
        return Err("a shed dormer's roof must be flatter than the roof it stands in".to_string());
    }
    let shape = shape_of(d, eave)?;
    // How far up the slope the underside at `u` meets the height `of`.
    let meets = |u: f64, of: Linear| {
        let z = shape.over(u);
        (z.at(Vec2::new(u, 0.0)) - of.c) / (of.b - z.b)
    };
    let edges = [-shape.reach, shape.reach];
    if !waves && edges.iter().any(|u| meets(*u, slab) < -1e-9) {
        return Err("the dormer's eaves would cut into the roof in front of it: make its walls higher or its overhang smaller".to_string());
    }
    let facets: Vec<(Vec<Vec2>, Linear)> =
        shape.facets.iter().map(|(ring, z)| (clip(ring, |p| z.at(p) - main.at(p)), *z)).filter(|(ring, _)| !ring.is_empty()).collect();
    let endless = facets.iter().any(|(ring, _)| ring.iter().any(|p| p.y > FAR / 2.0));
    // The front slope of a hip ends in its peak before the main roof reaches it.
    let blunt = d.kind == DormerKind::Hip && meets(0.0, slab) < half;
    if facets.is_empty() || endless || blunt {
        return Err("the dormer's roof does not come back to the main roof: make it narrower, lower or flatter".to_string());
    }

    // The hole: between the walls' outer faces up to the join line, and past them where the roofs run
    // into each other.
    let bends = with_ends(&shape.bends, &[-half, half]);
    let low = |u: f64| if waves { meets(u, slab).clamp(-d.overhang, 0.0) } else { meets(u, slab) };
    let mut hole: Vec<Vec2> = Vec::new();
    if waves {
        let kinks = bends.windows(2).flat_map(|w| crossings(w[0], w[1], |u| meets(u, slab), &[-d.overhang, 0.0]));
        let kinks: Vec<f64> = kinks.collect();
        hole.extend(with_ends(&bends, &kinks).into_iter().map(|u| Vec2::new(u, low(u))));
    } else {
        hole.extend(bends.iter().filter(|u| **u <= -half + 1e-9).map(|u| Vec2::new(*u, low(*u))));
        hole.extend([Vec2::new(-half, 0.0), Vec2::new(half, 0.0)]);
        hole.extend(bends.iter().filter(|u| **u >= half - 1e-9).map(|u| Vec2::new(*u, low(*u))));
    }
    hole.extend(bends.iter().rev().map(|u| Vec2::new(*u, meets(*u, main))));

    // Under the eaves the main roof goes on, cut off where the dormer's roof passes through it.
    let mut rest = Vec::new();
    let mut cheeks = Vec::new();
    for (ring, z) in &facets {
        let mut keep = |ring: Vec<Vec2>| {
            let ring = clip(&ring, |p| slab.at(p) - z.at(p));
            if !ring.is_empty() {
                rest.push(Piece { ring, under: main, top: *z });
            }
        };
        if waves {
            keep(clip(ring, |p| -p.y));
            continue;
        }
        for sign in [-1.0, 1.0] {
            keep(clip(ring, |p| sign * p.x - half));
            let band = clip(&clip(ring, |p| half - sign * p.x), |p| sign * p.x - (half - wall));
            let ring = clip(&band, |p| p.y - wall);
            if !ring.is_empty() {
                cheeks.push(Piece { ring, under: main, top: *z });
            }
        }
    }

    // The clear inside ends where the ceilings meet.
    let room: Vec<f64> = if waves {
        let ends = bends.windows(2).flat_map(|w| crossings(w[0], w[1], |u| meets(u, main), &[wall]));
        let ends: Vec<f64> = ends.collect();
        with_ends(&bends, &ends).into_iter().filter(|u| meets(*u, main) >= wall - 1e-9).collect()
    } else {
        with_ends(&bends, &[wall - half, half - wall]).into_iter().filter(|u| u.abs() <= half - wall + 1e-9).collect()
    };
    let (Some(first), Some(last)) = (room.first(), room.last()) else {
        return Err("the dormer is too low to open into the room".to_string());
    };
    let mut inside = vec![Vec2::new(*first, wall), Vec2::new(*last, wall)];
    inside.extend(room.iter().rev().map(|u| Vec2::new(*u, meets(*u, main))));

    let front = front_wall(d, &shape, (main, slab), (*first, *last))?;
    let frame = base.frame;
    Ok(Built { facets, hole: frame.ring(&clean(hole)), rest, cheeks, front: Some(front), inside: frame.ring(&clean(inside)), ..base })
}

/// `bends` with the values of `more` between its ends put in, in order and without repeats.
fn with_ends(bends: &[f64], more: &[f64]) -> Vec<f64> {
    let (lo, hi) = (bends.first().copied().unwrap_or(0.0), bends.last().copied().unwrap_or(0.0));
    let mut out: Vec<f64> = bends.iter().chain(more).copied().filter(|u| (lo..=hi).contains(u)).collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    out
}

/// Where `f`, linear from `a` to `b`, takes one of `values` between them.
fn crossings(a: f64, b: f64, f: impl Fn(f64) -> f64, values: &[f64]) -> Vec<f64> {
    let (p, q) = (f(a), f(b));
    values.iter().filter(|v| (p < **v) != (q < **v) && (q - p).abs() > 1e-12).map(|v| a + (b - a) * (v - p) / (q - p)).collect()
}

/// The front wall between the main roof's underside and the dormer's.
fn front_wall(d: &Dormer, shape: &Shape, (main, slab): (Linear, Linear), clear: (f64, f64)) -> Result<Front, String> {
    let (half, wall) = (d.width / 2.0, d.wall_thickness);
    // The lowest facet over a point is the roof there, except that a wave has one facet over each.
    let roof = |p: Vec2| {
        let on = shape.facets.iter().filter(|(r, _)| {
            let (lo, hi) = span(r, |q| q.x);
            p.x >= lo - 1e-9 && p.x <= hi + 1e-9
        });
        on.map(|(_, z)| z.at(p)).fold(f64::INFINITY, f64::min)
    };
    let z = |v: f64| main.at(Vec2::new(0.0, v));
    let mut tops: Vec<f64> = with_ends(&shape.bends, &[-half, half]).into_iter().filter(|u| u.abs() <= half + 1e-9).collect();
    let mut outer = vec![Vec2::new(-half, z(0.0)), Vec2::new(half, z(0.0))];
    // An eyebrow's roof has met the main one before the inner face near its two ends.
    let waves = d.kind == DormerKind::Eyebrow;
    let (left, right) = if waves { clear } else { (-half, half) };
    let mut inner = vec![Vec2::new(left, z(wall)), Vec2::new(right, z(wall))];
    tops.reverse();
    for u in tops {
        outer.push(Vec2::new(u, roof(Vec2::new(u, 0.0))));
        let v = u.clamp(left, right);
        inner.push(Vec2::new(v, roof(Vec2::new(v, wall))));
        // Behind a front slope the inner face has the hip's corner of its own.
        if d.kind == DormerKind::Hip && u.abs() > half - 1e-9 {
            let v = u.signum() * (half - wall);
            outer.push(Vec2::new(u, roof(Vec2::new(u, 0.0))));
            inner.push(Vec2::new(v, roof(Vec2::new(v, wall))));
        }
    }
    if d.kind == DormerKind::Hip {
        // The left corner comes after its neighbour, not before.
        let n = inner.len();
        inner.swap(n - 1, n - 2);
    }
    let window = window_of(d, slab, z(wall), &|u| roof(Vec2::new(u, 0.0)).min(roof(Vec2::new(u, wall))))?;
    Ok(Front { outer, inner, window })
}

/// The window's opening in the middle of the front wall, as high up as it goes.
fn window_of(d: &Dormer, slab: Linear, inside: f64, top: &dyn Fn(f64) -> f64) -> Result<Option<[f64; 4]>, String> {
    let (w, h) = (d.window_width / 2.0, d.window_height);
    if w <= 0.0 || h <= 0.0 {
        return Ok(None);
    }
    let across = (0..=16).map(|i| top(w * (f64::from(i) / 8.0 - 1.0)));
    let head = across.fold(f64::INFINITY, f64::min) - WINDOW_MARGIN;
    let least = slab.c.max(inside) + WINDOW_MARGIN;
    if w + WINDOW_MARGIN > d.width / 2.0 || head - h < least - 1e-9 {
        return Err("the window does not fit in the dormer's front wall: make it smaller or the wall higher".to_string());
    }
    // Under a gable there is room above the eaves: keep the head level with them.
    let eaves = slab.c + d.wall_height - WINDOW_MARGIN;
    let head = if d.kind == DormerKind::Eyebrow { head } else { head.min(eaves).max(least + h) };
    Ok(Some([-w, head - h, w, head]))
}

/// The area left of `a` after `op` with `b`.
fn area_of(a: &[Vec2], b: &[Vec2], op: BoolOp) -> f64 {
    let line = |r: &[Vec2]| [cadcraft_geom::Polyline::from_points(r, true)];
    let Ok(out) = boolean_regions(&line(a), &line(b), op) else { return f64::INFINITY };
    let area = |p: &cadcraft_geom::Polyline| crate::poly::ring_area(&p.vertices.iter().map(|v| v.p).collect::<Vec<_>>()).abs();
    out.iter().map(area).sum()
}

/// Every dormer and skylight of `model`, in order. One that cannot stand where it is, or runs into one
/// before it, has the reason instead; it stays in the drawing and comes back when the roof allows it.
pub fn resolve(model: &ArchModel) -> Vec<(ArchId, Result<Built, String>)> {
    let mut out: Vec<(ArchId, Result<Built, String>)> = Vec::with_capacity(model.dormers.len());
    for d in &model.dormers {
        let built = build(model, d).and_then(|b| {
            let others = out.iter().filter_map(|(id, o)| Some((id, o.as_ref().ok()?))).filter(|(_, o)| (o.roof, o.plane) == (b.roof, b.plane));
            match others.into_iter().find(|(_, o)| area_of(&b.hole, &o.hole, BoolOp::Intersect) > 1e-6) {
                Some((id, _)) => Err(format!("it runs into {}", dormer_label(*id))),
                None => Ok(b),
            }
        });
        out.push((d.id, built));
    }
    out
}

/// The dormers that stand, for a caller that needs no reasons.
pub fn standing_in(model: &ArchModel) -> Vec<Built> {
    if model.dormers.is_empty() {
        return Vec::new();
    }
    resolve(model).into_iter().filter_map(|(_, b)| b.ok()).collect()
}

impl Built {
    /// A piece of this dormer's roof as a roof plane: its underside is `z` over `ring`, and it is as high
    /// in the vertical as the main roof.
    fn plane(&self, ring: &[Vec2], z: Linear) -> RoofPlane {
        let world = self.frame.ring(ring);
        let slope = z.a.hypot(z.b);
        let up = if slope > 1e-12 { self.frame.along * (z.a / slope) + self.frame.up * (z.b / slope) } else { self.frame.up };
        let dir = Vec2::new(up.y, -up.x);
        let height = |p: Vec2| z.at(self.frame.local(p));
        let low = world.iter().copied().min_by(|p, q| p.dot(up).total_cmp(&q.dot(up))).unwrap_or(self.frame.origin);
        let (lo, hi) = span(&world, |p| (*p - low).dot(dir));
        let (a, b) = (low + dir * lo, low + dir * hi.max(lo + 1e-3));
        RoofPlane {
            projected_area: crate::poly::ring_area(&world).abs(),
            ring: world,
            slope,
            base_edge: [a.x, a.y, b.x, b.y],
            eave_z: height(low),
            thickness: self.lift / slope.hypot(1.0),
            part: PlanePart::Strip,
            ..RoofPlane::default()
        }
    }

    /// The dormer's roof as straight roof planes.
    pub fn planes(&self) -> Vec<RoofPlane> {
        self.facets.iter().map(|(ring, z)| self.plane(ring, *z)).collect()
    }

    /// What a ceiling under the main roof follows inside the dormer.
    pub fn ceiling_planes(&self) -> Vec<RoofPlane> {
        if let Some(p) = &self.pane {
            return vec![self.plane(&p.ring, p.under)];
        }
        let inside: Vec<Vec2> = self.inside.iter().map(|p| self.frame.local(*p)).collect();
        let (left, right) = span(&inside, |p| p.x);
        let front = span(&inside, |p| p.y).0;
        let cut = |ring: &[Vec2]| clip(&clip(&clip(ring, |p| p.x - left), |p| right - p.x), |p| p.y - front);
        let rings = self.facets.iter().map(|(ring, z)| (cut(ring), *z)).filter(|(r, _)| !r.is_empty());
        rings.map(|(ring, z)| self.plane(&ring, z)).collect()
    }

    /// The room under its roof, how high that is at least, and the outline of its front wall; `None` for a skylight.
    pub fn room(&self) -> Option<(&[Vec2], f64, Vec<Vec2>)> {
        self.front.as_ref()?;
        let planes = self.ceiling_planes();
        let low = planes.iter().flat_map(|p| p.ring.iter().filter_map(|q| crate::ceiling::underside_z_of(p, *q))).fold(f64::INFINITY, f64::min);
        let inside: Vec<Vec2> = self.inside.iter().map(|p| self.frame.local(*p)).collect();
        let ((left, right), front) = (span(&inside, |p| p.x), span(&inside, |p| p.y).0);
        let out = front - self.wall_thickness;
        let wall = [(left, out), (right, out), (right, front), (left, front)].map(|(u, v)| Vec2::new(u, v));
        low.is_finite().then(|| (self.inside.as_slice(), low, self.frame.ring(&wall)))
    }

    /// The lines the dormer draws in plan: its eaves and rakes, its ridge and hips, and the valleys where
    /// its roof meets the main one. A skylight draws its frame.
    pub fn lines(&self) -> Vec<RoofEdge> {
        let edges = |r: &[Vec2]| r.iter().copied().zip(r.iter().copied().cycle().skip(1)).collect::<Vec<_>>();
        if self.kind == DormerKind::Skylight {
            let rings = [&self.hole, &self.inside];
            let line = |(a, b)| RoofEdge { kind: RoofEdgeKind::Eave, a, b, ..Default::default() };
            return rings.iter().flat_map(|r| edges(r)).map(line).collect();
        }
        let planes = self.planes();
        let mut out = Vec::new();
        for (i, p) in planes.iter().enumerate() {
            for q in planes.iter().skip(i + 1) {
                // The strips of a curve meet in no line.
                if !self.kind.is_curved() {
                    out.extend(shared(&p.ring, &q.ring).filter_map(|(a, b)| edge_between(p, q, a, b)));
                }
            }
            let open = |(a, b): &(Vec2, Vec2)| {
                let others = planes.iter().enumerate().filter(|(j, _)| *j != i);
                !others.into_iter().any(|(_, o)| shared(&[*a, *b], &o.ring).next().is_some())
            };
            for (a, b) in edges(&p.ring).into_iter().filter(open) {
                let z = |v: Vec2| crate::ceiling::underside_z_of(p, v).unwrap_or(p.eave_z);
                let main = |v: Vec2| self.main_at(v);
                let joins = (z(a) - main(a)).abs() < 1e-6 && (z(b) - main(b)).abs() < 1e-6;
                let kind = if joins { RoofEdgeKind::Valley } else { RoofEdgeKind::Eave };
                out.push(RoofEdge { kind, a, b, za: z(a), zb: z(b), ..Default::default() });
            }
        }
        out
    }

    /// The main roof's underside over `p` (world).
    pub fn main_at(&self, p: Vec2) -> f64 {
        self.main.at(self.frame.local(p))
    }
}

/// Whether the hole lies on the plane `ring`; if not, where it runs off it and how far.
fn fits(ring: &[Vec2], b: &Built) -> Result<(), String> {
    if area_of(&b.hole, ring, BoolOp::Subtract) <= 1e-6 {
        return Ok(());
    }
    let ring: Vec<Vec2> = ring.iter().map(|p| b.frame.local(*p)).collect();
    // Where the line through `p` along one of the plan frame's axes lies on the plane.
    let across = |p: Vec2, up: bool| {
        let (at, on): (fn(Vec2) -> f64, fn(Vec2) -> f64) = if up { (|p| p.x, |p| p.y) } else { (|p| p.y, |p| p.x) };
        let edges = ring.iter().zip(ring.iter().cycle().skip(1)).filter(|(a, b)| (at(**a) > at(p)) != (at(**b) > at(p)));
        let hits = edges.map(|(a, b)| on(a.lerp(*b, (at(p) - at(*a)) / (at(*b) - at(*a)))));
        let (lo, hi) = hits.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        (lo <= hi).then(|| (lo - on(p), on(p) - hi))
    };
    let mut worst = (1e-3, "off the slope");
    for p in b.hole.iter().map(|p| b.frame.local(*p)) {
        let off = match across(p, true) {
            Some((below, above)) => [(below, "past the eave"), (above, "past the top of the slope")],
            None => {
                across(p, false).map_or([(0.0, ""); 2], |(left, right)| [(left, "past the side of the slope"), (right, "past the side of the slope")])
            }
        };
        worst = off.into_iter().fold(worst, |w, o| if o.0 > w.0 { o } else { w });
    }
    let (by, whence) = worst;
    Err(format!("it does not fit on the roof plane there: it runs {:.2} m {whence}", (by * 100.0).ceil() / 100.0))
}
