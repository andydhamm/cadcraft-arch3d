//! 3D meshes for architectural openings (doors, windows, garage doors).
//!
//! Each component (frame, casing, glass, leaf, sill, header) is a separate
//! [`Mesh`] tagged with the opening's [`ArchId`] for picking.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{DoorOperation, Grille, LeafKind, MAX_GRILLE_LITES, Opening, OpeningKind, OpeningSides, OpeningTop, WallEnd};
use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::{Vec2, Vec3};

use crate::garage::{LeafFrame, garage_leaf_meshes};
use crate::mesh::Mesh;
use crate::solid::{Frame, clip_convex, clip_left, push_profile};
use crate::timber::{Grain, push_strip};
use crate::wall_span;
use cadcraft_arch::opening_top::around;

/// How far (metres) the opening header sits inside each wall face, so that
/// hidden-line elevations hide it behind the wall above the rough opening.
pub const HEADER_INSET: f64 = 0.01;

/// Clamp a component centre offset (from the wall centre plane, measured along
/// the wall normal) so that a component of depth `depth` fits inside the wall's
/// `[-wall_t/2, +wall_t/2]` thickness band.
fn band_offset(off: f64, depth: f64, wall_t: f64) -> f64 {
    if !wall_t.is_finite() || !depth.is_finite() {
        return off;
    }
    let min = -wall_t / 2.0 + depth / 2.0;
    let max = wall_t / 2.0 - depth / 2.0;
    if min > max { 0.0 } else { off.clamp(min, max) }
}

/// Thickness of a glass pane, in metres.
const GLASS_T: f64 = 0.006;

/// The gap (metres) between two neighbouring leaves of one door: the model's own constant, so the
/// plan and the 3D leaves cannot drift apart.
pub use cadcraft_doc::arch::DOOR_LEAF_GAP;

/// The depth gap (metres) between the two tracks of a sliding door.
pub const SLIDING_TRACK_GAP: f64 = 0.01;

/// The most leaves one door may carry.
pub const MAX_LEAVES: usize = 4;

/// Whether the opening has a glass pane: windows, and doors whose leaf is glazed or
/// half-glazed, or that operate as a shower door. Read from the door type, never the style text.
pub fn has_glass(o: &Opening) -> bool {
    if matches!(o.kind, OpeningKind::Window) {
        return true;
    }
    o.door_type().is_some_and(|d| matches!(d.leaf, LeafKind::Glazed | LeafKind::HalfGlazed) || d.operation == DoorOperation::Shower)
}

/// What a corner window needs beyond its own wall: the mitre geometry from
/// [`cadcraft_arch::corner`], both windows' glass planes, the other window's centre and
/// axes, and the offsets of its level members, so each member of this window can be mitred
/// against its counterpart instead of extended as a box. The lower-numbered window builds
/// the post.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CornerBuild {
    pub geo: cadcraft_arch::corner::CornerGeometry,
    /// This window's base glass offset from its centre line, and the other window's.
    pub off: f64,
    pub other_off: f64,
    /// How far the second track rides from the base plane (0.045 for a slider or a hung
    /// window, 0 for one track), for each window.
    pub track: f64,
    pub other_track: f64,
    /// This opening is the lower-numbered of the pair.
    pub first: bool,
    /// The post between the panes, 0 for glass meeting glass.
    pub post: f64,
    /// The other window's centre on its wall centre plane, and its axes.
    pub other_center: Vec2,
    pub other_dir: Vec2,
    pub other_normal: Vec2,
    /// +1 when a wall's outside is on the left of its direction, -1 on the right.
    pub outer_sign: f64,
    pub other_outer_sign: f64,
    /// The other window's frame head and sill offset (one formula for both).
    pub other_head_off: f64,
    /// Half the other window's frame width: the head and sill slabs' half depth.
    pub other_frame_half: f64,
    /// The other window's head-casing offsets, left and right.
    pub other_casing_head_left: f64,
    pub other_casing_head_right: f64,
    /// Half the other window's casing width: its head casing's half depth.
    pub other_casing_half: f64,
    /// The other window's exterior-sill offsets, left and right.
    pub other_sill_left: f64,
    pub other_sill_right: f64,
    /// The other window's header offset and half depth.
    pub other_header_off: f64,
    pub other_header_half: f64,
}

/// The corner build of `o` in `model`, when it is a sound corner window.
pub(crate) fn corner_build(model: &ArchModel, o: &Opening, base: f64, top: f64) -> Option<CornerBuild> {
    let geo = cadcraft_arch::corner::corner_geometry(model, o)?;
    let wall = model.wall(o.host)?;
    let other = model.opening(geo.other)?;
    let other_wall = model.wall(other.host)?;
    let (_rect, off) = flat_glass(o, wall.thickness, base, top);
    let (_rect, other_off) = flat_glass(other, other_wall.thickness, base, top);
    let other_dir = (other_wall.end - other_wall.start).normalized();
    let sign = |w: &Wall| match cadcraft_arch::outer_side::outer_side(model, w) {
        cadcraft_doc::arch::Side::Left => 1.0,
        cadcraft_doc::arch::Side::Right => -1.0,
    };
    let head_off = |recess: f64, fd: f64, fw: f64, wt: f64| band_offset(recess - wt / 2.0 + fd / 2.0, fw, wt);
    let casing_off = |left: bool, depth: f64| {
        if left {
            band_offset(other.recess + other_wall.thickness / 2.0 - depth / 2.0, depth, other_wall.thickness)
        } else {
            band_offset(other.recess - other_wall.thickness / 2.0 + depth / 2.0, depth, other_wall.thickness)
        }
    };
    let other_header_depth =
        if other_wall.thickness > 4.0 * HEADER_INSET { other_wall.thickness - 2.0 * HEADER_INSET } else { other_wall.thickness / 2.0 };
    Some(CornerBuild {
        geo,
        off,
        other_off,
        track: track_step(o),
        other_track: track_step(other),
        first: o.id < other.id,
        post: o.corner.as_ref().map_or(0.0, |c| c.post),
        other_center: other_wall.start + other_dir * other.offset,
        other_dir,
        other_normal: other_dir.perp(),
        outer_sign: sign(wall),
        other_outer_sign: sign(other_wall),
        other_head_off: head_off(other.recess, other.frame_depth, other.frame_width, other_wall.thickness),
        other_frame_half: other.frame_width / 2.0,
        other_casing_head_left: casing_off(true, other.casing_width),
        other_casing_head_right: casing_off(false, other.casing_width),
        other_casing_half: other.casing_width / 2.0,
        other_sill_left: band_offset(other.recess + other_wall.thickness / 2.0, 0.04, other_wall.thickness),
        other_sill_right: band_offset(other.recess - other_wall.thickness / 2.0, 0.04, other_wall.thickness),
        other_header_off: band_offset(0.0, other_header_depth, other_wall.thickness),
        other_header_half: other_header_depth / 2.0,
    })
}

/// How far a second glass track rides from the base plane: a slider's and a hung window's
/// second track, none for one track.
fn track_step(o: &Opening) -> f64 {
    use cadcraft_doc::arch::opening_type::{OpeningType, WindowOperation};
    match o.opening_type() {
        OpeningType::Window(w) if matches!(w.operation, WindowOperation::Slider) => 0.045,
        OpeningType::Window(w) if matches!(w.operation, WindowOperation::SingleHung | WindowOperation::DoubleHung) => -0.045,
        _ => 0.0,
    }
}

/// The point where the line `a_center + a_dir * u + a_normal * a_tau` meets the line
/// `b_center + b_dir * v + b_normal * b_tau`, and the `u` of that point on the first line.
/// A line in plan: `center + dir * u + normal * tau`.
#[derive(Clone, Copy)]
struct FaceLine {
    center: Vec2,
    dir: Vec2,
    normal: Vec2,
    tau: f64,
}

impl FaceLine {
    fn new(center: Vec2, dir: Vec2, tau: f64) -> Self {
        Self { center, dir, normal: dir.perp(), tau }
    }
    /// Where this line meets `other`, and the `u` of that point on this line.
    fn meeting(self, other: Self) -> Option<(Vec2, f64)> {
        let rhs = (other.center - self.center) + other.normal * other.tau - self.normal * self.tau;
        let det = -self.dir.x * other.dir.y + self.dir.y * other.dir.x;
        if det.abs() < 1e-12 {
            return None;
        }
        let u = (rhs.x * -other.dir.y - rhs.y * -other.dir.x) / det;
        Some((self.center + self.dir * u + self.normal * self.tau, u))
    }
}

/// The wall `u` at which the line at distance `tau` from the centre line ends at the
/// corner, held back `post / 2` along the mitre when there is a post to meet.
fn corner_end_u(cb: &CornerBuild, tau: f64) -> f64 {
    let mut u = cadcraft_arch::corner::corner_u_end(&cb.geo, tau);
    if cb.post > 0.0 {
        u -= (cb.post / 2.0) * cb.geo.mitre.dot(cb.geo.dir).signum();
    }
    u
}

/// The flat (square-top) glass rectangle of `o` on a wall of thickness `wall_t` whose span is
/// `base..top`, in the opening's `(u, z)` coordinates, and its offset from the wall centre plane.
/// Both [`opening_meshes`], [`glass_plane`] and the pane list read these numbers.
///
/// A half-glazed door's rectangle is the upper half of the frame's glass ([`half_glazed`]); the
/// leaf is solid below it. Every other opening keeps the whole rectangle. A glazed or half-glazed
/// leaf carries its glass on the leaf's own mid-plane ([`leaf_glass_off`]); any other glass is
/// centred on the frame's depth.
pub(crate) fn flat_glass(o: &Opening, wall_t: f64, base: f64, top: f64) -> (GlassRect, f64) {
    let frame_z0 = base + o.sill;
    let frame_z1 = (base + o.sill + o.height).min(top);
    let fw = o.frame_width;
    let off =
        leaf_glass_off(o, wall_t, frame_z0, frame_z1).unwrap_or_else(|| band_offset(o.recess - wall_t / 2.0 + o.frame_depth / 2.0, GLASS_T, wall_t));
    let (mut z0, mut z1) = (frame_z0 + fw, frame_z1 - fw);
    if half_glazed(o) {
        z0 = (z0 + z1) / 2.0;
    }
    (GlassRect::new(-o.width / 2.0 + fw, o.width / 2.0 - fw, z0, z1), off)
}

/// The offset from the wall centre plane of the leaf a door's glass is set in: a hinged, dual-swing,
/// pocket or bifold door whose leaf is glazed or half-glazed carries its pane on its leaves'
/// mid-plane, inside the leaf, so the glass and the solid part of the leaf share one plane (a
/// half-glazed leaf is glass above and leaf below at the same depth). `None` for every other opening
/// (windows, shower, sliding and fixed doors, slab and panelled leaves), whose glass stays on the
/// frame plane, and when the leaves do not all stand on one plane.
fn leaf_glass_off(o: &Opening, wall_t: f64, frame_z0: f64, frame_z1: f64) -> Option<f64> {
    if o.kind != OpeningKind::Door {
        return None;
    }
    let dt = o.door_type()?;
    if !matches!(dt.leaf, LeafKind::Glazed | LeafKind::HalfGlazed) {
        return None;
    }
    if !matches!(dt.operation, DoorOperation::Swing | DoorOperation::DualSwing | DoorOperation::Pocket | DoorOperation::Bifold) {
        return None;
    }
    let parts = leaf_parts(o, wall_t, frame_z0, frame_z1);
    let first = parts.first()?.off;
    (first.is_finite() && parts.iter().all(|p| (p.off - first).abs() < 1e-9)).then_some(first)
}

/// Whether `o` is a door whose leaf is glazed in its upper half only, so [`flat_glass`] gives it a
/// pane over the upper half and the leaf stays solid below. Read from the door type, never the
/// style text. A window, a shower door and any other leaf kind answer `false`.
pub(crate) fn half_glazed(o: &Opening) -> bool {
    if matches!(o.kind, OpeningKind::Window) {
        return false;
    }
    o.door_type().is_some_and(|d| d.operation != DoorOperation::Shower && d.leaf == LeafKind::HalfGlazed)
}

/// One solid of a door leaf in the closed position, in the opening's `(u, z)` coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LeafPart {
    pub u0: f64,
    pub u1: f64,
    pub z0: f64,
    pub z1: f64,
    /// Depth through the wall.
    pub depth: f64,
    /// Centre offset from the wall centre plane.
    pub off: f64,
}

/// The leaf solids of `o` as [`opening_meshes`] builds them: none for a window, a cased opening or
/// a door without a leaf; four members for a fixed door; two slabs for two or more leaves; else one.
pub(crate) fn leaf_parts(o: &Opening, wall_t: f64, frame_z0: f64, frame_z1: f64) -> Vec<LeafPart> {
    if matches!(o.kind, OpeningKind::Window | OpeningKind::CasedOpening | OpeningKind::Niche) {
        return Vec::new();
    }
    let Some(dt) = o.door_type() else { return Vec::new() };
    if dt.operation == DoorOperation::None || dt.leaf == LeafKind::None {
        return Vec::new();
    }
    let (w, fw) = (o.width, o.frame_width);
    let part =
        |u0, u1, z0, z1, depth: f64| LeafPart { u0, u1, z0, z1, depth, off: band_offset(o.recess - wall_t / 2.0 + depth / 2.0, depth, wall_t) };
    if dt.operation == DoorOperation::Fixed {
        let t = 0.1;
        let (inner_left, inner_right, stile_w) = (-w / 2.0 + fw, w / 2.0 - fw, 0.1);
        let (left, right) = (inner_left + stile_w, inner_right - stile_w);
        return vec![
            part(inner_left, inner_left + stile_w, frame_z0, frame_z1, t),
            part(inner_right - stile_w, inner_right, frame_z0, frame_z1, t),
            part(left, right, frame_z1 - 0.1, frame_z1, t),
            part(left, right, frame_z0, frame_z0 + 0.2, t),
        ];
    }
    let t = 0.045;
    let (z0, z1) = (frame_z0 + fw, frame_z1 - fw);
    // 1 to 4 leaves side by side across the clear width, `DOOR_LEAF_GAP` between neighbours. A
    // sliding door's leaves run on two tracks a leaf thickness plus `SLIDING_TRACK_GAP` apart,
    // centred in the wall band; every other operation draws them all on today's leaf plane.
    // The count the type carries: a type stored on the opening decides its own leaves, so a command
    // that sets four gets four; the model's width rule fills in a type nobody set.
    let stored = o.door_type.as_ref().map(|dt| dt.leaves as usize);
    let n = stored.unwrap_or(dt.leaves as usize).clamp(1, MAX_LEAVES);
    let gap = if n > 1 { DOOR_LEAF_GAP } else { 0.0 };
    let leaf_w = ((w - 2.0 * fw - (n as f64 - 1.0) * gap) / n as f64).max(0.0);
    let left = -w / 2.0 + fw;
    let two_tracks = dt.operation == DoorOperation::Sliding;
    let base = o.recess - wall_t / 2.0 + t / 2.0;
    let step = t + SLIDING_TRACK_GAP;
    (0..n)
        .map(|k| {
            let u0 = left + k as f64 * (leaf_w + gap);
            let off = if two_tracks {
                band_offset(o.recess + if k % 2 == 0 { -step / 2.0 } else { step / 2.0 }, t, wall_t)
            } else {
                band_offset(base, t, wall_t)
            };
            let _ = part;
            LeafPart { u0, u1: u0 + leaf_w, z0, z1, depth: t, off }
        })
        .collect()
}

/// The plane of an opening's glass pane, in model coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlassPlane {
    /// Centre of the pane (x, y, z).
    pub centre: Vec3,
    /// Unit normal in plan (the host wall's left).
    pub normal: Vec2,
    /// Unit direction along the pane in plan (the host wall's direction).
    pub along: Vec2,
    /// Half the pane's width.
    pub half_width: f64,
    /// Bottom of the pane (z).
    pub bottom: f64,
    /// Top of the pane (z).
    pub top: f64,
}

/// A glass rectangle in the opening's local `(u, z)` coordinates.
///
/// `u` runs along the wall, positive to the right when viewed from the wall's
/// start to its end; `z` runs vertically from the opening sill.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlassRect {
    pub u0: f64,
    pub u1: f64,
    pub z0: f64,
    pub z1: f64,
}

impl GlassRect {
    /// A glass rectangle from `u0` to `u1` horizontally and `z0` to `z1` vertically.
    pub const fn new(u0: f64, u1: f64, z0: f64, z1: f64) -> Self {
        GlassRect { u0, u1, z0, z1 }
    }
}

/// The width (metres) of the stiles and rails left round the glass of a glazed or half-glazed door
/// leaf, the fixed door's stile.
pub(crate) const GLAZED_STILE: f64 = 0.1;

/// The solid rectangles, in `(u0, u1, z0, z1)`, of a leaf part whose glazed area is `glass`: the
/// part with a hole where `glass` crosses it, the hole inset by `stile` on every side, so the leaf
/// keeps stiles and rails and the pane shows through the hole instead of standing inside a solid
/// box. A part the glass misses, or whose hole would close up, stays whole; a `stile` of 0 (a
/// frameless shower leaf) leaves no solid where the glass is.
pub(crate) fn leaf_around_glass(p: &LeafPart, glass: &GlassRect, stile: f64) -> Vec<(f64, f64, f64, f64)> {
    let whole = vec![(p.u0, p.u1, p.z0, p.z1)];
    let (u0, u1) = (p.u0.max(glass.u0) + stile, p.u1.min(glass.u1) - stile);
    let (z0, z1) = (p.z0.max(glass.z0) + stile, p.z1.min(glass.z1) - stile);
    if !(u1 - u0 > 1e-6 && z1 - z0 > 1e-6) {
        return whole;
    }
    [(p.u0, p.u1, p.z0, z0), (p.u0, p.u1, z1, p.z1), (p.u0, u0, z0, z1), (u1, p.u1, z0, z1)]
        .into_iter()
        .filter(|(a, b, c, d)| b - a > 1e-9 && d - c > 1e-9)
        .collect()
}

/// The grille bars for a glass rectangle as `(u0, u1, z0, z1)` boxes in the
/// glass plane. Bars are split into independent rectangles so they never overlap.
pub fn grille_bars(o: &Opening, glass: &GlassRect) -> Vec<[f64; 4]> {
    let Some(g) = o.grille else { return Vec::new() };
    if !glass.u0.is_finite() || !glass.u1.is_finite() || !glass.z0.is_finite() || !glass.z1.is_finite() {
        return Vec::new();
    }
    let across = g.across.max(1).min(MAX_GRILLE_LITES);
    let down = g.down.max(1).min(MAX_GRILLE_LITES);
    if across * down <= 1 {
        return Vec::new();
    }

    let bar = 0.02;
    let half = bar / 2.0;
    let pz0 = if g.top_only { (glass.z0 + glass.z1) / 2.0 } else { glass.z0 };
    let z1 = glass.z1;
    let u0 = glass.u0;
    let u1 = glass.u1;

    let mut bars: Vec<[f64; 4]> = Vec::new();
    let mut verticals: Vec<f64> = Vec::new();
    for k in 1..across {
        let u = u0 + (k as f64 / across as f64) * (u1 - u0);
        verticals.push(u);
        bars.push([u - half, u + half, pz0, z1]);
    }

    let mut segments = vec![(u0, u1)];
    for u in &verticals {
        let lo = *u - half;
        let hi = *u + half;
        let mut next = Vec::new();
        for (s, e) in segments {
            if e <= lo || s >= hi {
                next.push((s, e));
            } else {
                if s < lo {
                    next.push((s, lo));
                }
                if e > hi {
                    next.push((hi, e));
                }
            }
        }
        segments = next;
    }

    for k in 1..down {
        let z = pz0 + (k as f64 / down as f64) * (z1 - pz0);
        for (s, e) in &segments {
            if *s >= *e {
                continue;
            }
            bars.push([*s, *e, z - half, z + half]);
        }
    }
    if g.top_only {
        // The bar the upright ones end on.
        bars.extend(segments.iter().filter(|(s, e)| s < e).map(|(s, e)| [*s, *e, pz0, (pz0 + bar).min(z1)]));
    }

    // The helper is deliberately segment-based: the horizontal bars are split by
    // the vertical bars, so each box is independent and a probe counts parity.
    bars
}

/// Drop points that repeat their neighbour, and a last point that repeats the first, from a profile
/// ring.
///
/// [`shrink_convex`] clips a polygon repeatedly, so a shrunk outline can keep two points on the same
/// position. `Mesh::push_profile` welds vertices by position, and a zero-area face left there breaks
/// the closed-solid invariant every component mesh must have — a probe counts crossings through a
/// closed mesh, so such a face reads as no glass at all.
fn clean_ring(ring: &[Vec2], eps: f64) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(ring.len());
    for p in ring {
        if out.last().is_some_and(|q| (q.x - p.x).abs() < eps && (q.y - p.y).abs() < eps) {
            continue;
        }
        out.push(*p);
    }
    while out.len() >= 2 {
        let (first, last) = (out[0], out[out.len() - 1]);
        if (first.x - last.x).abs() < eps && (first.y - last.y).abs() < eps {
            out.pop();
        } else {
            break;
        }
    }
    out
}

/// Shrink the convex counter-clockwise polygon `poly` inwards by `d` (the intersection of every
/// edge's half-plane moved `d` inwards). Empty when nothing is left.
fn shrink_convex(poly: &[Vec2], d: f64) -> Vec<Vec2> {
    let mut out = poly.to_vec();
    for (i, &a) in poly.iter().enumerate() {
        let b = poly.get((i + 1) % poly.len()).copied().unwrap_or(a);
        let e = b - a;
        let len = e.len();
        if !(len > 1e-12) {
            continue;
        }
        let n = e.perp() / len;
        out = clip_left(&out, a + n * d, b + n * d);
        if out.is_empty() {
            break;
        }
    }
    out
}

/// The highest point of the polygon `poly` on the vertical line `u`, if it crosses it.
///
/// Crate-internal: [`crate::opening_parts::panes`] reads a shaped outline's height from it, so the
/// pane it reports and the glass mesh agree.
pub(crate) fn height_at(poly: &[Vec2], u: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for (i, &a) in poly.iter().enumerate() {
        let b = poly.get((i + 1) % poly.len()).copied().unwrap_or(a);
        let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
        if u < lo - 1e-9 || u > hi + 1e-9 {
            continue;
        }
        let y = if (b.x - a.x).abs() < 1e-12 { a.y.max(b.y) } else { a.y + (b.y - a.y) * ((u - a.x) / (b.x - a.x)).clamp(0.0, 1.0) };
        best = Some(best.map_or(y, |m| m.max(y)));
    }
    best
}

/// The glass outline of a window with a shaped top (the finished outline shrunk by the frame
/// width), in the host wall's profile coordinates (`v` from the wall bottom). `None` for a square
/// top, a door, or when the shape cannot be made.
pub(crate) fn shaped_glass(o: &Opening, roof_top: Option<&[Vec2]>) -> Option<Vec<Vec2>> {
    if o.top == OpeningTop::Square || !matches!(o.kind, OpeningKind::Window) {
        return None;
    }
    let fin = cadcraft_arch::opening_top::finished_outline(o, o.sill, roof_top)?;
    let glass = shrink_convex(&fin, o.frame_width);
    (glass.len() >= 3).then_some(glass)
}

/// The solids of a window with a shaped top, as `(meshes by material, header base z)`: the frame
/// jambs and head, the casing, the glass and the grille bars, all as profiles in the wall plane.
/// The header base is `None` for a roof top, which gets no header.
fn shaped_parts(
    o: &Opening,
    wall: &Wall,
    dir: Vec2,
    base: f64,
    roof_top: Option<&[Vec2]>,
    kind_prefix: &str,
) -> Option<(BTreeMap<String, Mesh>, Option<f64>)> {
    let fin = cadcraft_arch::opening_top::finished_outline(o, o.sill, roof_top)?;
    // A cased opening has no glass, and its lining is as deep as the wall.
    let cased = o.kind == OpeningKind::CasedOpening;
    let glass = if cased { Vec::new() } else { clean_ring(&shaped_glass(o, roof_top)?, 1e-9) };
    let frame = Frame::new(wall.start, dir, base)?;
    let (w, c, fw, cw, cd, wall_t) = (o.width, o.offset, o.frame_width, o.casing_width, o.casing_depth, wall.thickness);
    let fd = if cased { wall_t } else { o.frame_depth };
    let chain = fin.get(2..)?;
    let right_top = chain.first()?.y;
    let left_top = chain.last()?.y;
    let rect = |u0: f64, u1: f64, v0: f64, v1: f64| vec![Vec2::new(u0, v0), Vec2::new(u1, v0), Vec2::new(u1, v1), Vec2::new(u0, v1)];
    // The band between the chain and the chain moved up by `d` (negative: down).
    let band = |d: f64| -> Vec<Vec2> {
        let (lo, hi) = if d < 0.0 { (d, 0.0) } else { (0.0, d) };
        let mut ring: Vec<Vec2> = chain.iter().map(|p| Vec2::new(p.x, p.y + lo)).collect();
        ring.extend(chain.iter().rev().map(|p| Vec2::new(p.x, p.y + hi)));
        ring
    };
    let mut meshes: BTreeMap<String, Mesh> = BTreeMap::new();
    let put = |meshes: &mut BTreeMap<String, Mesh>, material: String, ring: &[Vec2], off: f64, depth: f64| {
        let mesh = meshes.entry(material.clone()).or_insert_with(|| Mesh::new(&material, o.id));
        push_profile(mesh, ring, off - depth / 2.0, off + depth / 2.0, &frame);
    };

    let frame_mat = format!("{}-frame", kind_prefix);
    let jamb_off = band_offset(o.recess - wall_t / 2.0 + fd / 2.0, fd, wall_t);
    put(&mut meshes, frame_mat.clone(), &rect(c - w / 2.0 - fw / 2.0, c - w / 2.0 + fw / 2.0, o.sill, left_top), jamb_off, fd);
    put(&mut meshes, frame_mat.clone(), &rect(c + w / 2.0 - fw / 2.0, c + w / 2.0 + fw / 2.0, o.sill, right_top), jamb_off, fd);
    let head_deep = if cased { fd } else { fw };
    let head_off = band_offset(o.recess - wall_t / 2.0 + fd / 2.0, head_deep, wall_t);
    if cased {
        // The jambs run on round the arch, as thick all the way.
        let (inner, outer) = (around(chain, -fw / 2.0), around(chain, fw / 2.0));
        let mesh = meshes.entry(frame_mat.clone()).or_insert_with(|| Mesh::new(&frame_mat, o.id));
        push_strip(mesh, &inner, &outer, (head_off - head_deep / 2.0, head_off + head_deep / 2.0), &frame, Grain::Along);
    } else {
        put(&mut meshes, frame_mat, &band(-fw), head_off, head_deep);
    }

    if cw > 0.0 {
        let mut casing = |side: OpeningSides, mat: String| {
            let side_off = if side.left {
                band_offset(o.recess + wall_t / 2.0 - cd / 2.0, cd, wall_t)
            } else {
                band_offset(o.recess - wall_t / 2.0 + cd / 2.0, cd, wall_t)
            };
            let (l0, l1) = (c - w / 2.0 - fw / 2.0 - cw, c - w / 2.0 - fw / 2.0);
            let (r0, r1) = (c + w / 2.0 + fw / 2.0, c + w / 2.0 + fw / 2.0 + cw);
            put(&mut meshes, mat.clone(), &rect(l0, l1, o.sill, left_top), side_off, cd);
            put(&mut meshes, mat.clone(), &rect(r0, r1, o.sill, right_top), side_off, cd);
            let head_off = if side.left {
                band_offset(o.recess + wall_t / 2.0 - cw / 2.0, cw, wall_t)
            } else {
                band_offset(o.recess - wall_t / 2.0 + cw / 2.0, cw, wall_t)
            };
            put(&mut meshes, mat, &band(cw), head_off, cw);
        };
        let sides = plain_casing_sides(o);
        if sides.right {
            let mat = if sides.left { format!("{}-casing-right", kind_prefix) } else { format!("{}-casing", kind_prefix) };
            casing(OpeningSides::RIGHT, mat);
        }
        if sides.left {
            casing(OpeningSides { left: true, ..OpeningSides::NONE }, format!("{}-casing-left", kind_prefix));
        }
    }

    if glass.is_empty() {
        let header = cadcraft_arch::opening_top::rough_outline(o, o.sill, roof_top).and_then(|r| height_at(&r, c)).map(|v| base + v);
        return Some((meshes, header));
    }
    let glass_off = band_offset(o.recess - wall_t / 2.0 + fd / 2.0, 0.006, wall_t);
    let (gu0, gu1) = glass.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.x), b.max(p.x)));
    let (gv0, gv1) = glass.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.y), b.max(p.y)));
    let bbox = GlassRect { u0: gu0 - c, u1: gu1 - c, z0: base + gv0, z1: base + gv1 };
    for [u0, u1, z0, z1] in grille_bars(o, &bbox) {
        let clipped = clip_convex(&rect(c + u0, c + u1, z0 - base, z1 - base), &glass);
        if clipped.len() >= 3 {
            put(&mut meshes, format!("{}-grille", kind_prefix), &clipped, glass_off, 0.02);
        }
    }
    put(&mut meshes, format!("{}-glass", kind_prefix), &glass, glass_off, 0.006);

    let header_z0 = match o.top {
        OpeningTop::Roof => None,
        _ => cadcraft_arch::opening_top::rough_outline(o, o.sill, roof_top).and_then(|r| height_at(&r, c)).map(|v| base + v),
    };
    Some((meshes, header_z0))
}

/// The glass pane of `o` exactly as [`opening_meshes`] builds it; `None` without glass or with a
/// missing or degenerate host wall.
pub fn glass_plane(model: &ArchModel, o: &Opening) -> Option<GlassPlane> {
    if !has_glass(o) {
        return None;
    }
    // A pane nobody can draw answers no plane: a pick that aims a ray through the pane must not
    // divide by a zero or a non-finite width, so hostile sizes are refused rather than answered.
    if !o.offset.is_finite() || !(o.width.is_finite() && o.width > 0.0) || !o.sill.is_finite() || !o.height.is_finite() {
        return None;
    }
    let wall = &*model.walls.iter().find(|w| w.id == o.host)?.straight_at(o.offset);
    let d = wall.end - wall.start;
    if d.len() < 1e-9 || !d.len().is_finite() {
        return None;
    }
    let dir = d.normalized();
    let normal = Vec2::new(-dir.y, dir.x);
    let (base, top) = crate::opening_span(model, wall, o).unwrap_or((0.0, wall.height));
    let (rect, glass_off) = flat_glass(o, wall.thickness, base, top);
    let (mut bottom, mut gtop) = (rect.z0, rect.z1);
    if o.top != OpeningTop::Square {
        let roof_top = if o.top == OpeningTop::Roof { crate::walls::roof_top_polyline(model, wall, base, top) } else { None };
        if let Some(glass) = shaped_glass(o, roof_top.as_deref()) {
            bottom = base + glass.iter().fold(f64::INFINITY, |m, p| m.min(p.y));
            gtop = base + height_at(&glass, o.offset).unwrap_or(gtop - base);
        }
    }
    // The pane must have a real width and height for its centre to mean anything.
    let half_width = o.width / 2.0 - o.frame_width;
    if !o.frame_width.is_finite() || !(half_width > 0.0) || !(gtop > bottom) {
        return None;
    }
    let c = wall.start + dir * o.offset + normal * glass_off;
    let plane = GlassPlane { centre: Vec3::new(c.x, c.y, (bottom + gtop) / 2.0), normal, along: dir, half_width, bottom, top: gtop };
    let finite = plane.centre.x.is_finite() && plane.centre.y.is_finite() && plane.centre.z.is_finite();
    finite.then_some(plane)
}

/// Build all component meshes for a single opening.
///
/// Components that share a material (e.g. all frame prisms) are merged into
/// a single `Mesh`, keeping `io::glb` node names unchanged (`door-frame-o0`,
/// `window-glass-o1`, …) while cutting the per-opening mesh count from ~10
/// to ~5.
///
/// `span` provides the host wall's `(base_elevation, top_elevation)`; when
/// `None`, the opening is built at elevation 0 with height `wall.height`.
///
/// Returns an empty vector if the host wall is missing or degenerate.
pub fn opening_meshes(walls: &BTreeMap<ArchId, &Wall>, o: &Opening, span: Option<(f64, f64)>) -> Vec<Mesh> {
    opening_meshes_with(walls, o, span, None)
}

/// The faces that carry the plain casing: not the ones dressed with boards ([`crate::opening_dress`]).
fn plain_casing_sides(o: &Opening) -> OpeningSides {
    use cadcraft_arch::opening_trim::dressed;
    use cadcraft_doc::arch::Side;
    let sides = o.casing_sides;
    OpeningSides { left: sides.left && dressed(o, Side::Left).is_none(), right: sides.right && dressed(o, Side::Right).is_none(), ..sides }
}

/// Whether `o` stands on the floor with no door in it: a cased opening, or the gap under a beam.
fn open_passage(o: &Opening) -> bool {
    use cadcraft_doc::arch::opening_type::{DoorOperation, OpeningType};
    o.sill.abs() < 1e-9
        && (o.kind == OpeningKind::CasedOpening || matches!(o.opening_type(), OpeningType::Door(d) if d.operation == DoorOperation::None))
}

/// [`opening_meshes`] that also knows the host wall's roof top polyline (`(w, z)` points along the
/// wall), for an opening whose top follows the roof. `roof_top` is not read yet.
pub fn opening_meshes_with(walls: &BTreeMap<ArchId, &Wall>, o: &Opening, span: Option<(f64, f64)>, roof_top: Option<&[Vec2]>) -> Vec<Mesh> {
    opening_meshes_with_place(walls, o, span, roof_top, None)
}

/// [`opening_meshes_with`] with the place of `o`'s shutters, when the caller knows the model:
/// the wall's outside side and how far its outer surface lies out of the centre line.
pub fn opening_meshes_with_place(
    walls: &BTreeMap<ArchId, &Wall>,
    o: &Opening,
    span: Option<(f64, f64)>,
    roof_top: Option<&[Vec2]>,
    place: Option<&crate::shutters::Place>,
) -> Vec<Mesh> {
    opening_meshes_with_corner(walls, o, span, roof_top, place, None)
}

/// [`opening_meshes_with_place`] with the corner build of `o`, when it is a corner window.
pub fn opening_meshes_with_corner(
    walls: &BTreeMap<ArchId, &Wall>,
    o: &Opening,
    span: Option<(f64, f64)>,
    roof_top: Option<&[Vec2]>,
    place: Option<&crate::shutters::Place>,
    corner: Option<CornerBuild>,
) -> Vec<Mesh> {
    if let Some(m) = crate::niche::special_opening_meshes(walls, o, span) {
        return m;
    }
    let wall = match walls.get(&o.host) {
        Some(w) => w,
        None => return Vec::new(),
    };
    let dir = wall.end - wall.start;
    if dir.len() < 1e-9 {
        return Vec::new();
    }
    let dir = dir.normalized();
    let normal = Vec2::new(-dir.y, dir.x);
    let center = wall.start + dir * o.offset;
    let (base, top) = span.unwrap_or((0.0, wall.height));
    // Offsets measured from the wall centre plane (along `normal`), each
    // clamped so the component stays inside the wall's thickness band.
    let kind_is_window = matches!(o.kind, OpeningKind::Window);
    let shaped_init = match o.kind {
        _ if o.top == OpeningTop::Square => None,
        OpeningKind::Window => shaped_parts(o, wall, dir, base, roof_top, "window"),
        OpeningKind::CasedOpening => shaped_parts(o, wall, dir, base, roof_top, "door"),
        _ => None,
    };
    let shaped = shaped_init.is_some();
    // A bay, box or bow window stands out from the wall's exterior face and is built by
    // [`crate::projecting`]: its panels, seat board, sill band and lean-to roof carry the opening's
    // glass and sill, so the flat glass, sashes and exterior sill the wall plane would build are
    // left out. The spec is the one [`crate::opening_parts`] reports its panes from, so a reported
    // pane is a built pane. The wall's own hole is cut from the opening's dimensions either way, so
    // the projection keeps its daylight. The house roof's covering finish is not an opening's
    // input, so the projection carries the plain roof material.
    let projecting = (kind_is_window && !shaped).then(|| crate::opening_parts::projection_spec(o)).flatten().and_then(|spec| {
        let meshes = crate::projecting::projecting_meshes(o, Some(*wall), &spec, base, None);
        (!meshes.is_empty()).then_some((spec, meshes))
    });
    let projecting_spec = projecting.as_ref().map(|(spec, _)| spec);
    let (shaped_meshes, shaped_header) = shaped_init.unzip();
    let shaped_header = shaped_header.flatten();
    let kind_prefix = if kind_is_window {
        "window"
    } else if matches!(o.kind, OpeningKind::GarageDoor) {
        "garage"
    } else {
        "door"
    };
    let mut boxes = OpeningBoxes {
        o,
        kind_prefix,
        center,
        dir,
        normal,
        base,
        top,
        wall_t: wall.thickness,
        // The opening top is clamped to the host wall span top so the frame,
        // casing, glass and leaf can never rise above the wall top and push the
        // scene envelope out of the host wall.
        frame_z0: base + o.sill,
        frame_z1: (base + o.sill + o.height).min(top),
        meshes: shaped_meshes.unwrap_or_default(),
        corner,
    };
    boxes.push_frame(shaped);
    if o.casing_width > 0.0 && !shaped {
        boxes.push_casings();
    }
    // A projecting window's glass, frames, seat and roof are built by `crate::projecting`; its flat
    // wall-plane glass and sash members are left out.
    if has_glass(o) && !shaped && projecting_spec.is_none() {
        boxes.push_flat_glass();
    }
    // Garage doors use phase 31 sectional panels; other openings keep the generic leaf solids.
    let mut extra_leaf_meshes: Vec<Mesh> = Vec::new();
    if matches!(o.kind, OpeningKind::GarageDoor) {
        extra_leaf_meshes = boxes.garage_leaves();
    } else {
        boxes.push_leaves();
    }
    // Exterior sill (for windows) or sill on selected side(s). A projection carries its own sill
    // band under its panels, so the wall plane's sill is left out for one.
    if kind_is_window && o.sill_depth > 0.0 && projecting_spec.is_none() {
        boxes.insert_sills();
    }
    // A shaped top puts the header on the rough top at the centre; a roof top gets none.
    let header_z0 = if shaped { shaped_header } else { Some(boxes.frame_z1) };
    if let Some(z0) = header_z0 {
        boxes.insert_header(z0);
    }

    let mut ordered = in_part_order(boxes.meshes, extra_leaf_meshes);
    // A projection's own solids: panels, seat board, sill band and roof, all closed prisms tagged
    // with the opening's id, so a probe reads their parts from their materials.
    if let Some((_spec, meshes)) = projecting {
        ordered.extend(meshes);
    }
    ordered.extend(crate::opening_dress::meshes(o, wall, (base, top), roof_top, kind_prefix));
    if let Some(place) = place {
        ordered.extend(crate::shutters::meshes(o, wall, (base, top), place));
    }
    // Door hardware comes last, one closed mesh per box: every box has the same material, and the
    // boxes overlap, so merging them would break the probe's crossing parity.
    ordered.extend(crate::door_hardware::hardware_meshes(wall, o, base));

    // A frame in a material of its own carries it in the names of its parts.
    if o.frame_material.is_some() {
        for m in &mut ordered {
            let rest = m.material.split_once('-').map_or("", |(_, r)| r);
            if ["frame", "sash", "mullion", "grille"].iter().any(|p| rest.starts_with(p)) {
                m.material = crate::boards::named(&m.material, o.frame_material.as_deref());
                *m = crate::uv::face_uvs(m, [1.0, 1.0]);
            }
        }
    }

    // Keep every consumer on the same finite component set. Full and incremental scene builds
    // filter after construction, but direct mesh producers (views, probes and save catch-up) must
    // not see a partial opening whose hostile or overflowing sash box was silently kept.
    ordered.retain(|m| !m.positions.is_empty() && crate::mesh_is_finite(m));
    ordered
}

/// The meshes sorted by [`part_rank`] and material, with the garage leaf panels after the other leaves.
fn in_part_order(meshes: BTreeMap<String, Mesh>, extra_leaf_meshes: Vec<Mesh>) -> Vec<Mesh> {
    let mut ordered: Vec<Mesh> = meshes.into_values().collect();
    ordered.sort_by(|a, b| {
        let ra = part_rank(&a.material);
        let rb = part_rank(&b.material);
        ra.cmp(&rb).then_with(|| a.material.cmp(&b.material))
    });
    let leaf_rank = part_rank("garage-leaf");
    if !extra_leaf_meshes.is_empty() {
        let insert_at = ordered.iter().position(|m| part_rank(&m.material) > leaf_rank).unwrap_or(ordered.len());
        ordered.splice(insert_at..insert_at, extra_leaf_meshes);
    }
    ordered
}

/// The component boxes of one opening while [`opening_meshes_with`] collects them: where the opening
/// stands in its wall, and the meshes so far by material.
struct OpeningBoxes<'a> {
    o: &'a Opening,
    /// `window`, `garage` or `door`: the first part of every material name.
    kind_prefix: &'static str,
    /// The opening's centre on the wall centre plane.
    center: Vec2,
    /// Along the wall.
    dir: Vec2,
    /// Across the wall, to its left.
    normal: Vec2,
    /// The host wall's span.
    base: f64,
    top: f64,
    wall_t: f64,
    /// The frame's bottom and top.
    frame_z0: f64,
    frame_z1: f64,
    meshes: BTreeMap<String, Mesh>,
    /// The corner build, when this opening meets another window at a corner.
    corner: Option<CornerBuild>,
}

impl OpeningBoxes<'_> {
    /// The corner-side `u` (opening-centre relative) a component at distance `tau` from the
    /// centre line runs to; its ordinary end when there is no corner.
    fn corner_u(&self, tau: f64, plain: f64) -> f64 {
        match self.corner {
            Some(cb) => corner_end_u(&cb, tau) - self.o.offset,
            None => plain,
        }
    }

    /// The corner-side end of a `u` span that runs to the corner (`at_corner`): the corner
    /// end when there is a corner, the span's own end otherwise.
    fn corner_end(&self, tau: f64, u0: f64, u1: f64, at_corner: bool) -> (f64, f64) {
        if !at_corner {
            return (u0, u1);
        }
        match self.corner.as_ref().map(|cb| cb.geo.end) {
            Some(WallEnd::End) => (u0, self.corner_u(tau, u1).max(u1)),
            Some(WallEnd::Start) => (self.corner_u(tau, u0).min(u0), u1),
            None => (u0, u1),
        }
    }

    /// Whether the span's corner-side end is the window's corner edge.
    fn corner_side(&self, u0: f64, u1: f64) -> bool {
        match self.corner.as_ref().map(|cb| cb.geo.end) {
            Some(WallEnd::End) => u1 >= self.o.width / 2.0 - self.o.frame_width - 1e-9,
            Some(WallEnd::Start) => u0 <= -self.o.width / 2.0 + self.o.frame_width + 1e-9,
            None => false,
        }
    }

    /// The ring of a level member that runs from `u_far` (its non-corner end) to the corner,
    /// cut so its outer face ends on the counterpart's outer face and its inner face on the
    /// counterpart's inner face. The two members share one cut line, so neither overlaps nor
    /// stands past the other. `None` when there is no corner, or the faces do not meet
    /// cornerward of `u_far`.
    fn mitred_polygon(&self, u_far: f64, tau: f64, half: f64, other_tau: f64, other_half: f64) -> Option<[Vec2; 4]> {
        let cb = self.corner.as_ref()?;
        let (outer_tau, inner_tau) = (tau + cb.outer_sign * half, tau - cb.outer_sign * half);
        let (o_outer, o_inner) = (other_tau + cb.other_outer_sign * other_half, other_tau - cb.other_outer_sign * other_half);
        let (oo, u_oo) = FaceLine::new(self.center, self.dir, outer_tau).meeting(FaceLine::new(cb.other_center, cb.other_dir, o_outer))?;
        let (ii, u_ii) = FaceLine::new(self.center, self.dir, inner_tau).meeting(FaceLine::new(cb.other_center, cb.other_dir, o_inner))?;
        let cornerward = |u: f64| match cb.geo.end {
            WallEnd::End => u > u_far + 1e-9,
            WallEnd::Start => u < u_far - 1e-9,
        };
        if !cornerward(u_oo) || !cornerward(u_ii) || oo.dist(ii) < 1e-9 {
            return None;
        }
        Some([self.at(u_far, outer_tau), oo, ii, self.at(u_far, inner_tau)])
    }

    /// The ring of a glass pane that runs into a post: its end lies on the face of the post
    /// parallel to the other window's glass plane, the face the pane approaches from.
    fn post_cut_polygon(&self, u_far: f64, tau: f64, half: f64, other_off: f64, post: f64) -> Option<[Vec2; 4]> {
        let cb = self.corner.as_ref()?;
        if post <= 0.0 {
            return None;
        }
        let (outer_tau, inner_tau) = (tau + cb.outer_sign * half, tau - cb.outer_sign * half);
        // Of the post's two faces parallel to the other glass plane, the pane meets the one
        // nearer its own body: the meeting `u` that is less cornerward.
        let mut cut = None;
        for cand in [other_off - post / 2.0, other_off + post / 2.0] {
            let Some((_, u)) = FaceLine::new(self.center, self.dir, tau).meeting(FaceLine::new(cb.other_center, cb.other_dir, cand)) else {
                return None;
            };
            let less_cornerward = match (cut, cb.geo.end) {
                (None, _) => true,
                (Some((_, prev)), WallEnd::End) => u < prev,
                (Some((_, prev)), WallEnd::Start) => u > prev,
            };
            if less_cornerward {
                cut = Some((cand, u));
            }
        }
        let (cand, _) = cut?;
        let (oo, u_oo) = FaceLine::new(self.center, self.dir, outer_tau).meeting(FaceLine::new(cb.other_center, cb.other_dir, cand))?;
        let (ii, u_ii) = FaceLine::new(self.center, self.dir, inner_tau).meeting(FaceLine::new(cb.other_center, cb.other_dir, cand))?;
        let cornerward = |u: f64| match cb.geo.end {
            WallEnd::End => u > u_far + 1e-9,
            WallEnd::Start => u < u_far - 1e-9,
        };
        if !cornerward(u_oo) || !cornerward(u_ii) || oo.dist(ii) < 1e-9 {
            return None;
        }
        Some([self.at(u_far, outer_tau), oo, ii, self.at(u_far, inner_tau)])
    }

    /// Add a prism over `ring`, `z0` to `z1`, to `material`'s mesh.
    fn push_mitred(&mut self, material: &str, ring: [Vec2; 4], z0: f64, z1: f64) {
        if z1 <= z0 + 1e-9 {
            return;
        }
        let mesh = self.meshes.entry(material.to_string()).or_insert_with(|| Mesh::new(material, self.o.id));
        mesh.push_prism(&ring, z0, z1);
    }

    /// The other window's glass offset for a member on this window's second track, or its
    /// base offset for one on the base track.
    fn other_glass_tau(&self, own_off: f64) -> f64 {
        match self.corner {
            Some(cb) if cb.track != 0.0 && (own_off - (cb.off + cb.track)).abs() < 1e-9 => cb.other_off + cb.other_track,
            Some(cb) => cb.other_off,
            None => 0.0,
        }
    }
}

impl OpeningBoxes<'_> {
    /// The plan point `u` along the wall from the opening's centre and `off` from the wall's centre plane.
    fn at(&self, u: f64, off: f64) -> Vec2 {
        self.center + self.dir * u + self.normal * off
    }

    /// Add the box over `u` (along the wall) and `z`, `depth` thick round `off`, to its material's mesh.
    fn push_box(&mut self, material: &str, u: [f64; 2], off: f64, z: [f64; 2], depth: f64) {
        if depth <= 0.0 {
            return;
        }
        let (a, b) = (self.at(u[0], off), self.at(u[1], off));
        let dir = b - a;
        let len = dir.len();
        if len < 1e-9 || (z[1] - z[0]).abs() < 1e-9 {
            return;
        }
        let d = dir / len;
        let n = Vec2::new(-d.y, d.x);
        let half = depth / 2.0;
        let p0 = a + n * half;
        let p1 = a - n * half;
        let p2 = b - n * half;
        let p3 = b + n * half;
        let id = self.o.id;
        let mesh = self.meshes.entry(material.to_string()).or_insert_with(|| Mesh::new(material, id));
        mesh.push_prism(&[p0, p1, p2, p3], z[0], z[1]);
    }

    /// The frame's jambs, head and sill. A shaped top builds jambs and head in [`shaped_parts`].
    fn push_frame(&mut self, shaped: bool) {
        let (o, wall_t, z0, z1) = (self.o, self.wall_t, self.frame_z0, self.frame_z1);
        let (w, fw, fd) = (o.width, o.frame_width, o.frame_depth);
        let mat = format!("{}-frame", self.kind_prefix);
        if !shaped {
            let jamb_off = band_offset(o.recess - wall_t / 2.0 + fd / 2.0, fd, wall_t);
            // No jamb on the corner's side: between the sill rail and the head rail the
            // corner holds glass and nothing else, and the panes meet there.
            let corner_end = self.corner.as_ref().map(|cb| cb.geo.end);
            if corner_end != Some(WallEnd::Start) {
                self.push_box(&mat, [-w / 2.0 - fw / 2.0, -w / 2.0 + fw / 2.0], jamb_off, [z0, z1], fd);
            }
            if corner_end != Some(WallEnd::End) {
                self.push_box(&mat, [w / 2.0 - fw / 2.0, w / 2.0 + fw / 2.0], jamb_off, [z0, z1], fd);
            }
            let head_off = band_offset(o.recess - wall_t / 2.0 + fd / 2.0, fw, wall_t);
            if let Some(cb) = self.corner {
                let u_far = if cb.geo.end == WallEnd::End { -w / 2.0 } else { w / 2.0 };
                if let Some(ring) = self.mitred_polygon(u_far, head_off, fw / 2.0, cb.other_head_off, cb.other_frame_half) {
                    self.push_mitred(&mat, ring, z1 - fw, z1);
                } else {
                    let (hu0, hu1) = self.corner_end(head_off, -w / 2.0, w / 2.0, true);
                    self.push_box(&mat, [hu0, hu1], head_off, [z1 - fw, z1], fw);
                }
            } else {
                self.push_box(&mat, [-w / 2.0, w / 2.0], head_off, [z1 - fw, z1], fw);
            }
        }
        // No sill under an opening one walks through with no door in it.
        if !open_passage(o) {
            let sill_off = band_offset(o.recess - wall_t / 2.0 + fd / 2.0, fw, wall_t);
            if let Some(cb) = self.corner {
                let u_far = if cb.geo.end == WallEnd::End { -w / 2.0 } else { w / 2.0 };
                if let Some(ring) = self.mitred_polygon(u_far, sill_off, fw / 2.0, cb.other_head_off, cb.other_frame_half) {
                    self.push_mitred(&mat, ring, z0, z0 + fw);
                } else {
                    let (su0, su1) = self.corner_end(sill_off, -w / 2.0, w / 2.0, true);
                    self.push_box(&mat, [su0, su1], sill_off, [z0, z0 + fw], fw);
                }
            } else {
                self.push_box(&mat, [-w / 2.0, w / 2.0], sill_off, [z0, z0 + fw], fw);
            }
        }
    }

    /// The casing, which can be switched off per side: right side is the default, mirror-left is the
    /// opposite side of the wall centre plane.
    fn push_casings(&mut self) {
        let sides = plain_casing_sides(self.o);
        if sides.right {
            let mat = if sides.left { format!("{}-casing-right", self.kind_prefix) } else { format!("{}-casing", self.kind_prefix) };
            self.push_side_casing(false, &mat);
        }
        if sides.left {
            self.push_side_casing(true, &format!("{}-casing-left", self.kind_prefix));
        }
    }

    /// The two upright casings and the head casing on one side of the wall.
    fn push_side_casing(&mut self, left: bool, mat: &str) {
        let (o, wall_t, z0, z1) = (self.o, self.wall_t, self.frame_z0, self.frame_z1);
        let (w, fw, cw, cd) = (o.width, o.frame_width, o.casing_width, o.casing_depth);
        let off_for = |depth: f64| {
            if left {
                band_offset(o.recess + wall_t / 2.0 - depth / 2.0, depth, wall_t)
            } else {
                band_offset(o.recess - wall_t / 2.0 + depth / 2.0, depth, wall_t)
            }
        };
        let side_off = off_for(cd);
        // No upright casing on the corner's side; the head casing ends mitred against
        // the counterpart on the same physical (outside or inside) side.
        let corner_end = self.corner.as_ref().map(|cb| cb.geo.end);
        if corner_end != Some(WallEnd::Start) {
            self.push_box(mat, [-w / 2.0 - fw / 2.0 - cw, -w / 2.0 - fw / 2.0], side_off, [z0, z1], cd);
        }
        if corner_end != Some(WallEnd::End) {
            self.push_box(mat, [w / 2.0 + fw / 2.0, w / 2.0 + fw / 2.0 + cw], side_off, [z0, z1], cd);
        }
        if let Some(cb) = self.corner {
            let other_left = (left == (cb.outer_sign > 0.0)) == (cb.other_outer_sign > 0.0);
            let other_tau = if other_left { cb.other_casing_head_left } else { cb.other_casing_head_right };
            let u_far = if cb.geo.end == WallEnd::End { -w / 2.0 - fw / 2.0 } else { w / 2.0 + fw / 2.0 };
            if let Some(ring) = self.mitred_polygon(u_far, off_for(cw), cw / 2.0, other_tau, cb.other_casing_half) {
                self.push_mitred(mat, ring, z1 - cw, z1);
            } else {
                self.push_box(mat, [-w / 2.0 - fw / 2.0, w / 2.0 + fw / 2.0], off_for(cw), [z1 - cw, z1], cw);
            }
        } else {
            self.push_box(mat, [-w / 2.0 - fw / 2.0, w / 2.0 + fw / 2.0], off_for(cw), [z1 - cw, z1], cw);
        }
    }

    /// Grilles and glass in the wall plane: the bars sit in the same glass plane and are inserted
    /// before the glass mesh so a probe on the glass centre reports the grille.
    fn push_flat_glass(&mut self) {
        let o = self.o;
        let (glass_rect, glass_off) = flat_glass(o, self.wall_t, self.base, self.top);
        // A glass rectangle with a non-finite number or no extent glazes nothing: `sash::build`
        // refuses it and `push_box` rejects a zero-length pane, so a hostile opening does no sash or
        // grille work for it at all rather than walking panels and bars that can only be thrown
        // away. An over-sized frame can invert the fallback rectangle instead of emptying it, and
        // that square fallback still gets the unit's glass.
        let glazable = [glass_rect.u0, glass_rect.u1, glass_rect.z0, glass_rect.z1].iter().all(|v| v.is_finite())
            && (glass_rect.u1 - glass_rect.u0).abs() > 1e-9
            && (glass_rect.z1 - glass_rect.z0).abs() > 1e-9;
        if !glazable {
            return;
        }
        let glass_mat = format!("{}-glass", self.kind_prefix);
        let (glass_u, glass_z) = ([glass_rect.u0, glass_rect.u1], [glass_rect.z0, glass_rect.z1]);
        if matches!(o.kind, OpeningKind::Window) {
            let (sash_boxes, panes) = crate::sash::build(o, &glass_rect, self.kind_prefix, glass_off);
            let sash_boxes = self.corner_sash_boxes(sash_boxes, &panes, glass_off);
            for b in &sash_boxes {
                if self.push_corner_member(b, glass_off) {
                    continue;
                }
                self.push_box(&b.material, [b.u0, b.u1], b.off, [b.z0, b.z1], b.depth);
            }
            // A glass rectangle too small for the sash members (a very narrow window, or an
            // over-sized frame on the square fallback) still gets the unit's glass, so the mesh and
            // [`glass_plane`] agree. At a corner that glass ends mitred against the other pane.
            if !sash_boxes.iter().any(|b| b.material.ends_with("-glass")) {
                let mut mitred = false;
                if let Some(cb) = self.corner {
                    let u_far = if cb.geo.end == WallEnd::End { glass_u[0] } else { glass_u[1] };
                    let ring = if cb.post > 0.0 {
                        self.post_cut_polygon(u_far, glass_off, GLASS_T / 2.0, cb.other_off, cb.post)
                    } else {
                        self.mitred_polygon(u_far, glass_off, GLASS_T / 2.0, cb.other_off, GLASS_T / 2.0)
                    };
                    if let Some(ring) = ring {
                        self.push_mitred(&glass_mat, ring, glass_z[0], glass_z[1]);
                        mitred = true;
                    }
                }
                if !mitred {
                    let (u0, u1) = self.corner_end(glass_off, glass_u[0], glass_u[1], true);
                    self.push_box(&glass_mat, [u0, u1], glass_off, glass_z, GLASS_T);
                }
            }
        } else {
            if o.grille.is_some() {
                let grille_mat = format!("{}-grille", self.kind_prefix);
                for [u0, u1, z0, z1] in grille_bars(o, &glass_rect) {
                    self.push_box(&grille_mat, [u0, u1], glass_off, [z0, z1], 0.02);
                }
            }
            let (u0, u1) = self.corner_end(glass_off, glass_u[0], glass_u[1], true);
            self.push_box(&glass_mat, [u0, u1], glass_off, glass_z, GLASS_T);
        }
        if self.corner.is_some() {
            self.push_corner_post();
        }
    }

    /// The sash boxes of a corner window, with the sash next to the corner on the base track
    /// in a slider: `sash::build` puts the sash nearer the wall's start on the base track and
    /// the next on the inner track, so a corner at the end would leave its pane a track off
    /// the other window's. Hung windows keep both halves on their own tracks.
    fn corner_sash_boxes(&self, mut boxes: Vec<crate::sash::SashBox>, panes: &[crate::sash::SashPane], glass_off: f64) -> Vec<crate::sash::SashBox> {
        let Some(cb) = self.corner else { return boxes };
        if cb.track <= 0.0 {
            return boxes;
        }
        let corner_pane = match cb.geo.end {
            WallEnd::End => panes.iter().max_by(|a, b| a.centre_u.total_cmp(&b.centre_u)),
            WallEnd::Start => panes.iter().min_by(|a, b| a.centre_u.total_cmp(&b.centre_u)),
        };
        let Some(pane) = corner_pane else { return boxes };
        // The panel is the pane grown by a member on each side, as `build_sash` built it.
        let (lo, hi) = (pane.centre_u - pane.width / 2.0 - crate::sash::MEMBER, pane.centre_u + pane.width / 2.0 + crate::sash::MEMBER);
        for b in &mut boxes {
            let centre = (b.u0 + b.u1) / 2.0;
            if centre >= lo - 1e-9 && centre <= hi + 1e-9 && (b.off - (glass_off + cb.track)).abs() < 1e-9 {
                b.off = glass_off;
            }
        }
        boxes
    }

    /// Whether `b` is a corner member built mitred here (`true`), a corner stile dropped
    /// here (`true`), or an ordinary box the caller pushes (`false`).
    fn push_corner_member(&mut self, b: &crate::sash::SashBox, _glass_off: f64) -> bool {
        let Some(cb) = self.corner else { return false };
        let is_end = cb.geo.end == WallEnd::End;
        let is_glass = b.material.ends_with("-glass");
        let is_sash = b.material.ends_with("-sash");
        if is_glass {
            // A corner pane stops a member short of the glass edge; any other pane stops
            // a member short of a panel edge well inside it.
            let corner_pane = if is_end { b.u1 >= self.corner_glass_inset() - 1e-9 } else { b.u0 <= -self.corner_glass_inset() + 1e-9 };
            if !corner_pane {
                return false;
            }
            let u_far = if is_end { b.u0 } else { b.u1 };
            let other_tau = self.other_glass_tau(b.off);
            let ring = if cb.post > 0.0 {
                self.post_cut_polygon(u_far, b.off, GLASS_T / 2.0, other_tau, cb.post)
            } else {
                self.mitred_polygon(u_far, b.off, GLASS_T / 2.0, other_tau, GLASS_T / 2.0)
            };
            return match ring {
                Some(ring) => {
                    self.push_mitred(&b.material, ring, b.z0, b.z1);
                    true
                }
                None => false,
            };
        }
        if !is_sash {
            return false;
        }
        if is_end && (b.u1 - b.u0 - crate::sash::MEMBER).abs() < 1e-9 && b.u1 >= self.corner_glass_inset() - 1e-9 {
            return true; // the corner stile: no stile on the corner's side
        }
        if !is_end && (b.u1 - b.u0 - crate::sash::MEMBER).abs() < 1e-9 && b.u0 <= -self.corner_glass_inset() + 1e-9 {
            return true;
        }
        // A rail of the corner sash (top, bottom or meeting): longer than a member and
        // ending at the glass edge inset by a member. Mullions end well inside it.
        let corner_rail = (b.u1 - b.u0 > crate::sash::MEMBER + 1e-9)
            && if is_end { b.u1 >= self.corner_glass_inset() - 1e-9 } else { b.u0 <= -self.corner_glass_inset() + 1e-9 };
        if corner_rail {
            let u_far = if is_end { b.u0 } else { b.u1 };
            let other_tau = self.other_glass_tau(b.off);
            return match self.mitred_polygon(u_far, b.off, crate::sash::SASH_DEPTH / 2.0, other_tau, crate::sash::SASH_DEPTH / 2.0) {
                Some(ring) => {
                    self.push_mitred(&b.material, ring, b.z0, b.z1);
                    true
                }
                None => false,
            };
        }
        false
    }

    /// The corner-side inset of a sash member from the opening's centre: the glass edge
    /// (`width / 2 - frame_width`) less a member, where the corner pane and rail end.
    fn corner_glass_inset(&self) -> f64 {
        self.o.width / 2.0 - self.o.frame_width - crate::sash::MEMBER
    }

    /// The post at the crossing of the two glass planes, built once by the lower-numbered
    /// window: the parallelogram `post` wide at right angles to each glass plane, between
    /// the sill rail and the head rail. Each pane runs into its face.
    fn push_corner_post(&mut self) {
        let Some(cb) = self.corner else { return };
        if !cb.first || cb.post <= 0.0 {
            return;
        }
        let fw = self.o.frame_width;
        let (z0, z1) = (self.frame_z0 + fw, self.frame_z1 - fw);
        if z1 <= z0 + 1e-9 {
            return;
        }
        let line = |tau: f64| FaceLine::new(self.center, self.dir, tau);
        let other = |tau: f64| FaceLine::new(cb.other_center, cb.other_dir, tau);
        let ring = [
            line(cb.off - cb.post / 2.0).meeting(other(cb.other_off - cb.post / 2.0)),
            line(cb.off + cb.post / 2.0).meeting(other(cb.other_off - cb.post / 2.0)),
            line(cb.off + cb.post / 2.0).meeting(other(cb.other_off + cb.post / 2.0)),
            line(cb.off - cb.post / 2.0).meeting(other(cb.other_off + cb.post / 2.0)),
        ];
        let Some(ring) = ring.into_iter().collect::<Option<Vec<(Vec2, f64)>>>().map(|pts| pts.into_iter().map(|(p, _)| p).collect::<Vec<_>>()) else {
            return;
        };
        if ring.len() != 4 {
            return;
        }
        let mat = format!("{}-post", self.kind_prefix);
        let mesh = self.meshes.entry(mat.clone()).or_insert_with(|| Mesh::new(&mat, self.o.id));
        mesh.push_prism(&ring, z0, z1);
    }

    /// The sectional panels of a garage door's leaf.
    fn garage_leaves(&self) -> Vec<Mesh> {
        let o = self.o;
        let Some(dt) = o.door_type() else { return Vec::new() };
        let leaf_depth = 0.045;
        let leaf_off = band_offset(o.recess - self.wall_t / 2.0 + leaf_depth / 2.0, leaf_depth, self.wall_t);
        let frame = LeafFrame::new(
            Vec3::new(self.center.x + self.normal.x * leaf_off, self.center.y + self.normal.y * leaf_off, self.frame_z0),
            self.dir,
            self.normal,
            o.width,
            self.frame_z1 - self.frame_z0,
            leaf_depth,
        );
        garage_leaf_meshes(&frame, dt.leaf, o.id).into_iter().map(|(_, mesh)| mesh).collect()
    }

    /// The leaves of every opening but a garage door.
    ///
    /// Every leaf box is built by `leaf::leaf_meshes`. A panelled leaf gets its recessed
    /// fields on both faces; every other leaf kind is built as the plain leaf box that
    /// `opening_parts` reports, so probes and solid counts stay unchanged. One call per leaf
    /// box — hinged, dual-swing, pocket, bifold and slider leaves alike — all under the
    /// opening's own leaf material and id. A fixed glazed door keeps its plain stiles and
    /// rails. The leaf's own pane is not taken: the opening builds its glass above.
    fn push_leaves(&mut self) {
        let o = self.o;
        let parts = leaf_parts(o, self.wall_t, self.frame_z0, self.frame_z1);
        let leaf_mat = format!("{}-leaf", self.kind_prefix);
        if o.door_type().is_some_and(|dt| dt.operation == DoorOperation::Fixed) {
            for p in &parts {
                self.push_box(&leaf_mat, [p.u0, p.u1], p.off, [p.z0, p.z1], p.depth);
            }
        } else if o.kind != OpeningKind::Window && has_glass(o) {
            // A glazed, half-glazed or shower leaf is solid only round its glass: stiles and rails
            // (none for a frameless shower leaf) with the pane the opening builds showing through
            // the hole. A whole slab here would hide the pane inside it and block its light.
            let (glass, _) = flat_glass(o, self.wall_t, self.base, self.top);
            let stile = if o.door_type().is_some_and(|dt| dt.operation == DoorOperation::Shower) { 0.0 } else { GLAZED_STILE };
            for p in &parts {
                for (u0, u1, z0, z1) in leaf_around_glass(p, &glass, stile) {
                    self.push_box(&leaf_mat, [u0, u1], p.off, [z0, z1], p.depth);
                }
            }
        } else {
            // Only a panelled leaf changes the wood mesh. A slab keeps the plain leaf box for probes
            // and solid counts; a glazed leaf is built above, round the glass the opening builds.
            let leaf_kind = o.door_type().map_or(LeafKind::None, |dt| match dt.leaf {
                LeafKind::Panelled => LeafKind::Panelled,
                _ => LeafKind::Slab,
            });
            let mut wood = Mesh::new(&leaf_mat, o.id);
            for frame in leaf_frames(self.center, self.dir, self.normal, &parts) {
                for (material, mesh) in crate::leaf::leaf_meshes(&frame, leaf_kind, self.kind_prefix, o.id.0) {
                    if material == leaf_mat {
                        merge_mesh(&mut wood, &mesh);
                    }
                }
            }
            self.meshes.insert(leaf_mat, wood);
        }
    }

    /// The sill boards on the selected sides of the wall.
    fn insert_sills(&mut self) {
        let (o, wall_t) = (self.o, self.wall_t);
        if o.sill_sides.right {
            let mat = if o.sill_sides.left { format!("{}-sill-right", self.kind_prefix) } else { format!("{}-sill", self.kind_prefix) };
            self.insert_sill(band_offset(o.recess - wall_t / 2.0, 0.04, wall_t), mat, false);
        }
        if o.sill_sides.left {
            let mat = format!("{}-sill-left", self.kind_prefix);
            self.insert_sill(band_offset(o.recess + wall_t / 2.0, 0.04, wall_t), mat, true);
        }
    }

    /// One sill board at `off` from the wall's centre plane, `left` when it stands on the
    /// left side. At a corner its end is mitred against the counterpart's board on the
    /// same physical side.
    fn insert_sill(&mut self, off: f64, material: String, left: bool) {
        let (w, fw, sd) = (self.o.width, self.o.frame_width, self.o.sill_depth);
        let sill_bottom = (self.frame_z0 - 0.02).max(self.base);
        if let Some(cb) = self.corner {
            let other_left = (left == (cb.outer_sign > 0.0)) == (cb.other_outer_sign > 0.0);
            let other_tau = if other_left { cb.other_sill_left } else { cb.other_sill_right };
            let u_far = if cb.geo.end == WallEnd::End { -w / 2.0 - fw / 2.0 - sd } else { w / 2.0 + fw / 2.0 + sd };
            if let Some(ring) = self.mitred_polygon(u_far, off, 0.02, other_tau, 0.02) {
                self.push_mitred(&material, ring, sill_bottom, self.frame_z0);
                return;
            }
        }
        let s_a = self.at(-w / 2.0 - fw / 2.0 - sd, off);
        let s_b = self.at(w / 2.0 + fw / 2.0 + sd, off);
        if let Some(mesh) = box_between(s_a, s_b, sill_bottom, self.frame_z0, 0.04, &material, self.o.id) {
            self.meshes.insert(material, mesh);
        }
    }

    /// Header: a lintel from `z0` centred on the wall centre plane, `HEADER_INSET` inside
    /// both wall faces so an elevation hides it behind the wall above the
    /// opening; clipped to stay inside the host wall span.
    fn insert_header(&mut self, z0: f64) {
        let header_h = 0.2;
        let header_top = (z0 + header_h).min(self.top);
        if header_top > z0 + 1e-9 {
            let (w, fw, wall_t) = (self.o.width, self.o.frame_width, self.wall_t);
            let header_depth = if wall_t > 4.0 * HEADER_INSET { wall_t - 2.0 * HEADER_INSET } else { wall_t / 2.0 };
            let header_off = band_offset(0.0, header_depth, wall_t);
            let header_mat = format!("{}-header", self.kind_prefix);
            if let Some(cb) = self.corner {
                if let Some(ring) = self.header_polygon(w, header_off, header_depth / 2.0, cb) {
                    self.push_mitred(&header_mat, ring, z0, header_top);
                    return;
                }
            }
            let (h0, h1) = self.corner_end(header_off, -w / 2.0 - fw, w / 2.0 + fw, true);
            let h_a = self.at(h0, header_off);
            let h_b = self.at(h1, header_off);
            if let Some(mesh) = box_between(h_a, h_b, z0, header_top, header_depth, &header_mat, self.o.id) {
                self.meshes.insert(header_mat, mesh);
            }
        }
    }

    /// The ring of a header at a corner. The lower-numbered header goes over to the other
    /// header's outer face; the other header ends against this header's outer face. The two
    /// share the meeting point of the outer faces and neither overlaps the other.
    fn header_polygon(&self, w: f64, header_off: f64, header_half: f64, cb: CornerBuild) -> Option<[Vec2; 4]> {
        let u_far = if cb.geo.end == WallEnd::End { -w / 2.0 - self.o.frame_width } else { w / 2.0 + self.o.frame_width };
        let (outer_tau, inner_tau) = (header_off + cb.outer_sign * header_half, header_off - cb.outer_sign * header_half);
        let (o_outer, o_inner) =
            (cb.other_header_off + cb.other_outer_sign * cb.other_header_half, cb.other_header_off - cb.other_outer_sign * cb.other_header_half);
        // The first header goes over to the other header's outer face. The other header
        // ends against the first header's face it approaches from: its inner face.
        let cut = if cb.first { o_outer } else { o_inner };
        let cornerward = |u: f64| match cb.geo.end {
            WallEnd::End => u > u_far + 1e-9,
            WallEnd::Start => u < u_far - 1e-9,
        };
        let (p1, u1) = FaceLine::new(self.center, self.dir, outer_tau).meeting(FaceLine::new(cb.other_center, cb.other_dir, cut))?;
        let (p2, u2) = FaceLine::new(self.center, self.dir, inner_tau).meeting(FaceLine::new(cb.other_center, cb.other_dir, cut))?;
        if !cornerward(u1) || !cornerward(u2) || p1.dist(p2) < 1e-9 {
            return None;
        }
        Some([self.at(u_far, outer_tau), p1, p2, self.at(u_far, inner_tau)])
    }
}

/// The sort rank of an opening mesh by its material: the frame, sashes and mullions first, then
/// casing, sill and seat/headboard, grille, glass, leaf, header, and anything else last.
fn part_rank(material: &str) -> u8 {
    match material {
        m if m.ends_with("-frame") || m.contains("-sash") || m.contains("-mullion") => 0,
        m if m.contains("-casing") => 1,
        m if m.contains("-sill") || m.contains("-seat") || m.contains("-headboard") => 2,
        m if m.contains("-grille") => 3,
        m if m.contains("-glass") => 4,
        m if m.contains("-leaf") => 5,
        m if m.contains("-header") => 6,
        _ => 7,
    }
}

/// One [`crate::leaf::LeafFrame`] per [`leaf_parts`] entry: the leaf box `opening_meshes` builds,
/// standing on the leaf's mid-plane at the part's bottom hinge-side corner, on the opening's own
/// axes and with the leaf's own thickness and depth.
fn leaf_frames(center: Vec2, dir: Vec2, normal: Vec2, parts: &[LeafPart]) -> Vec<crate::leaf::LeafFrame> {
    let along = Vec3::new(dir.x, dir.y, 0.0);
    let across = Vec3::new(normal.x, normal.y, 0.0);
    parts
        .iter()
        .map(|p| {
            let corner = center + dir * p.u0 + normal * p.off;
            crate::leaf::LeafFrame::new(Vec3::new(corner.x, corner.y, p.z0), along, across, (p.u1 - p.u0).max(0.0), (p.z1 - p.z0).max(0.0), p.depth)
        })
        .collect()
}

/// Append every vertex and triangle of `src` to `target`, moving `src`'s indices past what `target`
/// already holds. Leaf members are separate closed solids, so they may share one material mesh.
fn merge_mesh(target: &mut Mesh, src: &Mesh) {
    let base = target.positions.len() as u32;
    target.positions.extend_from_slice(&src.positions);
    target.normals.extend_from_slice(&src.normals);
    target.uvs.extend_from_slice(&src.uvs);
    target.indices.extend(src.indices.iter().map(|i| i + base));
}

/// Create a box mesh between two 2D points, from z0 to z1, with given depth.
///
/// Returns `None` for degenerate boxes (zero length or zero height).
fn box_between(a: Vec2, b: Vec2, z0: f64, z1: f64, depth: f64, material: &str, id: ArchId) -> Option<Mesh> {
    let dir = b - a;
    let len = dir.len();
    if len < 1e-9 || (z1 - z0).abs() < 1e-9 {
        return None;
    }
    let d = dir / len;
    let n = Vec2::new(-d.y, d.x);
    let half = depth / 2.0;

    let p0 = a + n * half;
    let p1 = a - n * half;
    let p2 = b - n * half;
    let p3 = b + n * half;

    let mut mesh = Mesh::new(material, id);
    mesh.push_prism(&[p0, p1, p2, p3], z0, z1);
    if mesh.positions.is_empty() { None } else { Some(mesh) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_opening_with_no_door_has_no_sill_bar() {
        use cadcraft_doc::arch::opening_type::{DoorOperation, DoorType, LeafKind};
        let wall = Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), thickness: 0.3, height: 3.3, ..Default::default() };
        let walls: BTreeMap<ArchId, &Wall> = [(wall.id, &wall)].into_iter().collect();
        let floor_bars = |door_type: Option<DoorType>| {
            let o = Opening { door_type, ..Opening::new(wall.id, 2.5, 4.5, 3.0, OpeningKind::Door) };
            let meshes = opening_meshes_with(&walls, &o, Some((0.0, 3.3)), None);
            let frame = meshes.iter().find(|m| m.material == "door-frame").expect("a frame");
            // A point of the frame low down and between the jambs.
            frame.positions.iter().filter(|p| p[2] < 0.2 && (p[0] - 2.5).abs() < 2.25 + 1e-3 && p[2] > 1e-6).count()
        };
        let none = DoorType { operation: DoorOperation::None, leaves: 0, leaf: LeafKind::None, ..DoorType::default() };
        assert!(floor_bars(None) > 0, "a door keeps its sill bar");
        assert_eq!(floor_bars(Some(none)), 0);
    }

    /// The part a probe reports at `p`, in the scene the incremental build makes for `model` — the
    /// path the 3D view, `probe` and the checks all read.
    fn probe_part(model: &ArchModel, p: [f64; 3]) -> Option<String> {
        let (cache, _) = crate::incremental::SceneCache::new(model);
        crate::probe::probe(cache.scene(), cadcraft_geom::Vec3::new(p[0], p[1], p[2])).map(|h| h.part)
    }

    /// A projecting window of `style`: a 2.4 × 1.2 unit at sill 0.9, with the projection, depth,
    /// side angle and sashes taken from the style table's entry for the name and then set on the
    /// opening.
    fn projecting_window(style: &str, depth: f64, side_angle: f64, sashes: u8) -> Opening {
        let from_table = match cadcraft_doc::arch::opening_type::type_for_style(OpeningKind::Window, style, 2.4) {
            Some(cadcraft_doc::arch::OpeningType::Window(w)) => w,
            _ => cadcraft_doc::arch::WindowType::default(),
        };
        let mut o = window_opening();
        o.width = 2.4;
        o.height = 1.2;
        o.sill = 0.9;
        o.style = style.to_string();
        o.window_type = Some(cadcraft_doc::arch::WindowType {
            operation: from_table.operation,
            projection: from_table.projection,
            projection_depth: depth,
            side_angle,
            sashes,
            ..cadcraft_doc::arch::WindowType::default()
        });
        o
    }

    /// A 10 m exterior wall 0.2 m thick running along +x at y = 0, with `o` on it — the shape a
    /// check probes a projection in.
    fn projecting_model(o: &Opening) -> ArchModel {
        let mut model = ArchModel::default();
        model.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.2,
            height: 2.5,
            ..Default::default()
        });
        model.openings.push(o.clone());
        model
    }

    /// A bay, a box and a five-sash bow are built by the real 3D build, not only by the projection
    /// helper: every pane the reported list names is built glass in the model, the seat board is
    /// under the projection 0.3 m out from the wall, and the lean-to roof is over it just above the
    /// head. The wall's own hole stays cut, so each projection keeps its daylight.
    #[test]
    fn projecting_windows_are_built_in_the_model() {
        for (style, depth, side_angle, sashes) in [("bay", 0.6f64, 60.0f64, 3u8), ("box", 0.5, 90.0, 3), ("bow", 0.5, 0.0, 5)] {
            let o = projecting_window(style, depth, side_angle, sashes);
            let model = projecting_model(&o);
            let panes = crate::opening_parts::panes(&model, &o);
            assert!(!panes.is_empty(), "{style}: no panes reported");
            for (k, p) in panes.iter().enumerate() {
                assert_eq!(probe_part(&model, p.centre).as_deref(), Some("glass"), "{style}: pane {k} at {:?} is not built glass", p.centre);
            }
            // The projection stands out on the exterior face, y < 0 for a wall running along +x.
            let (out, head) = (-(model.walls[0].thickness / 2.0 + 0.3), o.sill + o.height);
            assert_eq!(probe_part(&model, [o.offset, out, o.sill - 0.01]).as_deref(), Some("seat"), "{style}: no seat board under the projection");
            let roof_z = head + crate::projecting::ROOF_ABOVE_HEAD + crate::projecting::ROOF_T / 2.0;
            assert_eq!(probe_part(&model, [o.offset, out, roof_z]).as_deref(), Some("roof"), "{style}: no roof over the projection");
        }
    }

    /// A flat window is untouched by the projection branch: its glass stands in the wall's thickness
    /// band, its mesh is built as today, and no projection part — seat board or roof — is made for
    /// it.
    #[test]
    fn flat_window_glass_is_unchanged() {
        let mut o = window_opening();
        o.window_type = Some(cadcraft_doc::arch::WindowType {
            operation: cadcraft_doc::arch::WindowOperation::Casement,
            ..cadcraft_doc::arch::WindowType::default()
        });
        let model = projecting_model(&o);
        let panes = crate::opening_parts::panes(&model, &o);
        assert_eq!(panes.len(), 1, "a flat casement carries one pane");
        let half_t = model.walls[0].thickness / 2.0;
        assert!(panes[0].centre[1].abs() <= half_t, "the pane left the wall band: {}", panes[0].centre[1]);
        assert_eq!(probe_part(&model, panes[0].centre).as_deref(), Some("glass"), "the flat window's glass is built");
        let wm: BTreeMap<ArchId, &Wall> = model.walls.iter().map(|w| (w.id, w)).collect();
        let meshes = opening_meshes(&wm, &o, None);
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "the flat window's glass mesh is built");
        for m in &meshes {
            assert!(!m.material.contains("-seat") && !m.material.contains("-headboard"), "{} is a projection part", m.material);
            assert!(!m.material.starts_with("window-roof"), "{} is a projection roof", m.material);
        }
    }

    #[test]
    fn sash_sorts_with_the_frame_and_seat_with_the_sill() {
        assert_eq!(part_rank("window-sash"), part_rank("window-frame"));
        assert_eq!(part_rank("window-mullion"), part_rank("window-frame"));
        assert_eq!(part_rank("window-seat"), part_rank("window-sill"));
        assert_eq!(part_rank("window-headboard"), part_rank("window-sill"));
        assert!(part_rank("window-frame") < part_rank("window-sill"));
        assert!(part_rank("window-sill") < part_rank("window-glass"));
    }

    /// Every row of [`part_rank`] by name, and the default: a material with no row — a bay window's
    /// roof and its shingles, an unknown part, an empty name, or a bare word without a dash — ranks
    /// with anything else rather than being mistaken for a component it is not.
    #[test]
    fn part_rank_covers_every_row_and_the_default() {
        assert_eq!(part_rank("window-sash"), 0);
        assert_eq!(part_rank("door-sash"), 0);
        assert_eq!(part_rank("garage-sash"), 0);
        assert_eq!(part_rank("window-mullion"), 0);
        assert_eq!(part_rank("window-frame"), 0);
        assert_eq!(part_rank("door-casing-left"), 1);
        assert_eq!(part_rank("window-sill-right"), 2);
        assert_eq!(part_rank("window-seat"), 2);
        assert_eq!(part_rank("window-headboard"), 2);
        assert_eq!(part_rank("door-grille"), 3);
        assert_eq!(part_rank("window-glass"), 4);
        assert_eq!(part_rank("door-leaf"), 5);
        assert_eq!(part_rank("garage-leaf"), 5);
        assert_eq!(part_rank("window-header"), 6);
        for material in ["window-roof", "window-roof-shingles", "roof", "roof-shingles", "no-such-part", "", "sash", "seat", "glass"] {
            assert_eq!(part_rank(material), 7, "{material:?} ranks with anything else");
        }
    }

    /// The meshes an opening emits come out of [`opening_meshes`] in the order the sort and the
    /// garage leaf insert give them, so the emitted list never decreases in [`part_rank`]: the new
    /// parts sit with the frame and the sill, and nothing lands after the header.
    #[test]
    fn emitted_meshes_never_decrease_in_part_rank() {
        let model = wall_model();
        let wm = walls_map(&model);
        let mut shaped = window_opening();
        shaped.top = OpeningTop::Round;
        shaped.grille = Some(Grille { across: 2, down: 2, top_only: false, ..Default::default() });
        let garage = Opening {
            width: 3.0,
            height: 2.2,
            sill: 0.0,
            casing_width: 0.0,
            sill_depth: 0.0,
            style: "garage".to_string(),
            kind: OpeningKind::GarageDoor,
            ..window_opening()
        };
        for (name, o) in [("a square window", &window_opening()), ("a shaped window", &shaped), ("a garage door", &garage)] {
            let meshes = opening_meshes(&wm, o, None);
            assert!(!meshes.is_empty(), "{name} builds no meshes");
            let ranks: Vec<u8> = meshes.iter().map(|m| part_rank(&m.material)).collect();
            for window in ranks.windows(2) {
                assert!(window[0] <= window[1], "{name} sorts rank {} after {}", window[0], window[1]);
            }
        }
    }

    fn wall_model() -> ArchModel {
        let mut model = ArchModel::default();
        model.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.3,
            height: 2.5,
            ..Default::default()
        });
        model
    }

    fn window_opening() -> Opening {
        Opening {
            id: ArchId(100),
            host: ArchId(1),
            offset: 5.0,
            width: 1.2,
            height: 1.5,
            sill: 0.9,
            frame_width: 0.05,
            frame_depth: 0.1,
            casing_width: 0.05,
            casing_depth: 0.02,
            sill_depth: 0.05,
            swing_angle: 0.0,
            style: "window".to_string(),
            recess: 0.0,
            kind: OpeningKind::Window,
            ..Default::default()
        }
    }

    fn door_opening() -> Opening {
        Opening {
            id: ArchId(101),
            host: ArchId(1),
            offset: 5.0,
            width: 0.9,
            height: 2.1,
            sill: 0.0,
            frame_width: 0.05,
            frame_depth: 0.1,
            casing_width: 0.05,
            casing_depth: 0.02,
            sill_depth: 0.0,
            swing_angle: 0.0,
            style: "hinged".to_string(),
            recess: 0.0,
            kind: OpeningKind::Door,
            ..Default::default()
        }
    }

    #[test]
    fn shaped_window_zero_frame_width() {
        let model = wall_model();
        let mut o = window_opening();
        o.top = OpeningTop::Round;
        o.frame_width = 0.0;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_glass = meshes.iter().any(|m| m.material == "window-glass");
        assert!(has_glass, "zero frame width should still produce glass");
    }

    #[test]
    fn shaped_window_zero_casing_width() {
        let model = wall_model();
        let mut o = window_opening();
        o.top = OpeningTop::Round;
        o.casing_width = 0.0;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_casing = meshes.iter().any(|m| m.material.contains("casing"));
        assert!(!has_casing, "zero casing width should not produce casing");
    }

    #[test]
    fn band_offset_with_nan_wall_thickness() {
        let off = band_offset(0.05, 0.02, f64::NAN);
        assert_eq!(off, 0.05, "NaN wall thickness should return the offset unchanged");
    }

    #[test]
    fn band_offset_with_nan_depth() {
        let off = band_offset(0.05, f64::NAN, 0.3);
        assert_eq!(off, 0.05, "NaN depth should return the offset unchanged");
    }

    #[test]
    fn band_offset_with_zero_wall_thickness() {
        // When wall thickness is zero, min > max, so offset is clamped to 0.
        let off = band_offset(0.05, 0.02, 0.0);
        assert_eq!(off, 0.0, "zero wall thickness should clamp to 0");
    }

    #[test]
    fn a_window_produces_frame_glass_and_sill_meshes() {
        let model = wall_model();
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_frame = meshes.iter().any(|m| m.material == "window-frame");
        let has_glass = meshes.iter().any(|m| m.material == "window-glass");
        let has_sill = meshes.iter().any(|m| m.material == "window-sill");
        assert!(has_frame, "missing window-frame mesh");
        assert!(has_glass, "missing window-glass mesh");
        assert!(has_sill, "missing window-sill mesh");
    }

    #[test]
    fn a_hinged_door_produces_a_frame_and_one_leaf() {
        let model = wall_model();
        let o = door_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_frame = meshes.iter().any(|m| m.material == "door-frame");
        let leaf_count = meshes.iter().filter(|m| m.material == "door-leaf").count();
        assert!(has_frame, "missing door-frame mesh");
        assert_eq!(leaf_count, 1, "expected 1 leaf, got {}", leaf_count);
    }

    /// A `fixed` glazed door (the `is_fixed_door` branch) must build glass
    /// (`has_glass("fixed")` is true), a stiled `door-leaf` mesh (four stiles/rails
    /// merged into one material, 4 × 12 = 48 triangles), and a frame, instead of
    /// a plain single-leaf slab. This branch is otherwise untested.
    #[test]
    fn a_fixed_glazed_door_produces_frame_glass_and_stiles() {
        let model = wall_model();
        let mut o = door_opening();
        o.style = "fixed".to_string();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_frame = meshes.iter().any(|m| m.material == "door-frame");
        let has_glass = meshes.iter().any(|m| m.material == "door-glass");
        let leaf = meshes.iter().find(|m| m.material == "door-leaf").expect("fixed door must have a stiled leaf");
        assert!(has_frame, "missing door-frame mesh");
        assert!(has_glass, "fixed glazed door must have a door-glass mesh");
        // Four stiles/rails, each a 4-vertex prism = 12 triangles; merged into one mesh.
        assert_eq!(leaf.triangle_count(), 48, "fixed door stiled leaf should have 48 triangles (4 members), got {}", leaf.triangle_count());
    }

    /// A shaped-top window whose `frame_width` shrinks the glass to a degenerate
    /// polygon must fall back to the square component path (still building a
    /// frame, glass, sill and header) rather than panicking or silently
    /// producing an empty scene.
    #[test]
    fn a_shaped_window_with_over_sized_frame_falls_back_to_square_components() {
        let model = wall_model();
        let mut o = window_opening();
        o.top = OpeningTop::Round;
        // Frame wider than the opening: the finished outline shrinks to < 3 vertices.
        o.frame_width = 0.8;
        o.height = 1.5;
        o.sill = 0.9;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(!meshes.is_empty(), "fallback must still build components");
        assert!(meshes.iter().any(|m| m.material == "window-frame"), "missing window-frame on fallback");
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "missing window-glass on fallback");
        assert!(meshes.iter().any(|m| m.material == "window-header"), "missing window-header on fallback");
        for m in &meshes {
            assert!(!m.positions.is_empty(), "fallback mesh {} is empty", m.material);
        }
    }

    /// The spec's "keep ... manifold meshes" invariant: every component mesh
    /// returned for a window or a door must be a closed 2-manifold, not merely
    /// index-consistent. Previously the existing `opening_meshes_are_manifold`
    /// test only checked index count and bounds, never the real `is_manifold`
    /// edge-sharing check (which welds vertices by position and catches two
    /// prisms in one merged `Mesh` sharing an edge).
    #[test]
    fn all_window_meshes_are_closed_manifolds() {
        let model = wall_model();
        for o in [window_opening(), door_opening()] {
            for m in opening_meshes(&walls_map(&model), &o, None) {
                assert!(m.is_manifold(), "opening component {} is not a closed manifold", m.material);
                assert!(m.triangle_count() > 0, "opening component {} has no triangles", m.material);
            }
        }
    }

    /// Leaves are separate closed solids inside one merged `door-leaf` mesh, so their count is read
    /// from the leaf parts and from the mesh's triangles (each leaf prism is 12), never from the
    /// mesh count.
    fn assert_leaf_solids(o: &Opening, walls: &BTreeMap<ArchId, &Wall>) {
        let parts = leaf_parts(o, 0.3, 0.0, 2.05);
        assert!(!parts.is_empty(), "{} has no leaf", o.style);
        let meshes = opening_meshes(walls, o, None);
        let leaf = meshes.iter().find(|m| m.material == "door-leaf");
        let Some(leaf) = leaf else {
            assert!(parts.is_empty());
            return;
        };
        assert_eq!(leaf.triangle_count(), parts.len() * 12, "{} leaf triangles", o.style);
        for b in parts.windows(2) {
            assert!((b[1].u0 - b[0].u1 - DOOR_LEAF_GAP).abs() < 1e-9, "{} leaf gap", o.style);
        }
    }

    #[test]
    fn a_sliding_door_produces_two_leaves() {
        let model = wall_model();
        let mut o = door_opening();
        o.style = "sliding".to_string();
        if let Some(mut dt) = o.door_type() {
            dt.leaves = 2;
            dt.leaf = LeafKind::Slab;
            o.door_type = Some(dt);
        }
        assert_leaf_solids(&o, &walls_map(&model));
    }

    #[test]
    fn a_double_door_produces_two_leaves() {
        let model = wall_model();
        let mut o = door_opening();
        o.style = "french".to_string();
        if let Some(mut dt) = o.door_type() {
            dt.leaves = 2;
            dt.leaf = LeafKind::Slab;
            o.door_type = Some(dt);
        }
        assert_leaf_solids(&o, &walls_map(&model));
    }

    #[test]
    fn a_recessed_window_sits_off_the_wall_face() {
        let model = wall_model();
        let mut o = window_opening();
        o.recess = 0.05;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(!meshes.is_empty(), "no meshes for recessed window");
        let frame = meshes.iter().find(|m| m.material == "window-frame");
        assert!(frame.is_some(), "missing window-frame");
    }

    #[test]
    fn casing_is_skipped_when_its_width_is_zero() {
        let model = wall_model();
        let mut o = window_opening();
        o.casing_width = 0.0;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_casing = meshes.iter().any(|m| m.material == "window-casing");
        assert!(!has_casing, "casing should be skipped");
    }

    #[test]
    fn glass_uses_the_glass_material() {
        let model = wall_model();
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let glass = meshes.iter().find(|m| m.material == "window-glass");
        assert!(glass.is_some(), "missing window-glass mesh");
    }

    #[test]
    fn opening_meshes_are_manifold() {
        let model = wall_model();
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        for m in &meshes {
            assert_eq!(m.indices.len() % 3, 0, "indices not multiple of 3");
            for &idx in &m.indices {
                assert!(idx < m.positions.len() as u32, "index out of bounds");
            }
        }
    }

    #[test]
    fn opening_meshes_are_empty_for_a_missing_host() {
        let model = wall_model();
        let mut o = window_opening();
        o.host = ArchId(999);
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(meshes.is_empty(), "expected empty for missing host");
    }

    #[test]
    fn a_window_produces_window_glass_meshes() {
        let model = wall_model();
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_window_glass = meshes.iter().any(|m| m.material == "window-glass");
        let has_window_frame = meshes.iter().any(|m| m.material == "window-frame");
        assert!(has_window_glass, "missing window-glass mesh");
        assert!(has_window_frame, "missing window-frame mesh");
    }

    #[test]
    fn a_hinged_door_produces_door_leaf_and_frame() {
        let model = wall_model();
        let o = door_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_door_frame = meshes.iter().any(|m| m.material == "door-frame");
        let has_door_leaf = meshes.iter().any(|m| m.material == "door-leaf");
        assert!(has_door_frame, "missing door-frame mesh");
        assert!(has_door_leaf, "missing door-leaf mesh");
    }

    #[test]
    fn opening_meshes_are_never_empty() {
        let model = wall_model();
        let window = window_opening();
        let door = door_opening();
        let wm = walls_map(&model);
        for o in [&window, &door] {
            let meshes = opening_meshes(&wm, o, None);
            for m in &meshes {
                assert!(!m.positions.is_empty(), "mesh {} has no positions", m.material);
            }
        }
    }

    #[test]
    fn header_stays_inside_the_wall_height() {
        let model = wall_model();
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let wall_height = 2.5;
        for m in &meshes {
            if m.material.contains("header") {
                for p in &m.positions {
                    let z = p[2] as f64;
                    assert!(z <= wall_height + 1e-6, "header exceeds wall height: z={}", z);
                }
            }
        }
    }

    #[test]
    fn the_header_is_inset_from_both_wall_faces() {
        let t = 0.3;
        let model = band_wall(t);
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let header = meshes.iter().find(|m| m.material.contains("header"));
        assert!(header.is_some(), "no header mesh");
        for m in header.into_iter() {
            let lo = m.positions.iter().map(|p| p[1] as f64).fold(f64::MAX, f64::min);
            let hi = m.positions.iter().map(|p| p[1] as f64).fold(f64::MIN, f64::max);
            assert!((lo - (-t / 2.0 + HEADER_INSET)).abs() < 1e-5, "lo {lo}");
            assert!((hi - (t / 2.0 - HEADER_INSET)).abs() < 1e-5, "hi {hi}");
        }
    }

    /// A wall model of a single 10 m long wall, thickness `t`.
    fn band_wall(t: f64) -> ArchModel {
        let mut model = ArchModel::default();
        model.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: t,
            height: 2.5,
            ..Default::default()
        });
        model
    }

    /// One of each opening type on the wall in `model`.
    fn walls_map(model: &ArchModel) -> BTreeMap<ArchId, &Wall> {
        model.walls.iter().map(|w| (w.id, w)).collect()
    }

    fn all_openings(model: &ArchModel) -> Vec<Opening> {
        let base = |style: &str, kind: OpeningKind| Opening {
            id: ArchId(100),
            host: ArchId(1),
            offset: 5.0,
            width: 1.2,
            height: 1.5,
            sill: 0.9,
            frame_width: 0.05,
            frame_depth: 0.1,
            casing_width: 0.05,
            casing_depth: 0.02,
            sill_depth: 0.05,
            swing_angle: 0.0,
            style: style.to_string(),
            recess: 0.0,
            kind,
            ..Default::default()
        };
        vec![
            base("window", OpeningKind::Window),
            base("hinged", OpeningKind::Door),
            base("window", OpeningKind::Window),
            base("garage", OpeningKind::GarageDoor),
        ]
    }

    #[test]
    fn opening_meshes_stay_inside_the_host_wall_thickness() {
        let model = band_wall(0.3);
        let wm = walls_map(&model);
        for o in all_openings(&model) {
            let wall = &model.walls[0];
            let dir = (wall.end - wall.start).normalized();
            let normal = Vec2::new(-dir.y, dir.x);
            let center = wall.start + dir * o.offset;
            let half_t = wall.thickness / 2.0;
            for m in opening_meshes(&wm, &o, None) {
                for p in &m.positions {
                    let n = (Vec2::new(p[0] as f64, p[1] as f64) - center).dot(normal);
                    assert!(n.abs() <= half_t + 1e-6, "vertex {} of {} leaves wall band (n={})", p[0] as f64, m.material, n);
                }
            }
        }
    }

    #[test]
    fn house_with_openings_bounds_match_the_wall_envelope() {
        // 10 m x 8 m floor, walls 0.2 m thick, 2.4 m tall, centre lines at
        // x = 0/10 and y = 0/8.
        let t = 0.2;
        let h = 2.4;
        let mut model = ArchModel::default();
        for (a, b, id) in [((0.0, 0.0), (10.0, 0.0), 1), ((10.0, 0.0), (10.0, 8.0), 2), ((10.0, 8.0), (0.0, 8.0), 3), ((0.0, 8.0), (0.0, 0.0), 4)] {
            model.walls.push(Wall {
                id: ArchId(id),
                start: Vec2::new(a.0, a.1),
                end: Vec2::new(b.0, b.1),
                thickness: t,
                height: h,
                ..Default::default()
            });
        }
        // Hinged door on the south wall, two windows, a garage door.
        let windows = vec![
            Opening {
                id: ArchId(100),
                host: ArchId(1),
                offset: 3.0,
                width: 1.2,
                height: 1.5,
                sill: 0.9,
                frame_width: 0.05,
                frame_depth: 0.1,
                casing_width: 0.05,
                casing_depth: 0.02,
                sill_depth: 0.05,
                swing_angle: 0.0,
                style: "window".to_string(),
                recess: 0.0,
                kind: OpeningKind::Window,
                ..Default::default()
            },
            Opening {
                id: ArchId(101),
                host: ArchId(1),
                offset: 7.0,
                width: 1.0,
                height: 1.2,
                sill: 0.9,
                frame_width: 0.05,
                frame_depth: 0.1,
                casing_width: 0.05,
                casing_depth: 0.02,
                sill_depth: 0.05,
                swing_angle: 0.0,
                style: "window".to_string(),
                recess: 0.0,
                kind: OpeningKind::Window,
                ..Default::default()
            },
            Opening {
                id: ArchId(102),
                host: ArchId(1),
                offset: 5.0,
                width: 0.9,
                height: 2.1,
                sill: 0.0,
                frame_width: 0.05,
                frame_depth: 0.1,
                casing_width: 0.05,
                casing_depth: 0.02,
                sill_depth: 0.0,
                swing_angle: 0.0,
                style: "hinged".to_string(),
                recess: 0.0,
                kind: OpeningKind::Door,
                ..Default::default()
            },
            Opening {
                id: ArchId(103),
                host: ArchId(2),
                offset: 4.0,
                width: 3.0,
                height: 2.2,
                sill: 0.0,
                frame_width: 0.05,
                frame_depth: 0.1,
                casing_width: 0.05,
                casing_depth: 0.02,
                sill_depth: 0.0,
                swing_angle: 0.0,
                style: "garage".to_string(),
                recess: 0.0,
                kind: OpeningKind::GarageDoor,
                ..Default::default()
            },
        ];
        model.openings.clear();
        model.openings.extend(windows.into_iter().map(|o| o));

        // The scene envelope is the union of the wall solids and the
        // opening component meshes; the openings must not push it past the
        // wall outer faces (10.2 x 8.2) or above the wall tops (2.4).
        let expected = Vec3::new(10.2 + 1e-3, 8.2 + 1e-3, h + 1e-3);
        let eps = 1e-3;

        // Wall solid bounds (full extrusion to the host wall height).
        let mut x_min = f64::INFINITY;
        let mut x_max = f64::NEG_INFINITY;
        let mut y_min = f64::INFINITY;
        let mut y_max = f64::NEG_INFINITY;
        let mut z_min = f64::INFINITY;
        let mut z_max = f64::NEG_INFINITY;
        for w in &model.walls {
            let (dx, dy) = (w.end.x - w.start.x, w.end.y - w.start.y);
            let (nx, ny) = (-dy, dx);
            let l = (nx * nx + ny * ny).max(1e-9).sqrt();
            let n = Vec2::new(nx / l, ny / l);
            for s in [w.start, w.end] {
                for (off, p) in [(-w.thickness / 2.0, s.clone()), (w.thickness / 2.0, s)] {
                    let pt = s + n * off;
                    x_min = x_min.min(pt.x);
                    x_max = x_max.max(pt.x);
                    y_min = y_min.min(pt.y);
                    y_max = y_max.max(pt.y);
                }
            }
            z_min = z_min.min(0.0);
            z_max = z_max.max(w.height);
        }

        // Opening component meshes: they must fit inside the wall envelope.
        let wm = walls_map(&model);
        for o in &model.openings {
            for m in opening_meshes(&wm, o, None) {
                for p in &m.positions {
                    x_min = x_min.min(p[0].into());
                    x_max = x_max.max(p[0].into());
                    y_min = y_min.min(p[1].into());
                    y_max = y_max.max(p[1].into());
                    z_min = z_min.min(p[2].into());
                    z_max = z_max.max(p[2].into());
                }
            }
        }

        assert!(x_min >= -t / 2.0 - eps, "scene x_min too low: {}", x_min);
        assert!(x_max - x_min <= expected.x, "scene width too large: {}", x_max - x_min);
        assert!(x_max - x_min >= expected.x - 2.0 * eps, "scene width too small: {}", x_max - x_min);
        assert!(y_min >= -t / 2.0 - eps, "scene y_min too low: {}", y_min);
        assert!(y_max - y_min <= expected.y, "scene depth too large: {}", y_max - y_min);
        assert!(y_max - y_min >= expected.y - 2.0 * eps, "scene depth too small: {}", y_max - y_min);
        assert!((z_max - z_min).abs() <= expected.z, "scene height off: {}", z_max - z_min);
        assert!((z_max - z_min).abs() >= expected.z - 2.0 * eps, "scene height too small: {}", z_max - z_min);
    }

    #[test]
    fn a_window_produces_a_header() {
        let model = wall_model();
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_header = meshes.iter().any(|m| m.material == "window-header");
        assert!(has_header, "missing window-header mesh");
    }

    #[test]
    fn a_door_produces_a_header() {
        let model = wall_model();
        let o = door_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_header = meshes.iter().any(|m| m.material == "door-header");
        assert!(has_header, "missing door-header mesh");
    }

    #[test]
    fn a_thin_wall_header_is_half_thickness() {
        let t = 0.03;
        let model = band_wall(t);
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let header = meshes.iter().find(|m| m.material.contains("header"));
        assert!(header.is_some(), "no header mesh for thin wall");
        for m in header.into_iter() {
            let lo = m.positions.iter().map(|p| p[1] as f64).fold(f64::MAX, f64::min);
            let hi = m.positions.iter().map(|p| p[1] as f64).fold(f64::MIN, f64::max);
            assert!((hi - lo - t / 2.0).abs() < 1e-5, "thin-wall header depth wrong: {} vs {}", hi - lo, t / 2.0);
        }
    }

    #[test]
    fn header_respects_span_top() {
        let model = wall_model();
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, Some((0.0, 2.5)));
        let header = meshes.iter().find(|m| m.material.contains("header"));
        assert!(header.is_some(), "no header mesh with span");
        for m in header.into_iter() {
            for p in &m.positions {
                assert!(p[2] as f64 <= 2.5 + 1e-6, "header exceeds span top: z={}", p[2] as f64);
            }
        }
    }

    #[test]
    fn no_header_when_opening_reaches_wall_top() {
        let model = wall_model();
        let mut o = window_opening();
        o.sill = 0.0;
        o.height = 2.5;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_header = meshes.iter().any(|m| m.material.contains("header"));
        assert!(!has_header, "header should not exist when opening reaches wall top");
    }

    #[test]
    fn header_with_nan_wall_thickness_does_not_panic() {
        let model = band_wall(f64::NAN);
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        for m in &meshes {
            for p in &m.positions {
                let _ = p[0];
            }
        }
    }

    #[test]
    fn header_depth_is_wall_thickness_minus_two_insets() {
        let t = 0.3;
        let model = band_wall(t);
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let header = meshes.iter().find(|m| m.material.contains("header"));
        assert!(header.is_some(), "no header mesh");
        for m in header.into_iter() {
            let lo = m.positions.iter().map(|p| p[1] as f64).fold(f64::MAX, f64::min);
            let hi = m.positions.iter().map(|p| p[1] as f64).fold(f64::MIN, f64::max);
            assert!((hi - lo - (t - 2.0 * HEADER_INSET)).abs() < 1e-5, "header depth wrong: {} vs {}", hi - lo, t - 2.0 * HEADER_INSET);
        }
    }

    #[test]
    fn a_thin_wall_still_produces_meshes() {
        let model = band_wall(0.05);
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(!meshes.is_empty(), "no meshes for thin wall");
    }

    #[test]
    fn openings_handle_nan_dimensions_gracefully() {
        let model = wall_model();
        let mut o = window_opening();
        o.width = f64::NAN;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        for m in &meshes {
            for p in &m.positions {
                let _ = p[0];
            }
        }
    }

    #[test]
    fn a_zero_height_opening_produces_no_degenerate_meshes() {
        let model = wall_model();
        let mut o = window_opening();
        o.height = 0.0;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        for m in &meshes {
            assert!(m.triangle_count() > 0, "mesh {} has no triangles", m.material);
        }
    }

    #[test]
    fn a_span_limits_the_opening_height() {
        let model = wall_model();
        let o = window_opening();
        let meshes = opening_meshes(&walls_map(&model), &o, Some((0.5, 1.5)));
        assert!(!meshes.is_empty(), "no meshes for spanned opening");
        for m in &meshes {
            for p in &m.positions {
                let z = p[2] as f64;
                assert!(z >= 0.5 - 1e-6, "vertex below span base: z={}", z);
                assert!(z <= 1.5 + 1e-6, "vertex above span top: z={}", z);
            }
        }
    }

    #[test]
    fn glass_plane_matches_the_glass_mesh() {
        let model = wall_model();
        let o = window_opening();
        let g = glass_plane(&model, &o).expect("window has glass");
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let glass = meshes.iter().find(|m| m.material == "window-glass").expect("glass mesh");
        let b = glass.bounds();
        assert!(((b.min[0] + b.max[0]) / 2.0 - g.centre.x).abs() < 1e-4);
        assert!(((b.min[1] + b.max[1]) / 2.0 - g.centre.y).abs() < 1e-4);
        assert!((b.min[2] - g.bottom).abs() < 1e-4 && (b.max[2] - g.top).abs() < 1e-4);
        assert!((b.max[0] - b.min[0] - 2.0 * g.half_width).abs() < 1e-4);
        assert_eq!(g.normal, Vec2::new(0.0, 1.0));
        assert_eq!(g.along, Vec2::new(1.0, 0.0));
    }

    #[test]
    fn glass_plane_is_none_for_a_hinged_door_and_a_cased_opening() {
        let model = wall_model();
        assert!(glass_plane(&model, &door_opening()).is_none());
        let cased = Opening { kind: OpeningKind::CasedOpening, style: "cased".into(), ..window_opening() };
        assert!(glass_plane(&model, &cased).is_none());
        let orphan = Opening { host: ArchId(99), ..window_opening() };
        assert!(glass_plane(&model, &orphan).is_none());
    }

    #[test]
    fn has_glass_matches_opening_meshes() {
        let model = wall_model();
        let mut cases = vec![window_opening(), door_opening()];
        for style in ["hinged", "sliding", "bifold", "french", "pocket", "glass-panel"] {
            cases.push(Opening { style: style.into(), ..door_opening() });
        }
        for o in &cases {
            let meshes = opening_meshes(&walls_map(&model), o, None);
            let any = meshes.iter().any(|m| m.material.ends_with("-glass"));
            assert_eq!(has_glass(o), any, "{:?} {}", o.kind, o.style);
        }
    }

    #[test]
    fn a_garage_door_produces_frame_and_leaf() {
        let model = wall_model();
        let o = Opening {
            id: ArchId(102),
            host: ArchId(1),
            offset: 5.0,
            width: 3.0,
            height: 2.2,
            sill: 0.0,
            frame_width: 0.05,
            frame_depth: 0.1,
            casing_width: 0.05,
            casing_depth: 0.02,
            sill_depth: 0.0,
            swing_angle: 0.0,
            style: "garage".to_string(),
            recess: 0.0,
            kind: OpeningKind::GarageDoor,
            ..Default::default()
        };
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_frame = meshes.iter().any(|m| m.material == "garage-frame");
        let has_leaf = meshes.iter().any(|m| m.material == "garage-leaf");
        assert!(has_frame, "missing garage-frame mesh");
        assert!(has_leaf, "missing garage-leaf mesh");
    }

    /// Hostile opening dimensions (NaN/Inf in sill, width, height, recess) must
    /// never leak into emitted vertices: any component whose input carries a
    /// non-finite value is rejected whole (its merged mesh stays empty) or, when
    /// the NaN is clamped away by `band_offset`, emits only finite coordinates.
    /// The material-merge keeps `Mesh::push_prism`'s finite checks as the per-box
    /// guard, so the merged per-material mesh is safe too.
    #[test]
    fn opening_meshes_hostile_dimensions_never_emit_non_finite_vertices() {
        let model = wall_model();
        let wm = walls_map(&model);
        let span = wall_span(&model, &model.walls[0]);

        let hostile = vec![
            {
                let mut o = window_opening();
                o.sill = f64::NAN;
                o
            },
            {
                let mut o = window_opening();
                o.width = f64::NAN;
                o
            },
            {
                let mut o = window_opening();
                o.height = f64::INFINITY;
                o
            },
            {
                let mut o = window_opening();
                o.recess = f64::NAN;
                o
            },
            {
                let mut o = door_opening();
                o.sill = f64::NAN;
                o
            },
            {
                let mut o = door_opening();
                o.width = f64::INFINITY;
                o
            },
        ];

        for o in &hostile {
            for m in opening_meshes(&wm, o, span) {
                for p in &m.positions {
                    assert!(
                        p[0].is_finite() && p[1].is_finite() && p[2].is_finite(),
                        "non-finite vertex emitted for hostile opening kind={:?} style={:?}",
                        o.kind,
                        o.style
                    );
                }
            }
        }
    }

    /// Spec point 2: a `window-sill` mesh is emitted only when `sill_depth > 0`.
    #[test]
    fn a_window_with_zero_sill_depth_produces_no_sill() {
        let model = wall_model();
        let mut o = window_opening();
        o.sill_depth = 0.0;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_sill = meshes.iter().any(|m| m.material.contains("sill"));
        assert!(!has_sill, "window with zero sill_depth should not produce a sill mesh");
    }

    /// Spec point 2: sills are emitted only for windows, never for doors.
    #[test]
    fn a_door_produces_no_sill() {
        let model = wall_model();
        let mut o = door_opening();
        o.sill_depth = 0.05;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_sill = meshes.iter().any(|m| m.material.contains("sill"));
        assert!(!has_sill, "door should not produce a sill mesh even with sill_depth set");
    }

    /// Spec point 3: a `CasedOpening` produces no leaf.
    #[test]
    fn a_cased_opening_produces_no_leaf() {
        let model = wall_model();
        let o = Opening { kind: OpeningKind::CasedOpening, style: "cased".into(), ..window_opening() };
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_leaf = meshes.iter().any(|m| m.material.contains("leaf"));
        assert!(!has_leaf, "cased opening should not produce a leaf mesh");
    }

    /// Spec point 4: an opening taller than its host wall is clamped to the wall height.
    #[test]
    fn a_window_taller_than_its_wall_is_clamped() {
        let model = wall_model();
        let mut o = window_opening();
        o.sill = 1.5;
        o.height = 2.0;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        for m in &meshes {
            for p in &m.positions {
                assert!(p[2] as f64 <= 2.5 + 1e-6, "vertex above wall height: z={}", p[2] as f64);
            }
        }
    }

    /// A window with only the right sill side enabled produces a single `window-sill` mesh.
    #[test]
    fn a_window_with_right_sill_only_produces_one_sill() {
        let model = wall_model();
        let mut o = window_opening();
        o.sill_sides = OpeningSides { left: false, right: true, ..Default::default() };
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let sills: Vec<&Mesh> = meshes.iter().filter(|m| m.material.contains("sill")).collect();
        assert_eq!(sills.len(), 1, "expected 1 sill mesh, got {}", sills.len());
        assert_eq!(sills[0].material, "window-sill", "expected window-sill, got {}", sills[0].material);
    }

    /// A window with only the left sill side enabled produces a single `window-sill-left` mesh.
    #[test]
    fn a_window_with_left_sill_only_produces_one_sill() {
        let model = wall_model();
        let mut o = window_opening();
        o.sill_sides = OpeningSides { left: true, right: false, ..Default::default() };
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let sills: Vec<&Mesh> = meshes.iter().filter(|m| m.material.contains("sill")).collect();
        assert_eq!(sills.len(), 1, "expected 1 sill mesh, got {}", sills.len());
        assert_eq!(sills[0].material, "window-sill-left", "expected window-sill-left, got {}", sills[0].material);
    }

    /// A window with both sill sides enabled produces two sill meshes.
    #[test]
    fn a_window_with_both_sill_sides_produces_two_sills() {
        let model = wall_model();
        let mut o = window_opening();
        o.sill_sides = OpeningSides { left: true, right: true, ..Default::default() };
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let sills: Vec<&Mesh> = meshes.iter().filter(|m| m.material.contains("sill")).collect();
        assert_eq!(sills.len(), 2, "expected 2 sill meshes, got {}", sills.len());
        let has_right = sills.iter().any(|m| m.material == "window-sill-right");
        let has_left = sills.iter().any(|m| m.material == "window-sill-left");
        assert!(has_right, "missing window-sill-right");
        assert!(has_left, "missing window-sill-left");
    }

    /// A window with only right casing enabled produces a single `window-casing` mesh.
    #[test]
    fn a_window_with_right_casing_only_produces_one_casing() {
        let model = wall_model();
        let mut o = window_opening();
        o.casing_sides = OpeningSides { left: false, right: true, ..Default::default() };
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let casings: Vec<&Mesh> = meshes.iter().filter(|m| m.material.contains("casing")).collect();
        assert_eq!(casings.len(), 1, "expected 1 casing mesh, got {}", casings.len());
        assert_eq!(casings[0].material, "window-casing", "expected window-casing, got {}", casings[0].material);
    }

    /// A window with only left casing enabled produces a single `window-casing-left` mesh.
    #[test]
    fn a_window_with_left_casing_only_produces_one_casing() {
        let model = wall_model();
        let mut o = window_opening();
        o.casing_sides = OpeningSides { left: true, right: false, ..Default::default() };
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let casings: Vec<&Mesh> = meshes.iter().filter(|m| m.material.contains("casing")).collect();
        assert_eq!(casings.len(), 1, "expected 1 casing mesh, got {}", casings.len());
        assert_eq!(casings[0].material, "window-casing-left", "expected window-casing-left, got {}", casings[0].material);
    }

    /// A window with both casing sides enabled produces two casing meshes.
    #[test]
    fn a_window_with_both_casing_sides_produces_two_casings() {
        let model = wall_model();
        let mut o = window_opening();
        o.casing_sides = OpeningSides { left: true, right: true, ..Default::default() };
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let casings: Vec<&Mesh> = meshes.iter().filter(|m| m.material.contains("casing")).collect();
        assert_eq!(casings.len(), 2, "expected 2 casing meshes, got {}", casings.len());
        let has_right = casings.iter().any(|m| m.material == "window-casing-right");
        let has_left = casings.iter().any(|m| m.material == "window-casing-left");
        assert!(has_right, "missing window-casing-right");
        assert!(has_left, "missing window-casing-left");
    }

    /// A grille with top_only=true produces bars only in the upper half of the glass.
    #[test]
    fn a_grille_with_top_only_produces_bars_in_upper_half() {
        let model = wall_model();
        let mut o = window_opening();
        o.grille = Some(Grille { across: 2, down: 2, top_only: true, ..Default::default() });
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let grille = meshes.iter().find(|m| m.material == "window-grille");
        assert!(grille.is_some(), "missing window-grille mesh");
        let g = grille.unwrap();
        // All grille vertices should be in the upper half of the glass
        let glass = meshes.iter().find(|m| m.material == "window-glass").unwrap();
        let g_min_z = glass.positions.iter().map(|p| p[2] as f64).fold(f64::MAX, f64::min);
        let g_max_z = glass.positions.iter().map(|p| p[2] as f64).fold(f64::MIN, f64::max);
        let mid_z = (g_min_z + g_max_z) / 2.0;
        for p in &g.positions {
            assert!(p[2] as f64 >= mid_z - 1e-6, "grille vertex below mid-height: z={}", p[2] as f64);
        }
    }

    /// A window at the start of the wall (offset 0) still produces all components.
    #[test]
    fn a_window_at_wall_start_produces_all_components() {
        let model = wall_model();
        let mut o = window_opening();
        o.offset = 0.0;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(meshes.iter().any(|m| m.material == "window-frame"), "missing window-frame");
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "missing window-glass");
        assert!(meshes.iter().any(|m| m.material == "window-sill"), "missing window-sill");
        assert!(meshes.iter().any(|m| m.material == "window-header"), "missing window-header");
    }

    /// A window at the end of the wall (offset = wall length) still produces all components.
    #[test]
    fn a_window_at_wall_end_produces_all_components() {
        let model = wall_model();
        let mut o = window_opening();
        o.offset = 10.0;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(meshes.iter().any(|m| m.material == "window-frame"), "missing window-frame");
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "missing window-glass");
        assert!(meshes.iter().any(|m| m.material == "window-sill"), "missing window-sill");
        assert!(meshes.iter().any(|m| m.material == "window-header"), "missing window-header");
    }

    /// A very narrow window (width just above 2*frame_width) still produces glass.
    #[test]
    fn a_very_narrow_window_still_produces_glass() {
        let model = wall_model();
        let mut o = window_opening();
        o.width = 0.11; // Just above 2 * 0.05 frame_width
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "missing window-glass for narrow window");
    }

    /// A window with frame_width equal to half the width produces zero-width glass (no glass mesh).
    #[test]
    fn a_window_with_frame_width_half_width_produces_no_glass() {
        let model = wall_model();
        let mut o = window_opening();
        o.width = 0.10;
        o.frame_width = 0.05;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let has_glass = meshes.iter().any(|m| m.material == "window-glass");
        assert!(!has_glass, "window with zero-width glass should not produce a glass mesh");
    }

    /// All opening component meshes are closed manifolds (regression: merged meshes must weld).
    #[test]
    fn all_door_meshes_are_closed_manifolds() {
        let model = wall_model();
        for o in [door_opening()] {
            for m in opening_meshes(&walls_map(&model), &o, None) {
                assert!(m.is_manifold(), "door component {} is not a closed manifold", m.material);
                assert!(m.triangle_count() > 0, "door component {} has no triangles", m.material);
            }
        }
    }

    /// Opening meshes are deterministic across multiple calls.
    #[test]
    fn opening_meshes_are_deterministic() {
        let model = wall_model();
        let o = window_opening();
        let wm = walls_map(&model);
        let m1 = opening_meshes(&wm, &o, None);
        let m2 = opening_meshes(&wm, &o, None);
        assert_eq!(m1.len(), m2.len(), "mesh count differs between calls");
        for (a, b) in m1.iter().zip(m2.iter()) {
            assert_eq!(a.material, b.material);
            assert_eq!(a.positions, b.positions);
            assert_eq!(a.normals, b.normals);
            assert_eq!(a.uvs, b.uvs);
            assert_eq!(a.indices, b.indices);
        }
    }

    /// A one-by-one grille has no bars, the lites stop at [`MAX_GRILLE_LITES`](cadcraft_doc::arch::MAX_GRILLE_LITES),
    /// every bar stays inside the glass rectangle it was given, and a non-finite one gives nothing.
    #[test]
    fn grille_bars_stay_inside_the_glass_and_stop_at_the_lite_cap() {
        let glass = GlassRect::new(-0.5, 0.5, 1.0, 2.0);
        let mut o = window_opening();
        o.grille = Some(Grille { across: 1, down: 1, top_only: false, ..Default::default() });
        assert!(grille_bars(&o, &glass).is_empty(), "1 x 1 has no bars");

        o.grille = Some(Grille { across: cadcraft_doc::arch::MAX_GRILLE_LITES + 5, down: 2, top_only: false, ..Default::default() });
        let bars = grille_bars(&o, &glass);
        assert!(!bars.is_empty());
        for [u0, u1, z0, z1] in &bars {
            assert!(
                *u0 >= glass.u0 - 1e-12 && *u1 <= glass.u1 + 1e-12 && *z0 >= glass.z0 - 1e-12 && *z1 <= glass.z1 + 1e-12,
                "a bar left the glass: {bars:?}"
            );
        }
        // The cap is in lites, so an enormous `across` is clamped rather than looping.
        assert_eq!(bars.len(), grille_bars(&o, &glass).len());

        o.grille = Some(Grille { across: 3, down: 3, top_only: false, ..Default::default() });
        assert!(grille_bars(&o, &GlassRect::new(f64::NAN, 0.5, 1.0, 2.0)).is_empty());
        assert!(grille_bars(&o, &GlassRect::new(-0.5, 0.5, f64::INFINITY, 2.0)).is_empty());
    }

    /// [`glass_plane`] answers only where [`opening_meshes`] would build a real glass box: a
    /// zero-length host wall has no direction, and a non-finite sill or offset would put a
    /// non-finite centre in the plane, so both give `None` rather than a poisoned plane.
    #[test]
    fn glass_plane_is_none_for_a_degenerate_host_and_a_non_finite_offset() {
        let mut collapsed = ArchModel::default();
        collapsed.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(0.0, 0.0),
            thickness: 0.3,
            height: 2.5,
            ..Default::default()
        });
        assert!(glass_plane(&collapsed, &window_opening()).is_none(), "a point-length wall has no glass plane");
        assert!(glass_plane(&collapsed, &door_opening()).is_none());

        let model = wall_model();
        let mut nan_sill = window_opening();
        nan_sill.sill = f64::NAN;
        assert!(glass_plane(&model, &nan_sill).is_none(), "a non-finite sill has no glass plane");
        let mut far_offset = window_opening();
        far_offset.offset = f64::INFINITY;
        assert!(glass_plane(&model, &far_offset).is_none(), "a non-finite offset has no glass plane");

        // The sane window of this fixture still answers, with a plane inside the wall band.
        let good = glass_plane(&model, &window_opening()).expect("the fixture window has glass");
        assert!(good.centre.x.is_finite() && good.centre.y.is_finite() && good.centre.z.is_finite());
        assert!(good.centre.y.abs() <= 0.3 / 2.0 + 1e-9, "the pane left the wall band: {}", good.centre.y);
    }

    /// A pane with a non-finite or non-positive width, height or frame gives no plane, so a pick
    /// aimed through it can never divide by a zero or a NaN half-width.
    #[test]
    fn glass_plane_is_none_for_a_pane_nobody_can_draw() {
        let model = wall_model();
        let cases = [
            ("non-finite width", Opening { width: f64::NAN, ..window_opening() }),
            ("infinite width", Opening { width: f64::INFINITY, ..window_opening() }),
            ("zero width", Opening { width: 0.0, ..window_opening() }),
            ("non-finite sill", Opening { sill: f64::NAN, ..window_opening() }),
            ("non-finite height", Opening { height: f64::INFINITY, ..window_opening() }),
            ("frame wider than the unit", Opening { width: 0.08, ..window_opening() }),
        ];
        for (name, o) in &cases {
            assert!(glass_plane(&model, o).is_none(), "{name} must answer no plane");
        }
    }

    /// A shaped-top window's glass is a profile prism, so every component it builds must be a closed
    /// solid like the square ones: a shrunk outline that kept a repeated point would weld a
    /// zero-area face onto an edge and leave the glass unprobeable.
    #[test]
    fn a_shaped_window_builds_closed_component_meshes() {
        let model = wall_model();
        let mut o = window_opening();
        o.top = OpeningTop::Round;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(!meshes.is_empty(), "a round-top window builds components");
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "the shaped glass is built");
        for m in &meshes {
            assert!(!m.positions.is_empty(), "shaped component {} is empty", m.material);
            assert!(m.is_manifold(), "shaped component {} is not a closed manifold", m.material);
            assert!(m.triangle_count() > 0, "shaped component {} has no triangles", m.material);
        }
    }

    /// [`clean_ring`] drops a point that repeats its neighbour and a closing point that repeats the
    /// first, and gives an empty ring back empty rather than looping.
    #[test]
    fn clean_ring_drops_repeated_and_closing_points() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 0.0)];
        assert_eq!(
            clean_ring(&ring, 1e-9),
            vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)],
            "the repeated middle point and the closing point go"
        );
        assert!(clean_ring(&[], 1e-9).is_empty(), "an empty ring stays empty");
        assert_eq!(clean_ring(&[Vec2::new(0.0, 0.0)], 1e-9).len(), 1, "a single point is kept as it came");
    }

    /// A garage-door opening on the fixture wall: `width` across, `height` tall, no casing or sill.
    fn garage_opening(id: u32, width: f64, height: f64) -> Opening {
        Opening {
            id: ArchId(id),
            host: ArchId(1),
            offset: 5.0,
            width,
            height,
            sill: 0.0,
            frame_width: 0.05,
            frame_depth: 0.1,
            casing_width: 0.0,
            casing_depth: 0.0,
            sill_depth: 0.0,
            style: "garage".to_string(),
            kind: OpeningKind::GarageDoor,
            ..Default::default()
        }
    }

    /// The phase-31 leaf builder is what the garage branch calls: a sectional leaf kind gives four
    /// closed section prisms under one `garage-leaf` material (48 triangles), a one-piece kind one
    /// panel (12), and every vertex of either stays inside the host wall's thickness band.
    #[test]
    fn a_garage_door_leaf_follows_the_sectional_builder() {
        let model = wall_model();
        let wm = walls_map(&model);
        let wall = &model.walls[0];
        let dir = (wall.end - wall.start).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        let center = wall.start + dir * 5.0;
        let half_t = wall.thickness / 2.0;

        let mut sectional = garage_opening(104, 3.0, 2.2);
        let mut dt = sectional.door_type().expect("a garage door carries a door type");
        dt.leaf = LeafKind::HalfGlazed;
        sectional.door_type = Some(dt);
        let meshes = opening_meshes(&wm, &sectional, None);
        let sections: Vec<&Mesh> = meshes.iter().filter(|m| m.material == "garage-leaf").collect();
        assert_eq!(sections.len(), 4, "a sectional leaf is four sections, got {}", sections.len());
        assert_eq!(sections.iter().map(|m| m.triangle_count()).sum::<usize>(), 4 * 12, "sectional leaf triangles");

        let mut panel = garage_opening(104, 3.0, 2.2);
        let mut one = panel.door_type().expect("a garage door carries a door type");
        one.leaf = LeafKind::Glazed;
        panel.door_type = Some(one);
        let meshes = opening_meshes(&wm, &panel, None);
        let leaf: Vec<&Mesh> = meshes.iter().filter(|m| m.material == "garage-leaf").collect();
        assert_eq!(leaf.len(), 1, "a one-piece leaf is one panel, got {}", leaf.len());
        assert_eq!(leaf[0].triangle_count(), 12, "one-piece leaf triangles");

        for m in sections.iter().chain(leaf.iter()) {
            for p in &m.positions {
                let n = (Vec2::new(p[0] as f64, p[1] as f64) - center).dot(normal);
                assert!(n.abs() <= half_t + 1e-6, "garage leaf vertex {} left the wall band", n);
            }
        }
    }

    /// A garage door taller than its host wall is clamped to the wall top and still gives finite
    /// in-band components; a hostile width or height never emits a non-finite vertex.
    #[test]
    fn a_garage_door_with_hostile_leaf_dimensions_stays_safe() {
        let model = band_wall(0.3);
        let wm = walls_map(&model);
        let wall = &model.walls[0];
        let dir = (wall.end - wall.start).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        let center = wall.start + dir * 5.0;
        let half_t = wall.thickness / 2.0;
        let hostile = [
            garage_opening(105, 3.0, 6.0),
            Opening { width: f64::NAN, ..garage_opening(105, 3.0, 6.0) },
            Opening { width: f64::INFINITY, ..garage_opening(105, 3.0, 6.0) },
            Opening { height: f64::INFINITY, ..garage_opening(105, 3.0, 6.0) },
        ];
        for o in &hostile {
            for m in opening_meshes(&wm, o, None) {
                assert!(!m.positions.is_empty(), "mesh {} is empty", m.material);
                for p in &m.positions {
                    assert!(p[0].is_finite() && p[1].is_finite() && p[2].is_finite(), "non-finite vertex in {}", m.material);
                    let n = (Vec2::new(p[0] as f64, p[1] as f64) - center).dot(normal);
                    assert!(n.abs() <= half_t + 1e-6, "vertex of {} leaves the wall band (n={})", m.material, n);
                }
            }
        }
    }

    /// The door leaf box `opening_meshes` builds for `o`, as `(x0, x1, y0, y1, z0, z1)`, from the
    /// same leaf parts, offsets and axes the meshes are built from.
    fn leaf_box(o: &Opening) -> Option<[f64; 6]> {
        let model = wall_model();
        let wall = &model.walls[0];
        let dir = (wall.end - wall.start).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        let center = wall.start + dir * o.offset;
        let part = leaf_parts(o, wall.thickness, o.sill, (o.sill + o.height).min(wall.height)).into_iter().next()?;
        let a = center + dir * part.u0 + normal * (part.off - part.depth / 2.0);
        let b = center + dir * part.u1 + normal * (part.off + part.depth / 2.0);
        Some([a.x.min(b.x), a.x.max(b.x), a.y.min(b.y), a.y.max(b.y), part.z0, part.z1])
    }

    /// The heights at which a ray straight up (along +y) from `from` through (`x`, `z`) crosses a
    /// triangle of `mesh`. The origin stands below the whole scene, so the parity of the crossings
    /// below a point is read from outside every solid.
    fn ray_heights(mesh: &Mesh, x: f64, z: f64) -> Vec<f64> {
        let at = |k: usize| {
            let v = mesh.positions[k];
            [v[0] as f64, v[1] as f64, v[2] as f64]
        };
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let from = -1.0e3;
        let d = [0.0f64, 1.0, 0.0];
        let mut out = Vec::new();
        for tri in mesh.indices.chunks(3) {
            let (a, b, c) = (at(tri[0] as usize), at(tri[1] as usize), at(tri[2] as usize));
            let (e1, e2) = (sub(b, a), sub(c, a));
            let pv = cross(d, e2);
            let det = dot(e1, pv);
            if det.abs() < 1e-12 {
                continue;
            }
            let tv = sub([x, from, z], a);
            let u = dot(tv, pv) / det;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let qv = cross(tv, e1);
            let v = dot(d, qv) / det;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            // `t` is measured along the ray from its own origin, so the crossing height is the
            // origin's plus `t`, never a triangle vertex's y.
            out.push(from + dot(e2, qv) / det);
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    /// Whether a point stands in leaf material: a closed solid is entered and left the same number
    /// of times, so an odd count of crossings below the point reads as material.
    fn in_leaf(mesh: &Mesh, point: [f64; 3]) -> bool {
        in_mesh(mesh, point)
    }

    /// Whether a point stands in the material of any closed solid mesh: a solid is entered and left
    /// the same number of times, so an odd count of crossings below the point reads as material.
    fn in_mesh(mesh: &Mesh, point: [f64; 3]) -> bool {
        ray_heights(mesh, point[0], point[2]).iter().filter(|h| **h < point[1]).count() % 2 == 1
    }

    /// The probe points over the middle 80 % across and 90 % up of the leaf box `b`, standing
    /// 3 mm inside each face.
    fn leaf_probe_points(b: [f64; 6]) -> Vec<[f64; 3]> {
        let inset = 0.003;
        let (x0, x1, y0, y1, z0, z1) = (b[0], b[1], b[2], b[3], b[4], b[5]);
        let mut out = Vec::new();
        for face in [y0 + inset, y1 - inset] {
            for i in 0..9 {
                let x = x0 + (x1 - x0) * 0.1 + (x1 - x0) * 0.8 * ((i as f64 + 0.5) / 9.0);
                for j in 0..15 {
                    let z = z0 + (z1 - z0) * 0.05 + (z1 - z0) * 0.9 * ((j as f64 + 0.5) / 15.0);
                    out.push([x, face, z]);
                }
            }
        }
        out
    }

    /// The leaf mesh `opening_meshes` builds for `o`, and the probe points over its leaf box.
    fn leaf_probe(o: &Opening) -> (Vec<[f64; 3]>, Mesh) {
        let model = wall_model();
        let b = match leaf_box(o) {
            Some(b) => b,
            None => {
                assert!(opening_meshes(&walls_map(&model), o, None).is_empty() == false, "the opening builds components");
                return (Vec::new(), Mesh::new("door-leaf", o.id));
            }
        };
        let meshes = opening_meshes(&walls_map(&model), o, None);
        let leaf = meshes.iter().find(|m| m.material == "door-leaf");
        assert!(leaf.is_some(), "the door builds a door-leaf mesh");
        let mesh = match leaf {
            Some(m) => m.clone(),
            None => return (leaf_probe_points(b), Mesh::new("door-leaf", o.id)),
        };
        (leaf_probe_points(b), mesh)
    }

    /// A hinged panelled door's leaf, built in the model, is not flat: over the middle of the leaf,
    /// 3 mm inside either face, the probe finds both leaf and empty points, because the panel
    /// fields sit recessed from both faces alike.
    #[test]
    fn panelled_door_leaf_in_the_model_has_recessed_fields() {
        let mut o = door_opening();
        o.style = "hinged".to_string();
        if let Some(mut dt) = o.door_type() {
            dt.leaf = LeafKind::Panelled;
            o.door_type = Some(dt);
        }
        let (points, leaf) = leaf_probe(&o);
        assert!(!points.is_empty(), "the leaf box gives no probe points");
        let (solid, empty) = points.iter().fold((0usize, 0usize), |(s, e), p| if in_leaf(&leaf, *p) { (s + 1, e) } else { (s, e + 1) });
        assert!(solid >= 14, "only {solid} of {} points hit leaf", points.len());
        assert!(empty >= 14, "only {empty} of {} points missed leaf", points.len());
    }

    /// A slab door's leaf is one closed box: every probe point 3 mm inside either face stands in
    /// leaf, and none is empty.
    #[test]
    fn slab_door_leaf_in_the_model_is_solid() {
        let mut o = door_opening();
        o.style = "hinged".to_string();
        if let Some(mut dt) = o.door_type() {
            dt.leaf = LeafKind::Slab;
            o.door_type = Some(dt);
        }
        let (points, leaf) = leaf_probe(&o);
        assert_eq!(points.len(), 270, "9 by 15 points on each face");
        assert!(points.iter().all(|p| in_leaf(&leaf, *p)), "a slab leaf is solid at every probe point");
    }

    /// A hinged half-glazed door is glazed over its upper half only: five points down the leaf's
    /// centre line in the lower half stand in leaf and never in glass, the pane's own centre stands
    /// in glass, and the pane starts at or above the leaf's mid-height.
    #[test]
    fn half_glazed_door_has_no_glass_in_its_lower_half() {
        let model = wall_model();
        let wm = walls_map(&model);
        let mut o = door_opening();
        o.style = "hinged".to_string();
        if let Some(mut dt) = o.door_type() {
            dt.leaf = LeafKind::HalfGlazed;
            o.door_type = Some(dt);
        }
        assert!(half_glazed(&o), "a half-glazed door is half glazed");
        let meshes = opening_meshes(&wm, &o, None);
        let leaf = meshes.iter().find(|m| m.material == "door-leaf").expect("a half-glazed door keeps its leaf");
        let glass = meshes.iter().find(|m| m.material == "door-glass").expect("a half-glazed door keeps its pane");
        let lb = leaf.bounds();
        let gb = glass.bounds();
        let mid = (lb.min[2] + lb.max[2]) / 2.0;
        let (lx, ly) = ((lb.min[0] + lb.max[0]) / 2.0, (lb.min[1] + lb.max[1]) / 2.0);
        for i in 0..5 {
            let z = lb.min[2] + (mid - lb.min[2]) * ((i as f64 + 0.5) / 5.0);
            let p = [lx, ly, z];
            assert!(in_mesh(leaf, p), "lower-half point at z={z} is not in the leaf");
            assert!(!in_mesh(glass, p), "lower-half point at z={z} is in the glass");
        }
        // Mesh vertices are stored as f32, so a built height reads about 5e-8 off the exact one; the
        // pane starts exactly at the leaf's mid-height, so the bound is a hundred times that.
        assert!(gb.min[2] >= mid - 1e-4, "the pane starts below the leaf's mid-height: {}", gb.min[2]);
        // The pane is probed away from the diagonals of its own faces: a ray that lands exactly on
        // the shared edge of a quad's two triangles is counted by both of them, and the crossing
        // parity would then read a point standing well inside the pane as empty. Every point below
        // is strictly inside the pane and off both diagonals.
        let pane_point = |across: f64, up: f64| {
            [gb.min[0] + (gb.max[0] - gb.min[0]) * across, (gb.min[1] + gb.max[1]) / 2.0, gb.min[2] + (gb.max[2] - gb.min[2]) * up]
        };
        for (across, up) in [(0.5f64, 0.25f64), (0.5f64, 0.75f64), (0.3f64, 0.6f64)] {
            assert!(in_mesh(glass, pane_point(across, up)), "the pane is not glass at {across} across and {up} up");
        }
        let plane = glass_plane(&model, &o).expect("a half-glazed door has a glass plane");
        assert!((plane.bottom - gb.min[2]).abs() < 1e-4, "the plane's bottom is not the pane's: {}", plane.bottom);
        assert!((plane.top - gb.max[2]).abs() < 1e-4, "the plane's top is not the pane's: {}", plane.top);
    }

    /// A fully glazed door is unchanged: its pane covers the leaf's whole height, and a point at a
    /// quarter of that height still stands in glass.
    #[test]
    fn glazed_door_glass_is_unchanged() {
        let model = wall_model();
        let wm = walls_map(&model);
        let mut o = door_opening();
        o.style = "hinged".to_string();
        if let Some(mut dt) = o.door_type() {
            dt.leaf = LeafKind::Glazed;
            o.door_type = Some(dt);
        }
        assert!(!half_glazed(&o), "a fully glazed door is not half glazed");
        let meshes = opening_meshes(&wm, &o, None);
        let leaf = meshes.iter().find(|m| m.material == "door-leaf").expect("a glazed door keeps its leaf");
        let glass = meshes.iter().find(|m| m.material == "door-glass").expect("a glazed door keeps its pane");
        let (lb, gb) = (leaf.bounds(), glass.bounds());
        assert!((gb.min[2] - lb.min[2]).abs() < 1e-9, "the pane's bottom moved: {}", gb.min[2]);
        assert!((gb.max[2] - lb.max[2]).abs() < 1e-9, "the pane's top moved: {}", gb.max[2]);
        let z = lb.min[2] + (lb.max[2] - lb.min[2]) * 0.25;
        let p = [(gb.min[0] + gb.max[0]) / 2.0, (gb.min[1] + gb.max[1]) / 2.0, z];
        assert!(in_mesh(glass, p), "a quarter of the way up a glazed door is no longer glass");
    }

    /// The glass of a hinged glazed or half-glazed door stands inside its leaf, on the leaf's
    /// mid-plane, so the leaf's lower half and its pane share one plane: at the pane's own depth a
    /// half-glazed door is glass above its middle and leaf below it. `glass_plane` and the pane list
    /// read the same offset. A sliding door's glass stays off its leaves, and a window's where it was.
    #[test]
    fn door_glass_stands_in_its_leaf_plane() {
        let model = wall_model();
        let wall = &model.walls[0];
        let dir = (wall.end - wall.start).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        for leaf in [LeafKind::Glazed, LeafKind::HalfGlazed] {
            let o = leaf_kind_door(leaf);
            let part = leaf_parts(&o, wall.thickness, o.sill, (o.sill + o.height).min(wall.height))
                .into_iter()
                .next()
                .expect("a hinged door has one leaf part");
            let meshes = opening_meshes(&walls_map(&model), &o, None);
            let glass = meshes.iter().find(|m| m.material == "door-glass").expect("the door builds its pane");
            let wood = meshes.iter().find(|m| m.material == "door-leaf").expect("the door builds its leaf");
            let mid = wall.start + dir * o.offset;
            let depth_of = |p: &[f32; 3]| (Vec2::new(p[0] as f64, p[1] as f64) - mid).dot(normal);
            for p in &glass.positions {
                let d = depth_of(p) - part.off;
                assert!(d.abs() <= part.depth / 2.0 + 1e-6, "{leaf:?}: a glass vertex is {d} m off the leaf's mid-plane");
            }
            let plane = glass_plane(&model, &o).expect("a glazed door has a glass plane");
            let plane_off = (Vec2::new(plane.centre.x, plane.centre.y) - mid).dot(normal);
            assert!((plane_off - part.off).abs() < 1e-9, "{leaf:?}: the glass plane is {plane_off}, the leaf's mid-plane {}", part.off);
            if leaf == LeafKind::HalfGlazed {
                // At the pane's depth, a point in the lower half is leaf and never glass.
                let gb = glass.bounds();
                let lb = wood.bounds();
                let (x, y) = (plane.centre.x, plane.centre.y);
                let z = lb.min[2] + (gb.min[2] - lb.min[2]) * 0.5;
                assert!(in_mesh(wood, [x, y, z]), "{leaf:?}: the lower half at the pane's depth is not leaf");
                assert!(!in_mesh(glass, [x, y, z]), "{leaf:?}: the lower half at the pane's depth is glass");
            }
        }
        // A sliding pair runs on two tracks; its glass stays where it was, off both leaves.
        let mut sliding = leaf_kind_door(LeafKind::Glazed);
        if let Some(mut dt) = sliding.door_type() {
            dt.operation = DoorOperation::Sliding;
            dt.leaves = 2;
            sliding.door_type = Some(dt);
        }
        assert!(leaf_glass_off(&sliding, wall.thickness, 0.0, 2.1).is_none(), "a sliding door's glass is not moved");
        assert!(leaf_glass_off(&window_opening(), wall.thickness, 0.9, 2.1).is_none(), "a window's glass is not moved");
        assert!(leaf_glass_off(&leaf_kind_door(LeafKind::Slab), wall.thickness, 0.0, 2.1).is_none(), "a slab door has no glass to move");
    }

    /// A window whose top follows the roof, with no roof to follow, must fall back to the square
    /// components rather than build nothing: its glass and frame still exist and stay finite.
    #[test]
    fn a_roof_top_window_with_no_roof_still_builds_its_components() {
        let model = wall_model();
        let mut o = window_opening();
        o.top = OpeningTop::Roof;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        assert!(meshes.iter().any(|m| m.material == "window-frame"), "missing window-frame for a roof top with no roof");
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "missing window-glass for a roof top with no roof");
        for m in &meshes {
            assert!(!m.positions.is_empty(), "component {} is empty", m.material);
            for p in &m.positions {
                assert!(p[0].is_finite() && p[1].is_finite() && p[2].is_finite(), "non-finite vertex in {}", m.material);
            }
        }
    }

    /// A hinged door whose stored type carries `leaf`, so the model must build that leaf kind rather
    /// than whatever the style text implies.
    fn leaf_kind_door(leaf: LeafKind) -> Opening {
        let mut o = door_opening();
        let mut dt = o.door_type().expect("the hinged fixture carries a door type");
        dt.leaf = leaf;
        o.door_type = Some(dt);
        o
    }

    /// The `door-leaf` mesh the model builds for `o`, and the leaf parts it is built from.
    fn door_leaf(o: &Opening) -> (Mesh, Vec<LeafPart>) {
        let model = wall_model();
        let wall = &model.walls[0];
        let meshes = opening_meshes(&walls_map(&model), o, None);
        let leaf = meshes.iter().find(|m| m.material == "door-leaf").cloned().expect("the door builds a door-leaf mesh");
        let parts = leaf_parts(o, wall.thickness, o.sill, (o.sill + o.height).min(wall.height));
        (leaf, parts)
    }

    /// The spec invariant the fix promises: a panelled leaf keeps the slab's outer box exactly — the
    /// members alone set the outline — and gains its recessed fields inside it, under the same part
    /// name and the opening's own id.
    #[test]
    fn a_panelled_leaf_occupies_the_same_box_as_a_slab_leaf() {
        let slab = door_leaf(&leaf_kind_door(LeafKind::Slab));
        let panel = door_leaf(&leaf_kind_door(LeafKind::Panelled));
        let (bs, bp) = (slab.0.bounds(), panel.0.bounds());
        for axis in 0..3 {
            let (ea, eb) = (bs.max[axis] - bs.min[axis], bp.max[axis] - bp.min[axis]);
            assert!((ea - eb).abs() < 1e-4, "axis {axis}: panel {eb} vs slab {ea}");
            assert!((bp.min[axis] - bs.min[axis]).abs() < 1e-4, "axis {axis}: the outline does not move");
        }
        assert_eq!(slab.0.triangle_count(), 12, "a slab leaf is one closed box per part");
        assert_eq!(panel.0.triangle_count(), 7 * 12, "two stiles, three rails and two fields");
        assert_eq!(panel.0.object, slab.0.object, "the leaf keeps the opening's id");
        assert!(slab.0.is_manifold() && panel.0.is_manifold(), "both leaves are closed solids");
        assert!(panel.0.positions.len() > slab.0.positions.len(), "the fields add vertices");
    }

    /// The whole point of the fix, read off the meshes the model builds: every vertex of the leaf
    /// stands either on a face or on a field [`crate::leaf::RECESS`] back from it, on both faces
    /// alike, and nothing leaves the leaf's own thickness.
    #[test]
    fn a_panelled_leaf_is_recessed_on_both_faces_in_the_model() {
        let model = wall_model();
        let o = leaf_kind_door(LeafKind::Panelled);
        let wall = &model.walls[0];
        let dir = (wall.end - wall.start).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        let leaf = opening_meshes(&walls_map(&model), &o, None)
            .iter()
            .find(|m| m.material == "door-leaf")
            .cloned()
            .expect("the panelled door builds a leaf");
        let part =
            leaf_parts(&o, wall.thickness, o.sill, (o.sill + o.height).min(wall.height)).into_iter().next().expect("a hinged door has one leaf part");
        let mid = wall.start + dir * o.offset + normal * part.off;
        let depth_of = |p: &[f32; 3]| (Vec2::new(p[0] as f64, p[1] as f64) - mid).dot(normal);
        let face = part.depth / 2.0;
        let reach = leaf.positions.iter().map(|p| depth_of(p).abs()).fold(0.0f64, f64::max);
        assert!((reach - face).abs() < 1e-4, "the members stand at the leaf's faces: {reach} vs {face}");
        let field = face - crate::leaf::RECESS;
        assert!(field > 0.0, "the recess fits inside the leaf: {field}");
        for sign in [-1.0f64, 1.0] {
            assert!(leaf.positions.iter().any(|p| (depth_of(p) - sign * field).abs() < 1e-4), "no panel field {sign} back from a face");
        }
    }

    /// A glazed or half-glazed leaf keeps the opening's glass: the opening still builds the pane (on
    /// the leaf's mid-plane, see [`leaf_glass_off`]), and the leaf is solid only round it, with the
    /// slab's outline, so the pane shows through instead of standing inside the slab.
    #[test]
    fn a_glazed_and_a_half_glazed_leaf_keep_the_openings_glass() {
        let slab = door_leaf(&leaf_kind_door(LeafKind::Slab)).0.bounds();
        for leaf in [LeafKind::Glazed, LeafKind::HalfGlazed] {
            let o = leaf_kind_door(leaf);
            let model = wall_model();
            let wall = &model.walls[0];
            let meshes = opening_meshes(&walls_map(&model), &o, None);
            assert!(has_glass(&o), "{leaf:?} has glass");
            assert!(meshes.iter().any(|m| m.material == "door-glass"), "{leaf:?}: the opening still builds the pane");
            let (wood, parts) = door_leaf(&o);
            assert_eq!(parts.len(), 1, "{leaf:?}: a hinged door has one leaf part");
            assert!(wood.triangle_count() > parts.len() * 12, "{leaf:?}: the leaf is stiles and rails, not one slab");
            let b = wood.bounds();
            for axis in 0..3 {
                assert!(
                    (b.min[axis] - slab.min[axis]).abs() < 1e-4 && (b.max[axis] - slab.max[axis]).abs() < 1e-4,
                    "{leaf:?}: axis {axis} outline moved"
                );
            }
            for m in &meshes {
                assert!(m.is_manifold(), "{leaf:?}: {} is not a closed solid", m.material);
            }
            assert!(wall.thickness > 0.0, "the fixture wall has a thickness");
        }
    }

    /// The pane of every glazed door is seen, not buried: for each operation that can carry glass
    /// (one and two hinged leaves, half-glazed, dual-swing, pocket, bifold, sliding and shower), no
    /// door leaf solid holds the centre of any pane the door reports. Before, a glazed leaf was a
    /// whole slab with the pane in its mid-plane, so glass doors rendered as solid doors and let no
    /// daylight in.
    #[test]
    fn no_door_leaf_holds_its_own_glass() {
        use cadcraft_doc::arch::{DoorOperation as Op, DoorType};
        let cases = [
            (Op::Swing, 1, LeafKind::Glazed),
            (Op::Swing, 2, LeafKind::Glazed),
            (Op::Swing, 1, LeafKind::HalfGlazed),
            (Op::DualSwing, 1, LeafKind::Glazed),
            (Op::Pocket, 1, LeafKind::Glazed),
            (Op::Bifold, 2, LeafKind::HalfGlazed),
            (Op::Sliding, 2, LeafKind::Glazed),
            (Op::Shower, 1, LeafKind::Glazed),
        ];
        let model = wall_model();
        for (operation, leaves, leaf) in cases {
            let mut o = door_opening();
            o.width = 1.6;
            o.door_type = Some(DoorType { operation, leaves, leaf, style_no: 1, leaves_set: true });
            let mut m = model.clone();
            m.openings.push(o.clone());
            let panes = crate::opening_parts::panes(&m, &o);
            assert!(!panes.is_empty(), "{operation:?} {leaf:?}: the door reports a pane");
            let meshes = opening_meshes(&walls_map(&model), &o, None);
            assert!(meshes.iter().any(|x| x.material.contains("glass")), "{operation:?} {leaf:?}: no glass built");
            for pane in &panes {
                let c = Vec3::new(pane.centre[0], pane.centre[1], pane.centre[2]);
                for x in meshes.iter().filter(|x| x.material.ends_with("-leaf")) {
                    assert!(!crate::probe::probe_mesh(x, c), "{operation:?} {leaf:?}: the pane at {:?} is inside {}", pane.centre, x.material);
                }
            }
        }
    }

    #[test]
    fn a_leaf_keeps_stiles_and_rails_round_its_glass() {
        let p = LeafPart { u0: -0.4, u1: 0.4, z0: 0.0, z1: 2.0, depth: 0.045, off: 0.0 };
        // Glass over the whole part: four members, the hole inset by the stile on every side.
        let boxes = leaf_around_glass(&p, &GlassRect::new(-0.5, 0.5, -0.1, 2.1), 0.1);
        assert_eq!(boxes.len(), 4);
        let area: f64 = boxes.iter().map(|(a, b, c, d)| (b - a) * (d - c)).sum();
        assert!((area - (0.8 * 2.0 - 0.6 * 1.8)).abs() < 1e-9, "the members cover the part less the hole: {area}");
        // Glass that misses the part, or a hole the stiles close up, leaves the part whole.
        assert_eq!(leaf_around_glass(&p, &GlassRect::new(1.0, 2.0, 0.0, 2.0), 0.1), vec![(-0.4, 0.4, 0.0, 2.0)]);
        assert_eq!(leaf_around_glass(&p, &GlassRect::new(-0.5, 0.5, 0.0, 2.0), 0.5), vec![(-0.4, 0.4, 0.0, 2.0)]);
        // A frameless leaf (stile 0) under glass that covers it has no solid at all.
        assert!(leaf_around_glass(&p, &GlassRect::new(-0.4, 0.4, 0.0, 2.0), 0.0).is_empty());
    }

    /// A sliding door runs its leaves on two tracks a leaf thickness plus [`SLIDING_TRACK_GAP`]
    /// apart, both inside the wall band: the merged leaf mesh carries every member of both leaves
    /// and spans exactly the band between the two tracks.
    #[test]
    fn a_two_leaf_sliding_door_builds_both_leaves_on_their_tracks() {
        let model = wall_model();
        let mut o = leaf_kind_door(LeafKind::Panelled);
        if let Some(mut dt) = o.door_type() {
            dt.operation = DoorOperation::Sliding;
            dt.leaves = 2;
            o.door_type = Some(dt);
        }
        let wall = &model.walls[0];
        let dir = (wall.end - wall.start).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        let centre = wall.start + dir * o.offset;
        let meshes = opening_meshes(&walls_map(&model), &o, None);
        let leaf = meshes.iter().find(|m| m.material == "door-leaf").cloned().expect("the sliding door builds a leaf");
        let parts = leaf_parts(&o, wall.thickness, o.sill, (o.sill + o.height).min(wall.height));
        assert_eq!(parts.len(), 2, "a sliding door of two leaves has two parts");
        assert_eq!(leaf.triangle_count(), 2 * 7 * 12, "two leaves of five members and two fields each");
        assert!(leaf.is_manifold(), "the merged leaf is a closed solid set");
        let half_t = wall.thickness / 2.0;
        for p in &leaf.positions {
            let n = (Vec2::new(p[0] as f64, p[1] as f64) - centre).dot(normal);
            assert!(n.abs() <= half_t + 1e-6, "a leaf vertex {n} left the wall band");
        }
        let (lo, hi) =
            parts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.off - p.depth / 2.0), b.max(p.off + p.depth / 2.0)));
        let b = leaf.bounds();
        assert!(((b.max[1] - b.min[1]) as f64 - (hi - lo)).abs() < 1e-4, "the leaves span {} vs the parts' {}", b.max[1] - b.min[1], hi - lo);
        assert!(
            (parts[1].off - parts[0].off - (parts[0].depth + SLIDING_TRACK_GAP)).abs() < 1e-9,
            "the two tracks sit one leaf thickness plus the gap apart"
        );
    }

    /// A recess the model cannot honour — huge in either direction, infinite, or non-finite — must
    /// clamp the leaf inside the wall band instead of pushing it through a face, and never emit a
    /// non-finite vertex.
    #[test]
    fn a_panelled_door_with_a_hostile_recess_stays_inside_the_wall_band() {
        let model = band_wall(0.3);
        let wall = &model.walls[0];
        let dir = (wall.end - wall.start).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        let centre = wall.start + dir * 5.0;
        let half_t = wall.thickness / 2.0;
        for recess in [0.05f64, -0.05, 1.0e6, -1.0e6, f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let mut o = leaf_kind_door(LeafKind::Panelled);
            o.recess = recess;
            let meshes = opening_meshes(&walls_map(&model), &o, None);
            for m in &meshes {
                assert!(!m.positions.is_empty(), "{} is empty", m.material);
                for p in &m.positions {
                    assert!(p[0].is_finite() && p[1].is_finite() && p[2].is_finite(), "non-finite vertex in {}", m.material);
                    let n = (Vec2::new(p[0] as f64, p[1] as f64) - centre).dot(normal);
                    assert!(n.abs() <= half_t + 1e-6, "a vertex of {} left the wall band (n={})", m.material, n);
                }
            }
            if recess.is_finite() {
                assert!(meshes.iter().any(|m| m.material == "door-leaf"), "recess {recess}: the panelled leaf is still built");
            }
        }
    }

    /// [`leaf_frames`] hands [`crate::leaf::leaf_meshes`] the box each leaf part stands in: the
    /// frame's origin, axes, size and thickness are the part's, and the slab box it builds lands
    /// exactly on the part's own box in the model, for every leaf of a four-leaf door.
    #[test]
    fn leaf_frames_place_each_leaf_box_where_the_parts_put_it() {
        let model = wall_model();
        let mut o = leaf_kind_door(LeafKind::Slab);
        if let Some(mut dt) = o.door_type() {
            dt.leaves = MAX_LEAVES as _;
            o.door_type = Some(dt);
        }
        let wall = &model.walls[0];
        let dir = (wall.end - wall.start).normalized();
        let normal = Vec2::new(-dir.y, dir.x);
        let centre = wall.start + dir * o.offset;
        let parts = leaf_parts(&o, wall.thickness, o.sill, (o.sill + o.height).min(wall.height));
        assert_eq!(parts.len(), MAX_LEAVES, "the stored type carries four leaves");
        let frames = leaf_frames(centre, dir, normal, &parts);
        assert_eq!(frames.len(), parts.len(), "one frame per leaf part");
        for (frame, part) in frames.iter().zip(&parts) {
            let want = centre + dir * part.u0 + normal * part.off;
            assert!(
                (frame.origin.x - want.x).abs() < 1e-9 && (frame.origin.y - want.y).abs() < 1e-9 && (frame.origin.z - part.z0).abs() < 1e-9,
                "the frame stands on the part's hinge-side corner"
            );
            assert!((frame.width - (part.u1 - part.u0)).abs() < 1e-9, "the frame carries the part's width");
            assert!((frame.height - (part.z1 - part.z0)).abs() < 1e-9, "the frame carries the part's height");
            assert!((frame.thickness - part.depth).abs() < 1e-9, "the frame carries the leaf's depth");
            assert!((frame.along.len() - 1.0).abs() < 1e-9 && (frame.normal.len() - 1.0).abs() < 1e-9, "the frame's axes are unit");
            let built = crate::leaf::leaf_meshes(frame, LeafKind::Slab, "door", o.id.0);
            assert_eq!(built.len(), 1, "a slab leaf is one mesh");
            let b = built[0].1.bounds();
            let mut e = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            for u in [part.u0, part.u1] {
                for off in [part.off - part.depth / 2.0, part.off + part.depth / 2.0] {
                    let p = centre + dir * u + normal * off;
                    e = (e.0.min(p.x), e.1.max(p.x), e.2.min(p.y), e.3.max(p.y));
                }
            }
            assert!(
                (b.min[0] as f64 - e.0).abs() < 1e-4 && (b.max[0] as f64 - e.1).abs() < 1e-4,
                "the box's x range {}..{} vs {}..{}",
                b.min[0],
                b.max[0],
                e.0,
                e.1
            );
            assert!(
                (b.min[1] as f64 - e.2).abs() < 1e-4 && (b.max[1] as f64 - e.3).abs() < 1e-4,
                "the box's y range {}..{} vs {}..{}",
                b.min[1],
                b.max[1],
                e.2,
                e.3
            );
            assert!((b.min[2] as f64 - part.z0).abs() < 1e-4 && (b.max[2] as f64 - part.z1).abs() < 1e-4, "the box's z range");
            assert!(built[0].1.is_manifold(), "every leaf box is a closed solid");
        }
    }

    // ---- corner windows: glass meets glass at the crossing of the glass planes ----

    use crate::Scene3d;
    use cadcraft_doc::arch::opening_type::{WindowOperation, WindowType};
    use cadcraft_doc::arch::{OpeningSides, WallEnd};

    fn corner_model(turn_deg: f64, t0: f64, t1: f64, style: &str, op: WindowOperation, post: f64) -> ArchModel {
        let dir2 = Vec2::new(turn_deg.to_radians().cos(), turn_deg.to_radians().sin());
        let mut m = ArchModel::default();
        let mut w0 = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), t0);
        let mut w1 = Wall::new(Vec2::new(6.0, 0.0), Vec2::new(6.0, 0.0) + dir2 * 6.0, t1);
        w0.height = 2.7;
        w1.height = 2.7;
        m.push_wall(w0);
        m.push_wall(w1);
        let mk = |host: u32, offset: f64, id: u32| {
            let mut o = Opening::new(ArchId(host), offset, 1.2, 1.2, OpeningKind::Window);
            o.id = ArchId(id);
            o.sill = 0.9;
            o.style = style.to_string();
            o.window_type = Some(WindowType { operation: op, sashes: 2, ..WindowType::default() });
            o.frame_width = 0.05;
            o.casing_sides = OpeningSides::NONE;
            o
        };
        let mut a = mk(0, 5.4, 0);
        let mut b = mk(1, 0.6, 1);
        let (ca, cb) = cadcraft_arch::corner::corner_pair(&a, &b, WallEnd::End, WallEnd::Start, post);
        a.corner = Some(Box::new(ca));
        b.corner = Some(Box::new(cb));
        m.push_opening(a);
        m.push_opening(b);
        m
    }

    /// The glass-plane crossing of a corner pair, from the same offsets the builder uses.
    fn glass_crossing(m: &ArchModel) -> Vec2 {
        let a = m.opening(ArchId(0)).unwrap().clone();
        let b = m.opening(ArchId(1)).unwrap().clone();
        let wa = m.wall(a.host).unwrap();
        let wb = m.wall(b.host).unwrap();
        let (_, off_a) = flat_glass(&a, wa.thickness, 0.0, wa.height);
        let (_, off_b) = flat_glass(&b, wb.thickness, 0.0, wb.height);
        let da = (wa.end - wa.start).normalized();
        let db = (wb.end - wb.start).normalized();
        let (p, _) = FaceLine::new(wa.start + da * a.offset, da, off_a).meeting(FaceLine::new(wb.start + db * b.offset, db, off_b)).unwrap();
        p
    }

    /// The quad prisms of `mesh`, as `(ring, z0, z1)`: `push_prism` appends 24 vertices
    /// per quad prism, the first four the ring at `z0`.
    fn prism_rings(mesh: &Mesh) -> Vec<([Vec2; 4], f64, f64)> {
        assert_eq!(mesh.positions.len() % 24, 0, "{} does not parse as quad prisms: {}", mesh.material, mesh.positions.len());
        mesh.positions
            .chunks_exact(24)
            .map(|c| {
                let ring = [c[0], c[1], c[2], c[3]].map(|p| Vec2::new(p[0] as f64, p[1] as f64));
                (ring, c[0][2] as f64, c[4][2] as f64)
            })
            .collect()
    }

    /// The mitre edge of a glass prism: the ring edge whose midpoint is nearest `x`.
    fn mitre_edge(ring: [Vec2; 4], x: Vec2) -> (Vec2, Vec2) {
        (0..4)
            .min_by(|&i, &j| ((ring[i] + ring[(i + 1) % 4]) / 2.0).dist(x).total_cmp(&((ring[j] + ring[(j + 1) % 4]) / 2.0).dist(x)))
            .map(|i| (ring[i], ring[(i + 1) % 4]))
            .unwrap()
    }

    fn corner_glass_edges(m: &ArchModel, x: Vec2) -> Vec<(ArchId, [Vec2; 4], f64, f64)> {
        Scene3d::build(m)
            .meshes
            .iter()
            .filter(|mesh| mesh.material == "window-glass" && mesh.object.0 <= 1)
            .flat_map(|mesh| prism_rings(mesh).into_iter().map(move |prism| (mesh.object, prism)))
            .filter(|(_, (ring, ..))| ring.iter().any(|p| p.dist(x) < 0.1))
            .map(|(id, (ring, z0, z1))| (id, ring, z0, z1))
            .collect()
    }

    fn area_of_clip(subject: &[Vec2], clip: &[Vec2]) -> f64 {
        // Clip a convex quad by the half-planes of another convex quad (winding taken
        // from the clip ring's signed area), then shoelace the result.
        let area = |ring: &[Vec2]| {
            ring.iter().enumerate().fold(0.0, |s, (i, p)| s + p.x * ring[(i + 1) % ring.len()].y - ring[(i + 1) % ring.len()].x * p.y) / 2.0
        };
        let sign = if area(clip) >= 0.0 { 1.0 } else { -1.0 };
        let mut out: Vec<Vec2> = subject.to_vec();
        for i in 0..clip.len() {
            let (a, b) = (clip[i], clip[(i + 1) % clip.len()]);
            let inside = |p: Vec2| sign * (b - a).perp().dot(p - a) >= -1e-12;
            let mut next = Vec::new();
            for j in 0..out.len() {
                let (cur, prev) = (out[j], out[(j + out.len() - 1) % out.len()]);
                let (ci, pi) = (inside(cur), inside(prev));
                let meet = |p: Vec2, q: Vec2| {
                    let d = p - q;
                    let t = -(b - a).perp().dot(q - a) / (b - a).perp().dot(d);
                    q + d * t
                };
                match (pi, ci) {
                    (true, true) => next.push(cur),
                    (true, false) => next.push(meet(cur, prev)),
                    (false, true) => {
                        next.push(meet(cur, prev));
                        next.push(cur);
                    }
                    (false, false) => {}
                }
            }
            out = next;
            if out.is_empty() {
                return 0.0;
            }
        }
        area(&out).abs()
    }

    #[test]
    fn corner_panes_meet_on_one_edge_and_nothing_but_glass_stands_in_the_band() {
        for (turn, angle) in [(90.0, 90.0), (120.0, 60.0), (45.0, 135.0)] {
            for (t0, t1) in [(0.2, 0.2), (0.3, 0.3), (0.2, 0.3)] {
                for (style, op) in [
                    ("fixed", WindowOperation::Fixed),
                    ("casement", WindowOperation::Casement),
                    ("slider", WindowOperation::Slider),
                    ("double-hung", WindowOperation::DoubleHung),
                ] {
                    let m = corner_model(turn, t0, t1, style, op, 0.0);
                    let x = glass_crossing(&m);
                    let edges = corner_glass_edges(&m, x);
                    // One mitre edge per glass half of the pair: fixed/casement/slider one
                    // each, double-hung two each (lower and upper meet their counterparts).
                    let want = if op == WindowOperation::DoubleHung { 4 } else { 2 };
                    assert_eq!(edges.len(), want, "{angle} deg {t0}/{t1} {style}: corner panes {edges:?}");
                    for (i, e) in edges.iter().enumerate() {
                        for f in &edges[i + 1..] {
                            if e.0 != f.0
                                && ((e.2 - f.2).abs() < 1e-6 || (e.2 - f.3).abs() < 1e-6 || (e.3 - f.2).abs() < 1e-6 || (e.3 - f.3).abs() < 1e-6)
                            {
                                let (a1, a2) = mitre_edge(e.1, x);
                                let (b1, b2) = mitre_edge(f.1, x);
                                let match_pt = |p: Vec2| (p.dist(b1) < 1e-4 || p.dist(b2) < 1e-4).then_some(());
                                assert!(
                                    match_pt(a1).is_some() && match_pt(a2).is_some(),
                                    "{angle} deg {t0}/{t1} {style}: panes end on different edges: ({a1:?}, {a2:?}) vs ({b1:?}, {b2:?})"
                                );
                            }
                        }
                    }
                    // Between the rails and within 0.10 m of the upright edge, nothing but
                    // glass (and a post) stands at the corner: no jamb, stile or casing of
                    // the frame. The sash rails are level members and end mitred there, so
                    // the sampled heights sit between rails (bottom rail to 1.05, meeting
                    // rail 1.425..1.475, top rail from 1.90) and the vertex check covers
                    // only the frame, header, casing and sill meshes, not the sash.
                    let scene = Scene3d::build(&m);
                    for mesh in &scene.meshes {
                        if mesh.object.0 > 1 || mesh.material == "window-glass" || mesh.material == "window-post" {
                            continue;
                        }
                        if mesh.material.starts_with("window-frame")
                            || mesh.material.starts_with("window-header")
                            || mesh.material.starts_with("window-casing")
                            || mesh.material.starts_with("window-sill")
                        {
                            for p in &mesh.positions {
                                assert!(
                                    p[2] <= 1.0 + 1e-6 || p[2] >= 1.95 - 1e-6 || Vec2::new(p[0] as f64, p[1] as f64).dist(x) > 0.10,
                                    "{angle} deg {t0}/{t1} {style}: {} has a point at {p:?} in the corner band",
                                    mesh.material
                                );
                            }
                        }
                        for k in -4..=4 {
                            for j in -4..=4 {
                                let (dx, dy) = (k as f64 * 0.025, j as f64 * 0.025);
                                if (dx * dx + dy * dy).sqrt() > 0.10 {
                                    continue;
                                }
                                for z in [1.15, 1.3, 1.6, 1.8] {
                                    assert!(
                                        !crate::probe::probe_mesh(mesh, cadcraft_geom::Vec3::new(x.x + dx, x.y + dy, z)),
                                        "{angle} deg {t0}/{t1} {style}: {} crosses the corner band at ({},{}, {z})",
                                        mesh.material,
                                        x.x + dx,
                                        x.y + dy
                                    );
                                }
                            }
                        }
                    }
                    // No two prisms of the pair overlap by more than 1 mm3.
                    let mut prisms: Vec<(&Mesh, [Vec2; 4], f64, f64)> = Vec::new();
                    for mesh in &scene.meshes {
                        if mesh.object.0 > 1 || !mesh.material.starts_with("window-") {
                            continue;
                        }
                        for (ring, z0, z1) in prism_rings(mesh) {
                            prisms.push((mesh, ring, z0, z1));
                        }
                    }
                    for (i, (a, ra, az0, az1)) in prisms.iter().enumerate() {
                        for (b, rb, bz0, bz1) in &prisms[i + 1..] {
                            if a.object == b.object {
                                continue; // a frame's own head meets its own jamb
                            }
                            let dz = (az1.min(*bz1) - az0.max(*bz0)).max(0.0);
                            if dz <= 0.0 {
                                continue;
                            }
                            let vol = area_of_clip(&ra[..], &rb[..]) * dz;
                            assert!(
                                vol <= 1e-8,
                                "{angle} deg {t0}/{t1} {style}: o{} {} {ra:?} z{az0}..{az1} and o{} {} {rb:?} z{bz0}..{bz1} overlap by {vol} m3",
                                a.object.0,
                                a.material,
                                b.object.0,
                                b.material
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_corner_post_is_as_thin_as_asked_and_the_panes_run_into_it() {
        for post in [0.02, 0.05, 0.3] {
            let m = corner_model(90.0, 0.2, 0.2, "fixed", WindowOperation::Fixed, post);
            let x = glass_crossing(&m);
            let scene = Scene3d::build(&m);
            let posts: Vec<&Mesh> = scene.meshes.iter().filter(|mesh| mesh.material == "window-post").collect();
            assert_eq!(posts.len(), 1, "one post for a post of {post}");
            let (ring, z0, z1) = &prism_rings(posts[0])[0];
            // Width at right angles to each glass plane: the ring's extent along each
            // wall's normal is the post width.
            for dir in [Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)] {
                let n = dir.perp();
                let vals: Vec<f64> = ring.iter().map(|p| (*p - x).dot(n)).collect();
                assert!(
                    (vals.iter().copied().max_by(|a, b| a.total_cmp(b)).unwrap()
                        - vals.iter().copied().min_by(|a, b| a.total_cmp(b)).unwrap()
                        - post)
                        .abs()
                        < 1e-4,
                    "post of {post} is {} wide across a glass plane",
                    vals.iter().copied().max_by(|a, b| a.total_cmp(b)).unwrap() - vals.iter().copied().min_by(|a, b| a.total_cmp(b)).unwrap()
                );
            }
            assert!((z0 - 0.95).abs() < 1e-5 && (z1 - 2.05).abs() < 1e-5, "the post stands between the rails: {z0}..{z1}");
            assert!(crate::probe::probe_mesh(posts[0], cadcraft_geom::Vec3::new(x.x, x.y, 1.5)), "the post holds the glass crossing");
        }
    }
}
