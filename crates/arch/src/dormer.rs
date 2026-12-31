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

/// A dormer's end wall: the same outline at its outer and at its inner face, point for point,
/// as `(u, height)`, standing at `outer_v` and `inner_v` up the slope from the front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Front {
    pub outer: Vec<Vec2>,
    pub inner: Vec<Vec2>,
    /// The window's opening `[left, sill, right, head]`, if it has one.
    pub window: Option<[f64; 4]>,
    /// The `v` of the outer and inner faces.
    pub outer_v: f64,
    pub inner_v: f64,
}

/// One straight stretch of the main roof under the dormer, in frame coordinates: the
/// underside `under` over `lo <= v <= hi`, open-ended at the profile's ends. A straight
/// plane is one piece over all `v`; a gambrel or mansard plane is one piece per stretch
/// of its profile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MainPiece {
    pub lo: f64,
    pub hi: f64,
    pub under: Linear,
    /// Vertical height of the main roof's slab over this stretch.
    pub lift: f64,
}

impl MainPiece {
    /// The underside of this stretch at `p`.
    pub fn at(&self, p: Vec2) -> f64 {
        self.under.at(p)
    }

    /// The top of the main roof's slab over this stretch.
    pub fn slab(&self) -> Linear {
        self.under.raised(self.lift)
    }
}

/// One slope of a dormer's roof, from its eave to its ridge. All slopes of a dormer are as high as each other, measured
/// upright ([`Built::lift`]), so that on a straight roof their undersides and their tops meet the main roof in one line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facet {
    /// Its outline in the dormer's frame. At the back it ends where its underside meets that of the main roof, or its top
    /// that of the main roof, whichever comes first.
    pub ring: Vec<Vec2>,
    /// The plane of its underside.
    pub under: Linear,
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
    /// The main roof's underside, one straight piece per stretch of its profile.
    pub main: Vec<MainPiece>,
    /// Vertical height of the dormer's roof slab, from the main piece under its front.
    pub lift: f64,
    /// The dormer's roof, one facet for each slope of its own.
    pub facets: Vec<Facet>,
    /// What closes the roof behind the facets where the main roof falls away over the join: thin at the back, where its top
    /// meets that of the main roof.
    pub tips: Vec<Piece>,
    /// The hole in the main roof, in plan (world).
    pub hole: Vec<Vec2>,
    /// What stays of the main roof inside the hole: under the dormer's eaves where its roof dips into the
    /// main one.
    pub rest: Vec<Piece>,
    pub cheeks: Vec<Piece>,
    pub front: Option<Front>,
    /// The back wall of a dormer on a flat roof, where the main roof gives it none.
    pub back: Option<Front>,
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

/// The main roof under `d.at` as straight pieces in `frame` coordinates. A straight
/// plane is one piece over all `v`; a plane with a profile is one piece per stretch
/// of its profile, the first and last stretches running on in the same direction.
/// The run of a profile is measured from the eave line, which is the plane's
/// `eave_offset` inside its base edge, so a piece's `v` is the profile's distance
/// less the distance of the frame's origin from the eave line.
fn main_pieces(host: &RoofPlane, frame: &Frame) -> Result<Vec<MainPiece>, String> {
    let thickness = host.thickness.max(1e-3);
    let Some(profile) = &host.profile else {
        let foot = crate::ceiling::underside_z_of(host, frame.origin).ok_or("the roof plane there has no height")?;
        return Ok(vec![MainPiece {
            lo: f64::NEG_INFINITY,
            hi: f64::INFINITY,
            under: Linear { a: 0.0, b: host.slope, c: foot },
            lift: thickness * host.slope.hypot(1.0),
        }]);
    };
    if !profile.is_valid() || !host.eave_z.is_finite() {
        return Err("the roof plane there has no height".to_string());
    }
    let Some(d0) = host.distance(frame.origin).map(|d| d - host.eave_offset()) else {
        return Err("the roof plane there has no height".to_string());
    };
    // A curved profile has many points close together: drop stretches shorter
    // than a millimetre, or the hole and the facets get slivers between them.
    let mut points: Vec<[f64; 2]> = Vec::with_capacity(profile.points.len());
    for p in &profile.points {
        if points.last().is_none_or(|q| p[0] - q[0] >= 0.001) {
            points.push(*p);
        }
    }
    if points.len() < 2 {
        return Err("the roof plane there has no height".to_string());
    }
    let mut pieces = Vec::with_capacity(points.len().saturating_sub(1));
    for w in points.windows(2) {
        let (x0, h0) = (w[0][0], w[0][1]);
        let slope = (w[1][1] - h0) / (w[1][0] - x0);
        pieces.push(MainPiece {
            lo: if pieces.is_empty() { f64::NEG_INFINITY } else { x0 - d0 },
            hi: w[1][0] - d0,
            under: Linear { a: 0.0, b: slope, c: host.eave_z + h0 - slope * (x0 - d0) },
            lift: thickness * slope.hypot(1.0),
        });
    }
    if let Some(last) = pieces.last_mut() {
        last.hi = f64::INFINITY;
    }
    if pieces.is_empty() {
        return Err("the roof plane there has no height".to_string());
    }
    Ok(pieces)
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

/// Where the plane `plane` meets the surface `segs` over `u`: the `v` of the join line, from the first stretch that holds
/// it. `None` where they do not meet.
fn meets_plane(plane: Linear, segs: &[(f64, f64, Linear)], u: f64, floor: f64) -> Option<f64> {
    for (lo, hi, of) in segs {
        if *hi < floor - 1e-9 {
            continue;
        }
        let den = of.b - plane.b;
        if den.abs() < 1e-12 {
            continue;
        }
        let v = (plane.at(Vec2::new(u, 0.0)) - of.c) / den;
        if v >= (*lo).max(floor) - 1e-9 && v <= *hi + 1e-9 {
            return Some(v);
        }
    }
    None
}

/// The `u` where the join of `plane` crosses a bend of the main roof, between `u_lo` and `u_hi`:
/// the join is straight in `u` between two of these, and bends there. The bend is the underside's
/// own when `slab` is false, and the top's — a little before it when the next stretch is flatter.
fn kinks_for(plane: Linear, pieces: &[MainPiece], slab: bool, u_lo: f64, u_hi: f64) -> Vec<f64> {
    if plane.a.abs() < 1e-12 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for pair in pieces.windows(2) {
        let vb = if slab && (pair[0].under.b - pair[1].under.b).abs() > 1e-12 {
            pair[0].hi - (pair[0].lift - pair[1].lift) / (pair[0].under.b - pair[1].under.b)
        } else {
            pair[0].hi
        };
        if !vb.is_finite() {
            continue;
        }
        let of = if slab { pair[0].slab() } else { pair[0].under };
        let u = (of.c + of.b * vb - plane.b * vb - plane.c) / plane.a;
        if u >= u_lo - 1e-9 && u <= u_hi + 1e-9 {
            out.push(u);
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    out
}

/// Two join lines nearer than this are one (m).
const SAME_LINE: f64 = 1e-7;

/// Where a slope ends whose underside meets the main roof at `under` and whose top meets it at `top`; the first where the
/// two are one line.
fn first_of(under: f64, top: f64) -> f64 {
    if top < under - SAME_LINE { top } else { under }
}

/// The triangle over the points `at`, each with its height on the underside, under the plane `top`.
fn tip(at: [(Vec2, f64); 3], top: Linear) -> Option<Piece> {
    let [(p, h), (q, i), (r, j)] = at;
    let (e, f) = (q - p, r - p);
    let twice = e.cross(f);
    if twice.abs() < 1e-9 {
        return None;
    }
    let (a, b) = (((i - h) * f.y - (j - h) * e.y) / twice, ((j - h) * e.x - (i - h) * f.x) / twice);
    Some(Piece { ring: crate::poly::ensure_ccw(&[p, q, r]), under: Linear { a, b, c: h - a * p.x - b * p.y }, top })
}

/// Whether `plane` stands above the surface `segs` all round `ring`.
fn stands_clear(ring: &[Vec2], plane: Linear, segs: &[(f64, f64, Linear)]) -> bool {
    // One that runs to `FAR` ends on the roof; a hip's front slope may end in its peak before.
    let surface = |p: Vec2| {
        segs.iter()
            .find(|(lo, hi, _)| *lo - 1e-9 <= p.y && p.y <= *hi + 1e-9)
            .map_or_else(|| if p.y < segs[0].0 { segs[0].2.at(p) } else { segs[segs.len() - 1].2.at(p) }, |(_, _, of)| of.at(p))
    };
    let along = |a: &Vec2, c: &Vec2| [0.25, 0.5, 0.75].into_iter().all(|t| plane.at(a.lerp(*c, t)) >= surface(a.lerp(*c, t)) - 1e-9);
    ring.iter().all(|p| p.y < FAR / 2.0) && ring.iter().zip(ring.iter().cycle().skip(1)).all(|(a, c)| along(a, c))
}

/// `ring` as far back as the line `back`, which is straight between two of `kinks`. `None` when nothing is left, or two
/// pieces are.
fn cut_back(ring: &[Vec2], back: impl Fn(f64) -> f64, kinks: &[f64]) -> Option<Vec<Vec2>> {
    if ring.len() < 3 {
        return None;
    }
    // Start at the vertex most inside the join, so the kept edges run one way round the ring.
    let d = |p: Vec2| p.y - back(p.x);
    let start = ring.iter().enumerate().min_by(|(_, a), (_, b)| d(**a).total_cmp(&d(**b))).map_or(0, |(i, _)| i);
    let given = ring;
    let ring: Vec<Vec2> = ring.iter().copied().cycle().skip(start).take(ring.len()).collect();
    // Split every edge at the kinks it crosses, so the join is straight in `u` on each piece.
    let mut pieces: Vec<Option<(Vec2, Vec2)>> = Vec::new();
    for (a, b) in ring.iter().copied().zip(ring.iter().copied().cycle().skip(1)) {
        if d(a) < -1e-9 && d(b) < -1e-9 {
            // Wholly inside the join: the edge stays whole, kink or no kink.
            pieces.push(Some((a, b)));
            continue;
        }
        let mut cuts: Vec<f64> = kinks
            .iter()
            .filter_map(|k| {
                if (b.x - a.x).abs() < 1e-12 {
                    None
                } else {
                    let t = (k - a.x) / (b.x - a.x);
                    (t > 1e-9 && t < 1.0 - 1e-9).then_some(t)
                }
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
        let mut from = a;
        for t in cuts.into_iter().chain([1.0]) {
            // The corner itself: from a point as far off as `FAR` the way to it loses digits.
            let to = if t < 1.0 { a.lerp(b, t) } else { b };
            let (da, db) = (d(from), d(to));
            pieces.push(if da <= 1e-9 && db <= 1e-9 {
                Some((from, to))
            } else if da > 1e-9 && db > 1e-9 {
                None
            } else {
                // The join crosses this piece once.
                let at = from.lerp(to, da / (da - db));
                Some(if da <= 1e-9 { (from, at) } else { (at, to) })
            });
            from = to;
        }
    }
    if pieces.iter().all(|p| p.is_none()) {
        return None;
    }
    if pieces.iter().all(|p| p.is_some()) {
        // The whole ring stands above the surface: nothing to cut.
        return Some(ring);
    }
    // The kept pieces run one way round the ring, from the join line back to it:
    // start at the first kept piece after a dropped one.
    let start = pieces
        .iter()
        .position(|p| p.is_none())
        .map_or(0, |first| (0..pieces.len()).map(|k| (first + 1 + k) % pieces.len()).find(|&i| pieces[i].is_some()).unwrap_or(first));
    let kept_count = pieces.iter().filter(|p| p.is_some()).count();
    let mut chain: Vec<Vec2> = Vec::new();
    let mut taken = 0;
    for k in 0..pieces.len() {
        let Some((a, b)) = pieces[(start + k) % pieces.len()] else { break };
        if chain.last().is_some_and(|last| (*last - a).len() > 1e-9) {
            return None;
        }
        if chain.is_empty() {
            chain.push(a);
        }
        chain.push(b);
        taken += 1;
    }
    if taken != kept_count {
        return None;
    }
    // The join line from the chain's end back to its start, at its kinks between them.
    let (first, last) = (*chain.first()?, *chain.last()?);
    let (lo, hi) = (first.x.min(last.x), first.x.max(last.x));
    let mut line: Vec<Vec2> = kinks.iter().copied().filter(|k| *k > lo + 1e-9 && *k < hi - 1e-9).map(|k| Vec2::new(k, back(k))).collect();
    if last.x > first.x {
        line.reverse();
    }
    chain.extend(line);
    // It begins where the given ring does.
    let first = given.iter().find_map(|g| chain.iter().position(|p| p.dist(*g) < 1e-9)).unwrap_or(0);
    chain.rotate_left(first);
    Some(chain)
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
    if host.profile.is_some() && d.kind == DormerKind::Skylight {
        return Err("a skylight needs a straight roof plane".to_string());
    }
    let [x0, y0, x1, y1] = host.base_edge;
    let along = Vec2::new(x1 - x0, y1 - y0).normalized();
    let frame = Frame { origin: d.at, along, up: along.perp() };
    let main = main_pieces(host, &frame)?;
    if host.part == PlanePart::Deck {
        if d.kind == DormerKind::Skylight {
            return Err("the roof there is too flat for a skylight".to_string());
        }
        if d.kind == DormerKind::Eyebrow {
            return Err("an eyebrow needs a slope to run back into".to_string());
        }
        let lift = main.first().map_or(0.0, |p| p.lift);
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
            tips: Vec::new(),
            hole: Vec::new(),
            rest: Vec::new(),
            cheeks: Vec::new(),
            front: None,
            back: None,
            inside: Vec::new(),
            curb: Vec::new(),
            pane: None,
            wall_thickness: d.wall_thickness,
        };
        return flat_dormer(d, base, &host.ring);
    }
    if main.iter().all(|p| !(p.under.b > MIN_SLOPE)) {
        return Err("the roof there is too flat for a dormer or skylight".to_string());
    }
    let lift = main.iter().find(|p| p.lo <= 0.0 && 0.0 <= p.hi).map_or(main[0].lift, |p| p.lift);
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
        tips: Vec::new(),
        hole: Vec::new(),
        rest: Vec::new(),
        cheeks: Vec::new(),
        front: None,
        back: None,
        inside: Vec::new(),
        curb: Vec::new(),
        pane: None,
        wall_thickness: d.wall_thickness,
    };
    let built = if d.kind == DormerKind::Skylight { skylight(d, base) } else { standing(d, base)? };
    fits(&host.ring, &built)?;
    Ok(built)
}

/// A framed pane in the slope. A skylight stands only on a straight plane, so the
/// main roof is one piece here.
fn skylight(d: &Dormer, base: Built) -> Built {
    let main = base.main.first().map_or_default(|p| p.under);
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

/// A dormer with walls and a roof. The main roof is met piece by piece: each facet,
/// remnant and cheek is cut to the one piece of the main roof over its `v`, and the
/// hole and the inside follow the piece whose stretch the join line falls in. One
/// piece is today's straight roof, unchanged.
fn standing(d: &Dormer, base: Built) -> Result<Built, String> {
    let pieces = base.main.clone();
    let (half, wall) = (d.width / 2.0, d.wall_thickness);
    let piece_at = |v: f64| -> &MainPiece {
        pieces.iter().find(|p| p.lo <= v && v <= p.hi).unwrap_or_else(|| if v < pieces[0].lo { &pieces[0] } else { &pieces[pieces.len() - 1] })
    };
    let main_z = |v: f64| piece_at(v).under.at(Vec2::new(0.0, v));
    let slab_z = |v: f64| piece_at(v).slab().at(Vec2::new(0.0, v));
    let waves = d.kind == DormerKind::Eyebrow;
    let eave = if waves { main_z(0.0) } else { slab_z(0.0) + d.wall_height };
    if d.kind == DormerKind::Shed && d.pitch / 12.0 > piece_at(0.0).under.b - 0.02 {
        return Err("a shed dormer's roof must be flatter than the roof it stands in".to_string());
    }
    let shape = shape_of(d, eave)?;
    // The top of the main roof as stretches of its own: a top stretch runs the
    // slope of its underside, raised by that stretch's lift, and bends where
    // the two raised stretches meet — a little before the underside's bend
    // when the next stretch is flatter. A piece's `slab` (its underside raised
    // by its lift) is the same line, but only over the part of the piece
    // before that bend; searching it whole finds crossings in the wrong
    // stretch on a steep curve.
    // Where the raised stretches meet: on two stretches of one slope the raised
    // lines are parallel, so there is no meeting and the bend stays at the
    // underside's own bend.
    let bend = |a: &MainPiece, b: &MainPiece| -> f64 {
        if (a.under.b - b.under.b).abs() < 1e-12 { a.hi } else { a.hi - (a.lift - b.lift) / (a.under.b - b.under.b) }
    };
    let tops: Vec<(f64, f64, Linear)> = pieces
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let lo = if i == 0 { f64::NEG_INFINITY } else { bend(&pieces[i - 1], p) };
            let hi = if i + 1 == pieces.len() { f64::INFINITY } else { bend(p, &pieces[i + 1]) };
            (lo, hi, p.slab())
        })
        .collect();
    // How far up the slope the underside at `u` meets the main roof (or its slab, when
    // `slab`): the piece whose stretch the join falls in gives the `v`.
    let unders: Vec<(f64, f64, Linear)> = pieces.iter().map(|p| (p.lo, p.hi, p.under)).collect();
    let meets = |u: f64, slab: bool| -> f64 {
        let z = shape.over(u);
        let segs: &[(f64, f64, Linear)] = if slab { &tops } else { &unders };
        for (lo, hi, of) in segs {
            if *hi < -d.overhang - 1e-9 {
                continue;
            }
            let den = of.b - z.b;
            if den.abs() < 1e-12 {
                continue;
            }
            let v = (z.at(Vec2::new(u, 0.0)) - of.c) / den;
            if v >= (*lo).max(-d.overhang) - 1e-9 && v <= *hi + 1e-9 {
                return v;
            }
        }
        let of = if slab { tops[0].2 } else { pieces[0].under };
        (z.at(Vec2::new(u, 0.0)) - of.c) / (of.b - z.b)
    };
    // The `u` where the join line crosses a bend of the main roof, between two bends
    // of the dormer's roof: there the join stops being straight in `u`.
    let kinks = |slab: bool| -> Vec<f64> {
        let mut out = Vec::new();
        for w in shape.bends.windows(2) {
            let facet = shape.over((w[0] + w[1]) / 2.0);
            if facet.a.abs() < 1e-12 {
                continue;
            }
            for pair in pieces.windows(2) {
                // The join bends where it crosses the surface it meets: the
                // underside's bend, or the top's, a little before it.
                let vb = if slab && (pair[0].under.b - pair[1].under.b).abs() > 1e-12 {
                    pair[0].hi - (pair[0].lift - pair[1].lift) / (pair[0].under.b - pair[1].under.b)
                } else {
                    pair[0].hi
                };
                if !vb.is_finite() {
                    continue;
                }
                let of = if slab { pair[0].slab() } else { pair[0].under };
                let u = (of.c + of.b * vb - facet.b * vb - facet.c) / facet.a;
                if u >= w[0] - 1e-9 && u <= w[1] + 1e-9 {
                    out.push(u);
                }
            }
        }
        out
    };
    let edges = [-shape.reach, shape.reach];
    if !waves && edges.iter().any(|u| meets(*u, true) < -1e-9) {
        return Err("the dormer's eaves would cut into the roof in front of it: make its walls higher or its overhang smaller".to_string());
    }
    // Each slope ends on the first of two lines: its underside on that of the main roof, its top on that. They are one line
    // on a straight roof; over a bend the main roof is thicker or thinner, measured upright, than under the dormer's front.
    let far = || "the dormer's roof does not come back to the main roof: make it narrower, lower or flatter".to_string();
    let (mut facets, mut tips): (Vec<Facet>, Vec<Piece>) = Default::default();
    let mut join_kinks: Vec<f64> = Vec::new();
    for (ring, z) in &shape.facets {
        let top = z.raised(base.lift);
        let (u_lo, u_hi) = span(ring, |p| p.x);
        let lines = [(*z, &unders, false), (top, &tops, true)].map(|(plane, segs, slab)| {
            let own = kinks_for(plane, &pieces, slab, u_lo, u_hi);
            (plane, segs, own, stands_clear(ring, plane, segs))
        });
        let back = |k: usize, u: f64| {
            let (plane, segs, _, clear) = &lines[k];
            meets_plane(*plane, segs, u, -d.overhang).filter(|_| !clear).unwrap_or(f64::INFINITY)
        };
        let own = [&[u_lo, u_hi][..], &lines[0].2, &lines[1].2].concat();
        let mut bent = with_ends(&[u_lo, u_hi], &own);
        if !lines[0].3 && !lines[1].3 {
            let apart = |u: f64| back(0, u) - back(1, u);
            let cross =
                |w: &[f64]| if apart(w[0]).abs().max(apart(w[1]).abs()) < SAME_LINE { Vec::new() } else { crossings(w[0], w[1], apart, &[0.0]) };
            let crossed: Vec<f64> = bent.windows(2).flat_map(cross).filter(|u| u.is_finite()).collect();
            bent = with_ends(&bent, &crossed);
        }
        let first = |u: f64| first_of(back(0, u), back(1, u));
        let ring = match &pieces[..] {
            _ if lines[0].3 && lines[1].3 => ring.clone(),
            // Over one straight slope the two lines are one.
            [one] => Some(clip(ring, |p| z.at(p) - one.under.at(p))).filter(|r| !r.is_empty()).ok_or_else(far)?,
            _ => cut_back(ring, first, &bent).ok_or_else(far)?,
        };
        if ring.iter().any(|p| p.y > FAR / 2.0) {
            return Err(far());
        }
        if !lines[0].3 && !lines[1].3 {
            join_kinks.extend(&bent);
            for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                // Where the tops never meet, the end stays upright.
                let on = |p: &Vec2| (p.y - back(0, p.x)).abs() < 1e-7 && back(1, p.x) > p.y - 1e-7 && back(1, p.x) < FAR / 2.0;
                if (p.x - q.x).abs() > 1e-9 && on(p) && on(q) && on(&p.lerp(*q, 0.5)) {
                    let [r, s] = [q, p].map(|c| Vec2::new(c.x, back(1, c.x).max(c.y)));
                    let low = |c: Vec2| (c, z.at(c));
                    let high = |c: Vec2| (c, top.at(c));
                    tips.extend([[low(*p), low(*q), high(r)], [low(*p), high(r), high(s)]].into_iter().filter_map(|t| tip(t, top)));
                }
            }
        }
        facets.push(Facet { ring, under: *z });
    }
    let join_kinks = with_ends(&shape.bends, &join_kinks);
    // Where the hole ends: at the first of the two lines.
    let back = |u: f64| {
        let top = meets_plane(shape.over(u).raised(base.lift), &tops, u, -d.overhang);
        first_of(meets(u, false), top.unwrap_or(f64::INFINITY))
    };
    // The front slope of a hip ends in its peak before the main roof reaches it.
    let blunt = d.kind == DormerKind::Hip && meets(0.0, true) < half;
    if facets.is_empty() || blunt {
        return Err(far());
    }

    // The hole: between the walls' outer faces up to the join line, and past them where the roofs run
    // into each other.
    let bends = with_ends(&shape.bends, &[-half, half]);
    let low = |u: f64| if waves { meets(u, true).clamp(-d.overhang, 0.0) } else { meets(u, true) };
    let mut hole: Vec<Vec2> = Vec::new();
    if waves {
        let bent = with_ends(&bends, &kinks(true));
        let kinks = bent.windows(2).flat_map(|w| crossings(w[0], w[1], |u| meets(u, true), &[-d.overhang, 0.0]));
        let kinks: Vec<f64> = kinks.collect();
        hole.extend(with_ends(&bent, &kinks).into_iter().map(|u| Vec2::new(u, low(u))));
    } else {
        let front_us = with_ends(&bends, &kinks(true));
        hole.extend(front_us.iter().filter(|u| **u <= -half + 1e-9).map(|u| Vec2::new(*u, low(*u))));
        hole.extend([Vec2::new(-half, 0.0), Vec2::new(half, 0.0)]);
        hole.extend(front_us.iter().filter(|u| **u >= half - 1e-9).map(|u| Vec2::new(*u, low(*u))));
    }
    let back_us = with_ends(&bends, &join_kinks);
    hole.extend(back_us.iter().rev().map(|u| Vec2::new(*u, back(*u))));

    // Under the eaves the main roof goes on, cut off where the dormer's roof passes through it.
    // Each piece of the main roof takes its part of a facet, cut off at that piece's top.
    let mut rest = Vec::new();
    let mut cheeks = Vec::new();
    for facet in &facets {
        for piece in &pieces {
            let mut r = facet.ring.clone();
            if piece.lo.is_finite() {
                r = clip(&r, |p| p.y - piece.lo);
            }
            if piece.hi.is_finite() {
                r = clip(&r, |p| piece.hi - p.y);
            }
            if r.is_empty() {
                continue;
            }
            let slab = piece.slab();
            let mut keep = |ring: Vec<Vec2>| {
                let ring = clip(&ring, |p| slab.at(p) - facet.under.at(p));
                if !ring.is_empty() {
                    rest.push(Piece { ring, under: piece.under, top: facet.under });
                }
            };
            if waves {
                keep(clip(&r, |p| -p.y));
                continue;
            }
            for sign in [-1.0, 1.0] {
                keep(clip(&r, |p| sign * p.x - half));
                let band = clip(&clip(&r, |p| half - sign * p.x), |p| sign * p.x - (half - wall));
                let ring = clip(&band, |p| p.y - wall);
                if !ring.is_empty() {
                    cheeks.push(Piece { ring, under: piece.under, top: facet.under });
                }
            }
        }
    }

    // The clear inside ends where the ceilings meet.
    let room: Vec<f64> = if waves {
        let bent = with_ends(&bends, &join_kinks);
        let ends = bent.windows(2).flat_map(|w| crossings(w[0], w[1], &back, &[wall]));
        let ends: Vec<f64> = ends.collect();
        with_ends(&bent, &ends).into_iter().filter(|u| back(*u) >= wall - 1e-9).collect()
    } else {
        let room_us = with_ends(&with_ends(&bends, &join_kinks), &[wall - half, half - wall]);
        room_us.into_iter().filter(|u| u.abs() <= half - wall + 1e-9).collect()
    };
    let (Some(first), Some(last)) = (room.first(), room.last()) else {
        return Err("the dormer is too low to open into the room".to_string());
    };
    let mut inside = vec![Vec2::new(*first, wall), Vec2::new(*last, wall)];
    inside.extend(room.iter().rev().map(|u| Vec2::new(*u, back(*u))));

    let front = front_wall_at(d, &shape, (main_z(wall), main_z(0.0), slab_z(0.0)), (wall, 0.0), (*first, *last), true, false)?;
    let frame = base.frame;
    Ok(Built { facets, tips, hole: frame.ring(&clean(hole)), rest, cheeks, front: Some(front), inside: frame.ring(&clean(inside)), ..base })
}

/// A dormer on a flat deck: a small house of its own, with four walls and a roof
/// of its own, square in plan (as deep as it is wide). The deck has no slope to
/// run back into, so the back wall is a wall of its own, and the hole is the
/// clear inside between the walls, so the deck goes on under the walls.
fn flat_dormer(d: &Dormer, base: Built, ring: &[Vec2]) -> Result<Built, String> {
    let (half, wall) = (d.width / 2.0, d.wall_thickness);
    let Some(piece) = base.main.first() else {
        return Err("the roof plane there has no height".to_string());
    };
    let deck_top = |v: f64| piece.slab().at(Vec2::new(0.0, v));
    let depth = d.width;
    let eave = deck_top(0.0) + d.wall_height;
    let shape = shape_of(d, eave)?;
    let facets: Vec<Facet> = shape
        .facets
        .iter()
        .filter_map(|(r, z)| {
            let r = clip(r, |p| p.y + d.overhang);
            let r = clip(&r, |p| depth + d.overhang - p.y);
            (!r.is_empty()).then_some(Facet { ring: r, under: *z })
        })
        .collect();
    if facets.is_empty() {
        return Err("the dormer's roof does not fit on the flat roof".to_string());
    }
    let front = front_wall_at(d, &shape, (deck_top(wall), deck_top(0.0), deck_top(0.0)), (wall, 0.0), (-half, half), true, false)?;
    let back = front_wall_at(d, &shape, (deck_top(depth - wall), deck_top(depth), deck_top(0.0)), (depth - wall, depth), (-half, half), false, true)?;
    // The side walls: from the deck's top to the facet over them at the back.
    let mut cheeks = Vec::new();
    for sign in [-1.0, 1.0] {
        let mid = sign * (half - wall / 2.0);
        let Some(top) = facets.iter().find(|f| point_in_polygon(&f.ring, Vec2::new(mid, depth))).map(|f| f.under) else {
            return Err("the dormer's roof does not fit on the flat roof".to_string());
        };
        // Between the inner faces of the end walls: the end walls' own faces
        // cover the thickness strips at the front and the back.
        let ring = vec![
            Vec2::new(sign * half, wall),
            Vec2::new(sign * half, depth - wall),
            Vec2::new(sign * (half - wall), depth - wall),
            Vec2::new(sign * (half - wall), wall),
        ];
        cheeks.push(Piece::new(ring, piece.slab(), top));
    }
    let inside = vec![
        Vec2::new(-half + wall, wall),
        Vec2::new(half - wall, wall),
        Vec2::new(half - wall, depth - wall),
        Vec2::new(-half + wall, depth - wall),
    ];
    let frame = base.frame;
    let hole = frame.ring(&clean(inside.clone()));
    if area_of(&hole, ring, BoolOp::Subtract) > 1e-6 {
        return Err("it does not fit on the flat roof there: it runs past the edge of the deck".to_string());
    }
    Ok(Built { facets, hole, cheeks, front: Some(front), back: Some(back), inside: frame.ring(&clean(inside)), ..base })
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

/// An end wall between the main roof and the dormer's, at `v_inner` and `v_outer`:
/// `inner_base` and `outer_base` are the heights it stands on at those two `v`, and
/// `slab` is the height a window measures from. The wall stands at those two `v`
/// only, so a bend of the profile behind it does not reach it. With `contains`,
/// the roof over a point is taken only from facets whose ring holds the point
/// (a back wall, where a front slope no longer covers it), else from facets
/// whose span holds its `u` (a front wall).
fn front_wall_at(
    d: &Dormer,
    shape: &Shape,
    heights: (f64, f64, f64),
    vs: (f64, f64),
    clear: (f64, f64),
    window: bool,
    contains: bool,
) -> Result<Front, String> {
    let (inner_base, outer_base, slab) = heights;
    let (v_inner, v_outer) = vs;
    let half = d.width / 2.0;
    // The lowest facet over a point is the roof there, except that a wave has one facet over each.
    let roof = |p: Vec2| {
        let on: Vec<_> = shape
            .facets
            .iter()
            .filter(|(r, _)| {
                if contains {
                    point_in_polygon(r, p) || r.iter().zip(r.iter().cycle().skip(1)).any(|(a, b)| crate::poly::point_segment_dist(p, *a, *b) < 1e-9)
                } else {
                    let (lo, hi) = span(r, |q| q.x);
                    p.x >= lo - 1e-9 && p.x <= hi + 1e-9
                }
            })
            .collect();
        let on = if contains && on.is_empty() {
            shape
                .facets
                .iter()
                .filter(|(r, _)| {
                    let (lo, hi) = span(r, |q| q.x);
                    p.x >= lo - 1e-9 && p.x <= hi + 1e-9
                })
                .collect()
        } else {
            on
        };
        on.into_iter().map(|(_, z)| z.at(p)).fold(f64::INFINITY, f64::min)
    };
    let z = |v: f64| {
        if (v - v_inner).abs() < 1e-12 || (v_inner < v_outer && v <= v_inner) || (v_outer < v_inner && v >= v_inner) {
            inner_base
        } else if (v - v_outer).abs() < 1e-12 || (v_inner < v_outer && v >= v_outer) || (v_outer < v_inner && v <= v_outer) {
            outer_base
        } else {
            inner_base + (outer_base - inner_base) * (v - v_inner) / (v_outer - v_inner)
        }
    };
    let mut tops: Vec<f64> = with_ends(&shape.bends, &[-half, half]).into_iter().filter(|u| u.abs() <= half + 1e-9).collect();
    let mut outer = vec![Vec2::new(-half, z(v_outer)), Vec2::new(half, z(v_outer))];
    // An eyebrow's roof has met the main one before the inner face near its two ends.
    let waves = d.kind == DormerKind::Eyebrow;
    let (left, right) = if waves { clear } else { (-half, half) };
    let mut inner = vec![Vec2::new(left, z(v_inner)), Vec2::new(right, z(v_inner))];
    tops.reverse();
    for u in tops {
        outer.push(Vec2::new(u, roof(Vec2::new(u, v_outer))));
        let v = u.clamp(left, right);
        inner.push(Vec2::new(v, roof(Vec2::new(v, v_inner))));
        // Behind a front slope the inner face has the hip's corner of its own.
        if d.kind == DormerKind::Hip && u.abs() > half - 1e-9 {
            let v = u.signum() * (half - d.wall_thickness);
            outer.push(Vec2::new(u, roof(Vec2::new(u, v_outer))));
            inner.push(Vec2::new(v, roof(Vec2::new(v, v_inner))));
        }
    }
    if d.kind == DormerKind::Hip {
        // The left corner comes after its neighbour, not before.
        let n = inner.len();
        inner.swap(n - 1, n - 2);
    }
    let window = if window { window_of(d, slab, z(v_inner), &|u| roof(Vec2::new(u, v_outer)).min(roof(Vec2::new(u, v_inner))))? } else { None };
    Ok(Front { outer, inner, window, outer_v: v_outer, inner_v: v_inner })
}

/// The window's opening in the middle of the front wall, as high up as it goes.
/// `slab` is the main roof's slab height at `v = 0`.
fn window_of(d: &Dormer, slab: f64, inside: f64, top: &dyn Fn(f64) -> f64) -> Result<Option<[f64; 4]>, String> {
    let (w, h) = (d.window_width / 2.0, d.window_height);
    if w <= 0.0 || h <= 0.0 {
        return Ok(None);
    }
    let across = (0..=16).map(|i| top(w * (f64::from(i) / 8.0 - 1.0)));
    let head = across.fold(f64::INFINITY, f64::min) - WINDOW_MARGIN;
    let least = slab.max(inside) + WINDOW_MARGIN;
    if w + WINDOW_MARGIN > d.width / 2.0 || head - h < least - 1e-9 {
        return Err("the window does not fit in the dormer's front wall: make it smaller or the wall higher".to_string());
    }
    // Under a gable there is room above the eaves: keep the head level with them.
    let eaves = slab + d.wall_height - WINDOW_MARGIN;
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
    fn plane(&self, ring: &[Vec2], z: Linear, lift: f64) -> RoofPlane {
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
            thickness: lift / slope.hypot(1.0),
            part: PlanePart::Strip,
            ..RoofPlane::default()
        }
    }

    /// The dormer's roof as straight roof planes.
    pub fn planes(&self) -> Vec<RoofPlane> {
        self.facets.iter().map(|f| self.plane(&f.ring, f.under, self.lift)).collect()
    }

    /// What a ceiling under the main roof follows inside the dormer.
    pub fn ceiling_planes(&self) -> Vec<RoofPlane> {
        if let Some(p) = &self.pane {
            return vec![self.plane(&p.ring, p.under, self.lift)];
        }
        let inside: Vec<Vec2> = self.inside.iter().map(|p| self.frame.local(*p)).collect();
        let (left, right) = span(&inside, |p| p.x);
        let front = span(&inside, |p| p.y).0;
        let cut = |ring: &[Vec2]| clip(&clip(&clip(ring, |p| p.x - left), |p| right - p.x), |p| p.y - front);
        let rings = self.facets.iter().map(|f| (cut(&f.ring), f.under, self.lift)).filter(|(r, _, _)| !r.is_empty());
        rings.map(|(ring, z, lift)| self.plane(&ring, z, lift)).collect()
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

    /// The piece of the main roof over `v` in frame coordinates, the first or last
    /// piece when `v` lies past the ends.
    pub fn main_piece_at(&self, v: f64) -> &MainPiece {
        self.main
            .iter()
            .find(|p| p.lo <= v && v <= p.hi)
            .unwrap_or_else(|| if v < self.main[0].lo { &self.main[0] } else { &self.main[self.main.len() - 1] })
    }

    /// The main roof's underside over `p` in frame coordinates.
    pub fn main_at_local(&self, p: Vec2) -> f64 {
        self.main_piece_at(p.y).under.at(p)
    }

    /// The vertical height of the main roof's slab over `v` in frame coordinates.
    pub fn lift_at(&self, v: f64) -> f64 {
        self.main_piece_at(v).lift
    }

    /// The top of the main roof's slab over `p` in frame coordinates. The top
    /// bends a little before the underside when the next stretch is flatter,
    /// so the piece is chosen by the top's own bends, not the underside's.
    pub fn main_top_at(&self, p: Vec2) -> f64 {
        let bend = |a: &MainPiece, b: &MainPiece| {
            if (a.under.b - b.under.b).abs() < 1e-12 { a.hi } else { a.hi - (a.lift - b.lift) / (a.under.b - b.under.b) }
        };
        for (i, piece) in self.main.iter().enumerate() {
            let lo = if i == 0 { f64::NEG_INFINITY } else { bend(&self.main[i - 1], piece) };
            let hi = if i + 1 == self.main.len() { f64::INFINITY } else { bend(piece, &self.main[i + 1]) };
            if lo - 1e-9 <= p.y && p.y <= hi + 1e-9 {
                return piece.slab().at(p);
            }
        }
        self.main.first().map_or(f64::NEG_INFINITY, |p0| p0.slab().at(p))
    }

    /// The main roof's underside over `p` (world).
    pub fn main_at(&self, p: Vec2) -> f64 {
        self.main_at_local(self.frame.local(p))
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

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Roof, RoofPlane, RoofProfile, RoofShape, RoofStyle, Wall};

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall { height: 2.7, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
        }
        m
    }

    fn with_roof(m: &mut ArchModel, style: RoofStyle, pitch: f64) {
        let wish = Roof {
            shape: RoofShape { style, ..Default::default() },
            pitch_rise: pitch,
            pitch_run: 12.0,
            overhang: 0.5,
            thickness: 0.25,
            ..Default::default()
        };
        m.push_roof(crate::roof::build_roof(m, 0, &wish).expect("a roof"));
    }

    fn gable(at: Vec2) -> Dormer {
        Dormer { at, width: 1.6, pitch: 6.0, wall_height: 0.6, window_width: 0.9, window_height: 0.48, ..Dormer::of(DormerKind::Gable) }
    }

    #[test]
    fn a_flat_dormer_is_as_deep_as_it_is_wide_and_its_hole_is_its_inside() {
        let mut m = house();
        with_roof(&mut m, RoofStyle::Flat, 6.0);
        let d = Dormer { wall_height: 1.2, ..gable(Vec2::new(5.0, 2.0)) };
        let b = build(&m, &d).expect("a flat dormer stands");
        let front = b.front.as_ref().expect("a front wall");
        let back = b.back.as_ref().expect("a back wall");
        // As deep as it is wide: the back face stands one width behind the front.
        assert!((back.outer_v - front.outer_v - d.width).abs() < 1e-9, "{:?} vs {:?}", back.outer_v, front.outer_v);
        // The hole is the clear inside: inside the walls on every side.
        let inside: Vec<Vec2> = b.inside.iter().map(|p| b.frame.local(*p)).collect();
        let (xs, ys) = (span(&inside, |p| p.x), span(&inside, |p| p.y));
        assert!((xs.1 - xs.0 - (d.width - 2.0 * d.wall_thickness)).abs() < 1e-9, "{xs:?}");
        assert!((ys.1 - ys.0 - (d.width - 2.0 * d.wall_thickness)).abs() < 1e-9, "{ys:?}");
        assert!((xs.0.abs() - (d.width / 2.0 - d.wall_thickness)).abs() < 1e-9 && (ys.0 - d.wall_thickness).abs() < 1e-9);
        // A cheek spans the wall's thickness, from its outer face to its inner.
        for cheek in &b.cheeks {
            let outer = cheek.ring.iter().map(|p| p.x.abs()).fold(0.0, f64::max);
            let inner = cheek.ring.iter().map(|p| p.x.abs()).fold(f64::INFINITY, f64::min);
            assert!((outer - d.width / 2.0).abs() < 1e-9, "{outer}");
            assert!((inner - (d.width / 2.0 - d.wall_thickness)).abs() < 1e-9, "{inner}");
        }
    }

    #[test]
    fn a_profile_with_three_points_on_a_line_still_stands() {
        // Two stretches of one slope: the raised stretches are parallel, so
        // their meeting is at the underside's bend, not at 0/0.
        let mut m = house();
        let plane = RoofPlane {
            ring: [Vec2::new(-0.5, -0.5), Vec2::new(10.5, -0.5), Vec2::new(10.5, 5.5), Vec2::new(-0.5, 5.5)].to_vec(),
            slope: 0.5,
            base_edge: [0.0, -0.5, 10.0, -0.5],
            thickness: 0.25,
            overhang: 0.5,
            eave_z: 2.7,
            profile: Some(RoofProfile { points: vec![[0.0, 0.0], [1.0, 0.5], [2.0, 1.0], [4.0, 2.0]], smooth: false }),
            ..Default::default()
        };
        m.push_roof(Roof { planes: vec![plane], ..Default::default() });
        let b = build(&m, &gable(Vec2::new(5.0, 1.0))).expect("a dormer on a straight profile stands");
        assert!(b.hole.iter().all(|p| p.is_finite()), "the hole is finite");
        // The hole reaches the dormer's roof: its back lies well behind the front.
        let (xs, ys) = (span(&b.hole, |p| p.x), span(&b.hole, |p| p.y));
        assert!(ys.1 - ys.0 > 1.0 && xs.1 - xs.0 > 1.0, "{xs:?} {ys:?}");
    }

    #[test]
    fn a_facet_on_a_curved_roof_meets_the_main_roof_within_two_mm() {
        // The back edge of a facet is the line where the dormer's underside
        // meets the main roof's: a chord across a bend of the main roof
        // leaves the facet up to centimetres off that line.
        let mut m = house();
        with_roof(&mut m, RoofStyle::Curved, 6.0);
        let b = build(&m, &Dormer { wall_height: 1.0, window_height: 0.68, ..gable(Vec2::new(5.0, 0.6)) }).expect("a dormer on a curved roof stands");
        for f in &b.facets {
            // A facet never dips below the main underside.
            for (a, c) in f.ring.iter().zip(f.ring.iter().cycle().skip(1)) {
                for t in [0.25, 0.5, 0.75] {
                    let p = a.lerp(*c, t);
                    let under = b.main_piece_at(p.y).under.at(p);
                    assert!(f.under.at(p) >= under - 0.002, "facet below the main underside by {} at {p:?}", under - f.under.at(p));
                }
            }
        }
        // The back of the hole is the line where the two roofs meet: every
        // point of it lies on a facet, not in a sliver beside one. A facet
        // cut whole by the join line chords a bend of the main roof and
        // stops short of the hole.
        let dist = |p: Vec2| {
            b.facets
                .iter()
                .flat_map(|f| f.ring.iter().zip(f.ring.iter().cycle().skip(1)))
                .map(|(a, c)| crate::poly::point_segment_dist(p, *a, *c))
                .fold(f64::INFINITY, f64::min)
        };
        let hole: Vec<Vec2> = b.hole.iter().map(|p| b.frame.local(*p)).collect();
        for (a, c) in hole.iter().zip(hole.iter().cycle().skip(1)) {
            // The back of the hole: both ends stand behind the front wall.
            if a.y > 0.05 && c.y > 0.05 {
                for t in [0.25, 0.5, 0.75] {
                    let p = a.lerp(*c, t);
                    // Inside a facet (the facets tile the dormer's roof piece
                    // by piece) or on its edge, never in a sliver beside one.
                    let covered = b.facets.iter().any(|f| cadcraft_geom::point_in_polygon(&f.ring, p)) || dist(p) < 0.002;
                    assert!(covered, "hole point {p:?} is {} from every facet", dist(p));
                }
            }
        }
    }
}
