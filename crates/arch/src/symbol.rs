//! Generated 2D plan symbols for architectural openings.
//!
//! A [`Symbol`] is a set of world-space polylines (each a [`Vec<Vec2>`]).
//! The symbol is generated from [`Opening`] data together with its host wall
//! and is consumed at draw time by the plan renderer (`render::arch`) so that
//! generated symbols follow the one-source-of-truth rule.

use super::{ArchId, ArchModel};
use cadcraft_doc::arch::curve::WallPath;
use cadcraft_doc::arch::opening_type::Projection;
use cadcraft_doc::arch::{DoorOperation, Hinge, Opening, OpeningKind, OpeningType, Swing, Wall, WindowOperation, WindowType};
use cadcraft_geom::Vec2;

use crate::projection::{ProjectionSpec, projection_panels};

/// A circular arc about `centre` in the (`dir`, `perp`) frame: `segs` segments of radius `r`
/// from angle `start` through `sweep`. `None` when a point is not finite.
fn arc(centre: Vec2, dir: Vec2, perp: Vec2, r: f64, start: f64, sweep: f64, segs: usize) -> Option<Vec<Vec2>> {
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let ang = start + (i as f64 / segs as f64) * sweep;
        let p = centre + dir * (r * ang.cos()) + perp * (r * ang.sin());
        if !p.is_finite() {
            return None;
        }
        pts.push(p);
    }
    Some(pts)
}

/// A world-space 2D plan symbol.
///
/// `polylines` is a list of polylines; each polyline is a list of world-space
/// `Vec2` vertices.  The symbol renders on the named [`Symbol::layer`].
pub struct Symbol {
    pub polylines: Vec<Vec<Vec2>>,
    pub layer: String,
}

const PI: f64 = std::f64::consts::PI;
const MAX_POLYLINES: usize = 64;
const MAX_POINTS: usize = 128;
/// The same for an opening in a curved wall, whose lines follow the curve.
const MAX_CURVED_POINTS: usize = 4096;

/// How far a projecting window's glass line sits inside its panel's outer line, in metres.
const GLASS_SET_IN: f64 = 0.02;

/// A projecting window's plan geometry, drawn on top of the flat unit lines: one outer line and
/// one glass line per panel from [`projection_panels`], the two side returns back to the wall
/// face (the chain's end panels), and the seat line on the room side.
///
/// `a` and `b` are the opening's finished ends on the wall's exterior face; `seat_a` and
/// `seat_b` are the same ends on the room side. `None` when the projection has no panels.
fn push_projection(polys: &mut Vec<Vec<Vec2>>, w: &WindowType, a: Vec2, b: Vec2, seat_a: Vec2, seat_b: Vec2) -> Option<()> {
    // A bow splits its arc once per sash, the same rule the 3D panes use; a bay and a box ignore
    // `panels`.
    let panels = match w.projection {
        Projection::Bow => usize::from(w.sashes.max(2)),
        _ => ProjectionSpec::default().panels,
    };
    let mut spec = ProjectionSpec {
        depth: w.projection_depth,
        // The shape is read from the side angle: 90 is square (a box), 0 is an arc (a bow).
        side_angle: match w.projection {
            Projection::Box => 90.0,
            Projection::Bow => 0.0,
            Projection::Bay | Projection::Flat => w.side_angle,
        },
        ..ProjectionSpec::default()
    };
    // A bow splits its arc once per sash (the same rule the 3D panes use), so the plan's chord
    // reaches the full projection depth instead of sagging inside it.
    spec.panels = panels;
    let panels = projection_panels(&spec, a, b)?;
    // The unit's interior — the average of its points — is the side the glass faces.
    let mut sum = Vec2::ZERO;
    for &(s, e) in &panels {
        sum = sum + s + e;
    }
    let count = (panels.len() * 2) as f64;
    let inner = Vec2::new(sum.x / count, sum.y / count);
    for &(s, e) in &panels {
        polys.push(vec![s, e]);
        let d = e - s;
        let n = Vec2::new(-d.y, d.x);
        let len = n.len();
        if !(len > 1e-9) {
            return None;
        }
        let nx = n.x / len;
        let ny = n.y / len;
        let side = if nx * (inner.x - s.x) + ny * (inner.y - s.y) >= 0.0 { 1.0 } else { -1.0 };
        let g = Vec2::new(nx * side * GLASS_SET_IN, ny * side * GLASS_SET_IN);
        polys.push(vec![s + g, e + g]);
    }
    polys.push(vec![seat_a, seat_b]);
    Some(())
}

/// The lines of a symbol while it is built.
type Lines = Vec<Vec<Vec2>>;

/// Where an opening sits in its wall. `t` runs along the wall from its start, `off` across it from the
/// centre line; a curved wall is followed.
struct OpeningFrame {
    path: WallPath,
    base: Vec2,
    dir: Vec2,
    perp: Vec2,
    /// Half the wall's thickness.
    half: f64,
    /// The finished width.
    width: f64,
    rough_start: f64,
    rough_end: f64,
    finished_start: f64,
    finished_end: f64,
}

impl OpeningFrame {
    /// `None` for a degenerate wall, an opening without width or numbers out of range.
    fn new(w: &Wall, o: &Opening) -> Option<Self> {
        if !w.start.is_finite() || !w.end.is_finite() || w.thickness <= 0.0 || !w.thickness.is_finite() {
            return None;
        }
        let dir = crate::wall::wall_dir(w)?;
        if !dir.is_finite() {
            return None;
        }
        let perp = dir.perp();
        let half = (w.thickness / 2.0).abs();
        if !half.is_finite() {
            return None;
        }

        let offset = if o.offset.is_finite() { o.offset } else { 0.0 };
        if o.width == 0.0 {
            return None;
        }
        let width = if o.width.is_finite() && o.width > 0.0 { o.width } else { 0.9 };
        let rough_width = if o.rough_width.is_finite() && o.rough_width > 0.0 { o.rough_width } else { width + 0.12 };

        let rough_start = offset - rough_width / 2.0;
        let rough_end = rough_start + rough_width;
        let finished_start = offset - width / 2.0;
        let finished_end = finished_start + width;

        if !rough_start.is_finite() || !rough_end.is_finite() || !finished_start.is_finite() || !finished_end.is_finite() {
            return None;
        }

        Some(OpeningFrame { path: w.path()?, base: w.start, dir, perp, half, width, rough_start, rough_end, finished_start, finished_end })
    }

    /// The point `t` along the wall and `off` across it.
    fn point(&self, t: f64, off: f64) -> Option<Vec2> {
        let p = if self.path.is_curved() { self.path.point(t, off) } else { self.base + self.dir * t + self.perp * off };
        if p.is_finite() { Some(p) } else { None }
    }

    /// A line `off` from the centre line, following a curved wall.
    fn along(&self, t0: f64, t1: f64, off: f64) -> Option<Vec<Vec2>> {
        if self.path.is_curved() {
            let line = self.path.line(t0, t1, off);
            return line.iter().all(|p| p.is_finite()).then_some(line);
        }
        Some(vec![self.point(t0, off)?, self.point(t1, off)?])
    }

    /// The frame a leaf from `hinge` to `tip` swings in: the wall's own, or on a curved wall the
    /// one of the straight leaf between the two points. Also the leaf's length.
    fn leaf_frame(&self, hinge: Vec2, tip: Vec2, forward: bool, lw: f64) -> (Vec2, Vec2, f64) {
        if !self.path.is_curved() {
            return (self.dir, self.perp, lw);
        }
        let d = (tip - hinge).normalized() * if forward { 1.0 } else { -1.0 };
        (d, d.perp(), hinge.dist(tip))
    }

    /// The two ends of the rough opening, across the wall.
    fn push_jambs(&self, polys: &mut Lines) -> Option<()> {
        for t in [self.rough_start, self.rough_end] {
            polys.push(vec![self.point(t, -self.half)?, self.point(t, self.half)?]);
        }
        Some(())
    }

    /// The two wall faces across the rough opening.
    fn push_faces(&self, polys: &mut Lines) -> Option<()> {
        for off in [self.half, -self.half] {
            polys.push(self.along(self.rough_start, self.rough_end, off)?);
        }
        Some(())
    }

    /// An overhead door: four lines side by side from face to face.
    fn push_overhead(&self, polys: &mut Lines) -> Option<()> {
        for i in 0..4usize {
            let off = (2.0 * i as f64 / 3.0 - 1.0) * self.half;
            polys.push(self.along(self.rough_start, self.rough_end, off)?);
        }
        Some(())
    }
}

/// Build the 2D plan symbol for `o` in world space.
///
/// Returns `None` when:
/// * the host wall is missing or degenerate (non-finite endpoints, zero/negative thickness);
/// * any generated vertex is non-finite;
/// * the output exceeds 64 polylines or 128 total vertices.
pub fn opening_symbol(model: &ArchModel, o: &Opening) -> Option<Symbol> {
    let frame = OpeningFrame::new(model.wall(o.host)?, o)?;
    let mut polys: Lines = Vec::new();
    match o.kind {
        OpeningKind::Door => push_door(&mut polys, o, &frame)?,
        OpeningKind::Window => push_window(&mut polys, o, &frame)?,
        OpeningKind::GarageDoor => frame.push_overhead(&mut polys)?,
        // A niche does not go through the wall: no plan symbol (the poché notch draws it).
        OpeningKind::Niche => return None,
        OpeningKind::CasedOpening => frame.push_jambs(&mut polys)?,
    }
    // A pair of shutters shows as its two footprints on the wall's outside face.
    if o.shutters.is_some() && matches!(o.kind, OpeningKind::Window | OpeningKind::Door) && !frame.path.is_curved() {
        let wall = model.wall(o.host)?;
        let outer = crate::outer_side::outer_side(model, wall);
        let sign = if outer == cadcraft_doc::arch::Side::Left { 1.0 } else { -1.0 };
        let face = crate::shutters::outer_face(model, wall, o);
        let (back, front) = (sign * (face + crate::shutters::AIR), sign * (face + crate::shutters::AIR + crate::shutters::DEPTH));
        for (a, b) in crate::shutters::spans(o, outer)? {
            polys.push(vec![frame.point(a, back)?, frame.point(b, back)?, frame.point(b, front)?, frame.point(a, front)?, frame.point(a, back)?]);
        }
    }

    // A window box shows as its footprint on the wall's outside face, from the
    // outer surface out by its depth.
    if o.window_box.is_some() && o.kind == OpeningKind::Window && !frame.path.is_curved() {
        let wall = model.wall(o.host)?;
        let outer = crate::outer_side::outer_side(model, wall);
        let sign = if outer == cadcraft_doc::arch::Side::Left { 1.0 } else { -1.0 };
        let face = crate::shutters::outer_face(model, wall, o);
        let depth = o.window_box.as_ref().map_or(0.2, |b| b.effective_depth());
        let (back, front) = (sign * face, sign * (face + depth));
        if let Some((a, b)) = crate::window_box::span(o) {
            polys.push(vec![frame.point(a, back)?, frame.point(b, back)?, frame.point(b, front)?, frame.point(a, front)?, frame.point(a, back)?]);
        }
    }

    // A corner window shows its mitre: the line across the wall thickness where the two
    // walls meet, from the outside face to the inside face.
    if o.corner.is_some() && !frame.path.is_curved() {
        if let (Some(wall), Some(geo)) = (model.wall(o.host), crate::corner::corner_geometry(model, o)) {
            let sign = if crate::outer_side::outer_side(model, wall) == cadcraft_doc::arch::Side::Left { 1.0 } else { -1.0 };
            let (outer_tau, inner_tau) = (sign * wall.thickness / 2.0, -sign * wall.thickness / 2.0);
            let rel = |tau: f64| crate::corner::corner_u_end(&geo, tau) - o.offset;
            if let (Some(a), Some(b)) = (frame.point(rel(outer_tau), outer_tau), frame.point(rel(inner_tau), inner_tau)) {
                polys.push(vec![a, b]);
            }
        }
    }

    if polys.len() > MAX_POLYLINES {
        return None;
    }
    let total_pts: usize = polys.iter().map(|p| p.len()).sum();
    if total_pts > if frame.path.is_curved() { MAX_CURVED_POINTS } else { MAX_POINTS } {
        return None;
    }
    if polys.iter().flatten().any(|p| !p.is_finite()) {
        return None;
    }

    Some(Symbol { polylines: polys, layer: o.layer.clone() })
}

/// A door's lines, by how it opens.
fn push_door(polys: &mut Lines, o: &Opening, f: &OpeningFrame) -> Option<()> {
    let (op, leaves) = match o.opening_type() {
        OpeningType::Door(d) => (d.operation, d.leaves.clamp(1, 4) as usize),
        _ => (DoorOperation::Swing, 1),
    };
    match op {
        DoorOperation::Shower => push_shower_door(polys, o, f),
        DoorOperation::None => f.push_jambs(polys),
        DoorOperation::Overhead => f.push_overhead(polys),
        DoorOperation::Fixed => {
            f.push_jambs(polys)?;
            f.push_faces(polys)?;
            polys.push(f.along(f.finished_start, f.finished_end, 0.0)?);
            Some(())
        }
        DoorOperation::Sliding => push_sliding_door(polys, f, leaves),
        DoorOperation::Pocket => push_pocket_door(polys, o, f, leaves),
        DoorOperation::Bifold => push_bifold_door(polys, o, f, leaves),
        DoorOperation::Swing => push_swing_door(polys, o, f, leaves, false),
        DoorOperation::DualSwing => push_swing_door(polys, o, f, leaves, true),
    }
}

/// Frameless glass door that swings both ways: the leaf line and one
/// quarter-circle arc on each side of the wall.
fn push_shower_door(polys: &mut Lines, o: &Opening, f: &OpeningFrame) -> Option<()> {
    let (hinge_t, closed_t, start_ang) = match o.hinge {
        Hinge::Left => (f.finished_start, f.finished_end, 0.0),
        Hinge::Right => (f.finished_end, f.finished_start, PI),
    };
    let hinge_pt = f.point(hinge_t, 0.0)?;
    let leaf_tip = f.point(closed_t, 0.0)?;
    let (dir, perp, width) = f.leaf_frame(hinge_pt, leaf_tip, start_ang == 0.0, f.width);
    polys.push(vec![hinge_pt, leaf_tip]);
    let first = if start_ang == 0.0 { PI / 2.0 } else { -PI / 2.0 };
    for sweep in [first, -first] {
        polys.push(arc(hinge_pt, dir, perp, width, start_ang, sweep, 16)?);
    }
    Some(())
}

/// Leaves that overlap and alternate between two tracks.
fn push_sliding_door(polys: &mut Lines, f: &OpeningFrame, leaves: usize) -> Option<()> {
    f.push_jambs(polys)?;
    let track = (f.half * 0.15).max(1e-4);
    let lw = f.width / leaves as f64;
    let ll = if leaves == 1 { f.width } else { (lw * 1.2).min(f.width) };
    for i in 0..leaves {
        let start = if leaves == 1 { f.finished_start } else { f.finished_start + i as f64 * (f.width - ll) / (leaves as f64 - 1.0) };
        let off = if i % 2 == 0 { -track } else { track };
        polys.push(f.along(start, start + ll, off)?);
    }
    Some(())
}

/// Leaves that run into the wall beside the opening: one each side for a pair.
fn push_pocket_door(polys: &mut Lines, o: &Opening, f: &OpeningFrame, leaves: usize) -> Option<()> {
    f.push_jambs(polys)?;
    let track = (f.half * 0.15).max(1e-4);
    let lw = f.width / leaves as f64;
    for i in 0..leaves {
        let into_end = if leaves == 1 { o.hinge == Hinge::Left } else { i % 2 == 1 };
        let (a, b) = if into_end { (f.rough_end, f.rough_end + lw) } else { (f.rough_start - lw, f.rough_start) };
        let off = if i % 2 == 0 { -track } else { track };
        polys.push(f.along(a, b, off)?);
    }
    Some(())
}

/// Zig-zag folds: two straight panels per leaf, bulging to the swing side.
fn push_bifold_door(polys: &mut Lines, o: &Opening, f: &OpeningFrame, leaves: usize) -> Option<()> {
    f.push_jambs(polys)?;
    let panels = leaves * 2;
    let pw = f.width / panels as f64;
    let bulge = f.half * 0.8 * if o.swing == Swing::In { 1.0 } else { -1.0 };
    for k in 0..panels {
        let (o0, o1) = if k % 2 == 0 { (0.0, bulge) } else { (bulge, 0.0) };
        let t0 = f.finished_start + k as f64 * pw;
        polys.push(vec![f.point(t0, o0)?, f.point(t0 + pw, o1)?]);
    }
    Some(())
}

/// Swing and dual-swing: one arc per leaf, or per leaf and side for a dual-swing.
fn push_swing_door(polys: &mut Lines, o: &Opening, f: &OpeningFrame, leaves: usize, dual: bool) -> Option<()> {
    f.push_jambs(polys)?;
    let lw = f.width / leaves as f64;
    let segs = if leaves * if dual { 2 } else { 1 } <= 4 { 16usize } else { 8 };
    let sides: &[f64] = if dual {
        &[1.0, -1.0]
    } else if o.swing == Swing::In {
        &[1.0]
    } else {
        &[-1.0]
    };
    for i in 0..leaves {
        // Outer leaves hang from the jambs; the middle leaf of an odd count follows the hinge.
        let left = if leaves % 2 == 1 && i == leaves / 2 { o.hinge == Hinge::Left } else { i < leaves / 2 };
        let s0 = f.finished_start + i as f64 * lw;
        let (hinge_t, tip_t, start_ang, hs) = if left { (s0, s0 + lw, 0.0, 1.0) } else { (s0 + lw, s0, PI, -1.0) };
        let hinge_pt = f.point(hinge_t, 0.0)?;
        let tip = f.point(tip_t, 0.0)?;
        let (dir, perp, lw) = f.leaf_frame(hinge_pt, tip, left, lw);
        polys.push(vec![hinge_pt, tip]);
        for s in sides {
            polys.push(arc(hinge_pt, dir, perp, lw, start_ang, hs * s * PI / 2.0, segs)?);
        }
    }
    Some(())
}

/// A window's frame, its sashes' glass lines and what projects from the wall.
fn push_window(polys: &mut Lines, o: &Opening, f: &OpeningFrame) -> Option<()> {
    f.push_jambs(polys)?;
    f.push_faces(polys)?;
    let (op, sashes) = match o.opening_type() {
        OpeningType::Window(w) => (w.operation, w.sashes.clamp(1, 9) as usize),
        _ => (WindowOperation::Fixed, 1),
    };
    if op == WindowOperation::Slider {
        push_slider_sashes(polys, f, sashes)?;
    } else {
        // One centre glass line per sash; hinged sashes also get a mullion tick between them.
        let sw = f.width / sashes as f64;
        for i in 0..sashes {
            let t0 = f.finished_start + i as f64 * sw;
            polys.push(f.along(t0, t0 + sw, 0.0)?);
        }
        if matches!(op, WindowOperation::Casement | WindowOperation::Awning | WindowOperation::Hopper) {
            for i in 1..sashes {
                let t = f.finished_start + i as f64 * sw;
                polys.push(vec![f.point(t, -f.half * 0.5)?, f.point(t, f.half * 0.5)?]);
            }
        }
    }
    // A bay, box or bow stands out from the wall's exterior face, the RIGHT side of
    // start → end — the opposite of the wall's left normal — so the two ends are read
    // off that face in the reversed order, whose left normal points out of the wall,
    // and the seat line stays on the room side.
    if let OpeningType::Window(w) = o.opening_type() {
        if w.projection != Projection::Flat {
            let a = f.point(f.finished_end, -f.half)?;
            let b = f.point(f.finished_start, -f.half)?;
            let seat_a = f.point(f.finished_end, f.half)?;
            let seat_b = f.point(f.finished_start, f.half)?;
            push_projection(polys, &w, a, b, seat_a, seat_b)?;
        }
    }
    Some(())
}

/// A slider's glass lines. Every window's glass line sits on the wall centre line (phase 8 finds a window
/// by it), so a slider's overlapping sashes are collinear segments split at their
/// meeting points instead of two offset tracks.
fn push_slider_sashes(polys: &mut Lines, f: &OpeningFrame, sashes: usize) -> Option<()> {
    let sw = f.width / sashes as f64;
    let sl = if sashes == 1 { f.width } else { (sw * 1.2).min(f.width) };
    let mut spans: Vec<(f64, f64)> = Vec::with_capacity(sashes);
    for i in 0..sashes {
        let start = if sashes == 1 { f.finished_start } else { f.finished_start + i as f64 * (f.width - sl) / (sashes as f64 - 1.0) };
        spans.push((start, start + sl));
    }
    spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    for (s, e) in &spans {
        polys.push(f.along(*s, *e, 0.0)?);
    }
    Some(())
}

/// Merged, sorted rough (cut) spans of every opening on `host`.
///
/// Returns `(start, end)` pairs in metres from the wall start.  Overlapping
/// or touching rough spans are merged into a single interval.  Openings with
/// non-finite values are silently skipped.
pub fn poché_gaps(model: &ArchModel, host: ArchId) -> Vec<(f64, f64)> {
    let mut intervals: Vec<(f64, f64)> = Vec::new();
    for o in model.openings_on(host) {
        if o.kind == OpeningKind::Niche {
            continue;
        }
        if !o.offset.is_finite() || !o.width.is_finite() || !o.rough_width.is_finite() {
            continue;
        }
        if o.width <= 0.0 || o.rough_width <= 0.0 {
            continue;
        }
        let rough_start = crate::opening::rough_offset(o);
        let rough_end = rough_start + o.rough_width;
        if rough_start.is_finite() && rough_end.is_finite() {
            intervals.push((rough_start, rough_end));
        }
    }
    if intervals.is_empty() {
        return Vec::new();
    }
    intervals.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for &(s, e) in &intervals {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                if e > last.1 {
                    last.1 = e;
                }
            } else {
                merged.push((s, e));
            }
        } else {
            merged.push((s, e));
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArchModel, Wall};
    use cadcraft_geom::Vec2;

    fn test_wall(model: &mut ArchModel, start: Vec2, end: Vec2, thickness: f64) -> ArchId {
        model.push_wall(Wall { start, end, thickness, ..Wall::default() })
    }

    fn opening_on(model: &mut ArchModel, host: ArchId, offset: f64, width: f64, kind: OpeningKind, style: &str) -> usize {
        let mut o = Opening::new(host, offset, width, 2.0, kind);
        o.style = style.to_string();
        let idx = model.openings.len();
        model.push_opening(o);
        idx
    }

    /// A bow window with an explicit type, so the plan can be judged on its sash count and depth.
    fn bow_window_on(model: &mut ArchModel, host: ArchId, offset: f64, width: f64, sashes: u8) -> usize {
        let idx = opening_on(model, host, offset, width, OpeningKind::Window, "bow");
        let table = match cadcraft_doc::arch::opening_type::type_for_style(OpeningKind::Window, "bow", width) {
            Some(OpeningType::Window(w)) => w,
            _ => WindowType::default(),
        };
        model.openings[idx].window_type = Some(WindowType {
            operation: WindowOperation::Fixed,
            projection: table.projection,
            projection_depth: 0.6,
            side_angle: 0.0,
            sashes,
            ..WindowType::default()
        });
        idx
    }

    fn assert_finite(s: &Symbol) {
        for poly in &s.polylines {
            for p in poly {
                assert!(p.is_finite(), "symbol has a non-finite vertex");
            }
        }
    }

    fn arcs(s: &Symbol) -> Vec<&Vec<Vec2>> {
        s.polylines.iter().filter(|p| p.len() >= 8).collect()
    }

    fn typed_door(m: &mut ArchModel, h: ArchId, width: f64, op: DoorOperation, leaves: u8) -> usize {
        let idx = opening_on(m, h, 3.0, width, OpeningKind::Door, "hinged");
        m.openings[idx].door_type = Some(cadcraft_doc::arch::DoorType { operation: op, leaves, leaves_set: true, ..Default::default() });
        idx
    }

    fn typed_window(m: &mut ArchModel, h: ArchId, width: f64, op: WindowOperation, sashes: u8) -> usize {
        let idx = opening_on(m, h, 3.0, width, OpeningKind::Window, "casement");
        m.openings[idx].window_type = Some(cadcraft_doc::arch::WindowType { operation: op, sashes, ..Default::default() });
        idx
    }

    #[test]
    fn a_shuttered_window_draws_its_two_footprints_outside_the_face() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 5.0, 1.2, OpeningKind::Window, "slider");
        m.openings[idx].casing_sides = cadcraft_doc::arch::OpeningSides::NONE;
        m.openings[idx].shutters = Some(cadcraft_doc::arch::Shutters::default());
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        let rects: Vec<&Vec<Vec2>> = s.polylines.iter().filter(|p| p.len() == 5 && p.first() == p.last()).collect();
        assert_eq!(rects.len(), 2, "{:?}", s.polylines);
        for (rect, (x0, x1)) in rects.iter().zip([(3.77, 4.37), (5.63, 6.23)]) {
            let xs: Vec<f64> = rect.iter().map(|p| p.x).collect();
            let ys: Vec<f64> = rect.iter().map(|p| p.y).collect();
            assert!((xs.iter().copied().fold(f64::INFINITY, f64::min) - x0).abs() < 1e-9, "{xs:?}");
            assert!((xs.iter().copied().fold(f64::NEG_INFINITY, f64::max) - x1).abs() < 1e-9, "{xs:?}");
            assert!((ys.iter().copied().fold(f64::INFINITY, f64::min) + 0.145).abs() < 1e-9, "{ys:?}");
            assert!((ys.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 0.105).abs() < 1e-9, "{ys:?}");
        }
        // Without shutters the same window draws no footprint.
        m.openings[idx].shutters = None;
        let plain = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert!(plain.polylines.iter().all(|p| p.len() != 5 || p.first() != p.last()));
    }

    #[test]
    fn a_dual_swing_door_has_an_arc_on_each_side() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 0.9, DoorOperation::DualSwing, 1);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        let a = arcs(&s);
        assert_eq!(a.len(), 2, "{:?}", s.polylines);
        let ys: Vec<f64> = a.iter().map(|p| p[p.len() - 1].y).collect();
        assert!(ys[0] * ys[1] < 0.0, "arcs on the same side: {ys:?}");
    }

    #[test]
    fn a_hinged_pair_has_two_arcs() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 1.8, DoorOperation::Swing, 2);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        let a = arcs(&s);
        assert_eq!(a.len(), 2, "{:?}", s.polylines);
        // The two arcs meet in the middle of the opening.
        let mid = 3.0;
        assert!((a[0][0].x - mid).abs() < 1e-9 && (a[1][0].x - mid).abs() < 1e-9, "closed tips meet in the middle");
        assert!(a[0][a[0].len() - 1].x < mid && a[1][a[1].len() - 1].x > mid, "hinges at the two jambs");
    }

    #[test]
    fn a_casement_is_not_drawn_as_a_slider() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let c = opening_on(&mut m, h, 3.0, 1.0, OpeningKind::Window, "casement");
        let sl = opening_on(&mut m, h, 6.0, 1.0, OpeningKind::Window, "slider");
        let sc = opening_symbol(&m, &m.openings[c]).unwrap();
        let ss = opening_symbol(&m, &m.openings[sl]).unwrap();
        assert_eq!(sc.polylines.len(), 5, "{:?}", sc.polylines);
        assert_eq!(ss.polylines.len(), 6, "{:?}", ss.polylines);
        // Both read as glass lines on the wall centre line; the casement adds its mullion tick.
        assert!(sc.polylines.iter().skip(4).all(|p| p.iter().all(|q| q.y.abs() < 1e-9)));
        assert!(ss.polylines.iter().skip(4).all(|p| p.iter().all(|q| q.y.abs() < 1e-9)));
    }

    /// Every window's glass lines lie on the wall centre line, whatever the operation: the phase-8
    /// detector finds a window by a glass line between the two rough-opening jambs.
    #[test]
    fn every_window_glass_line_is_on_the_wall_centre_line() {
        for (style, width) in [("slider", 1.0), ("casement", 1.0), ("awning", 1.2), ("hopper", 0.8), ("picture", 1.0), ("fixed", 1.5)] {
            let mut m = ArchModel::default();
            let h = test_wall(&mut m, Vec2::new(1.0, 2.0), Vec2::new(11.0, 2.0), 0.2);
            let idx = opening_on(&mut m, h, 3.0, width, OpeningKind::Window, style);
            let s = opening_symbol(&m, &m.openings[idx]).unwrap();
            assert_finite(&s);
            let glass: Vec<&Vec<Vec2>> = s.polylines.iter().skip(4).filter(|p| p.len() == 2).collect();
            assert!(!glass.is_empty(), "{style}: no glass line in {:?}", s.polylines);
            // The offset in the wall frame: the wall starts at y = 2.0 here, so the test measures
            // how far each vertex sits from the centre line, never its world y.
            let base = m.wall(h).unwrap().start;
            let dir = crate::wall::wall_dir(m.wall(h).unwrap()).unwrap();
            for p in glass {
                for q in p {
                    let dx = q.x - base.x;
                    let dy = q.y - base.y;
                    let off = (dx * dir.y - dy * dir.x).abs();
                    assert!(off < 1e-9, "{style}: glass line {p:?} off the centre line by {off}");
                }
            }
        }
    }

    #[test]
    fn a_bifold_has_no_arcs() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 1.5, DoorOperation::Bifold, 2);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert!(arcs(&s).is_empty());
        assert!(s.polylines.len() > 2 && s.polylines.iter().all(|p| p.len() == 2), "{:?}", s.polylines);
    }

    #[test]
    fn a_label_never_changes_the_symbol() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 0.9, DoorOperation::Swing, 1);
        let base = opening_symbol(&m, &m.openings[idx]).unwrap().polylines;
        for label in ["sliding", "fixed bifold pocket", "shower", "Front slider casement"] {
            m.openings[idx].style = label.to_string();
            assert_eq!(opening_symbol(&m, &m.openings[idx]).unwrap().polylines, base, "{label}");
        }
        let w = opening_on(&mut m, h, 6.0, 1.0, OpeningKind::Window, "x");
        m.openings[w].window_type = Some(cadcraft_doc::arch::WindowType { operation: WindowOperation::Casement, ..Default::default() });
        let base = opening_symbol(&m, &m.openings[w]).unwrap().polylines;
        m.openings[w].style = "slider".to_string();
        assert_eq!(opening_symbol(&m, &m.openings[w]).unwrap().polylines, base);
    }

    #[test]
    fn hinged_door_symbol_has_a_sampled_swing_arc() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 0.9, OpeningKind::Door, "hinged");
        let o = &m.openings[idx];
        let s = opening_symbol(&m, o).unwrap();
        assert_finite(&s);
        assert_eq!(s.layer, "A-DOOR");
        assert_eq!(s.polylines.len(), 4);
        assert!(s.polylines.iter().any(|p| p.len() == 17), "no 17-point arc polyline found");

        let hinge = &s.polylines[2][0];
        let arc = &s.polylines[3];
        for pt in arc {
            let d = hinge.dist(*pt);
            assert!((d - o.width).abs() < 0.02, "arc radius {} != expected ~{} (width)", d, o.width);
        }
    }

    #[test]
    fn fixed_door_symbol_has_no_swing_arc() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 0.9, OpeningKind::Door, "fixed");
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert_finite(&s);
        assert!(s.polylines.iter().all(|p| p.len() == 2), "fixed door should have only straight lines, no swing arc");
    }

    #[test]
    fn door_swing_flips_with_the_hinge_and_swing() {
        let mut m1 = ArchModel::default();
        let h1 = test_wall(&mut m1, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let i1 = opening_on(&mut m1, h1, 3.0, 0.9, OpeningKind::Door, "hinged");
        m1.openings[i1].hinge = Hinge::Left;
        m1.openings[i1].swing = Swing::In;
        let s1 = opening_symbol(&m1, &m1.openings[i1]).unwrap();

        let mut m2 = ArchModel::default();
        let h2 = test_wall(&mut m2, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let i2 = opening_on(&mut m2, h2, 3.0, 0.9, OpeningKind::Door, "hinged");
        m2.openings[i2].hinge = Hinge::Right;
        m2.openings[i2].swing = Swing::Out;
        let s2 = opening_symbol(&m2, &m2.openings[i2]).unwrap();

        assert_finite(&s1);
        assert_finite(&s2);

        let leaf1 = &s1.polylines[2];
        let leaf2 = &s2.polylines[2];
        assert!((leaf1[1].x - leaf1[0].x) > 0.3, "left-hinged leaf should run +x");
        assert!((leaf2[1].x - leaf2[0].x) < -0.3, "right-hinged leaf should run -x");

        let arc1_end = s1.polylines[3].last().unwrap();
        let arc2_end = s2.polylines[3].last().unwrap();
        assert!((arc1_end.y - arc2_end.y).abs() > 0.4, "swing flip not reflected: arc-end y diff = {:.6}", (arc1_end.y - arc2_end.y).abs());
    }

    #[test]
    fn sliding_door_symbol_uses_overlapping_leaf_lines() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 1.0, OpeningKind::Door, "sliding");
        let o = &m.openings[idx];
        let s = opening_symbol(&m, o).unwrap();
        assert_finite(&s);
        assert_eq!(s.polylines.len(), 4);
        assert!(s.polylines.iter().all(|p| p.len() == 2));

        for i in [2usize, 3] {
            let l = &s.polylines[i];
            let dx = (l[1].x - l[0].x).abs();
            let dy = (l[1].y - l[0].y).abs();
            assert!(dx > 0.5, "leaf line {} too short in x: {:.6}", i, dx);
            assert!(dx > dy * 10.0, "leaf line {} not parallel to wall: dx={} dy={}", i, dx, dy);
        }
    }

    #[test]
    fn a_door_styled_sliding_draws_leaves_not_a_swing() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 1.8, OpeningKind::Door, "sliding");
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert_eq!(s.polylines.len(), 4, "{:?}", s.polylines);
        assert!(s.polylines.iter().all(|p| p.len() == 2), "a sliding door has no swing arc: {:?}", s.polylines);
    }

    #[test]
    fn window_symbol_has_frame_and_glass_lines() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 1.0, OpeningKind::Window, "picture");
        let o = &m.openings[idx];
        let s = opening_symbol(&m, o).unwrap();
        assert_finite(&s);
        assert_eq!(s.polylines.len(), 5, "window (picture) should have 5 polylines");
        assert_eq!(s.layer, "A-GLAZ");
    }

    #[test]
    fn garage_and_cased_openings_produce_symbols() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let gi = opening_on(&mut m, h, 2.0, 2.0, OpeningKind::GarageDoor, "garage");
        let ci = opening_on(&mut m, h, 6.0, 0.5, OpeningKind::CasedOpening, "cased");

        let s_garage = opening_symbol(&m, &m.openings[gi]).unwrap();
        assert_finite(&s_garage);
        assert_eq!(s_garage.polylines.len(), 4, "garage should produce 4 parallel panel lines");
        assert!(s_garage.polylines.iter().all(|p| p.len() == 2));

        let s_cased = opening_symbol(&m, &m.openings[ci]).unwrap();
        assert_finite(&s_cased);
        assert_eq!(s_cased.polylines.len(), 2, "cased opening should produce 2 jamb lines only");
    }

    #[test]
    fn poché_gaps_merge_overlapping_spans() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);

        opening_on(&mut m, h, 1.0, 1.0, OpeningKind::Window, "picture");
        opening_on(&mut m, h, 1.8, 1.0, OpeningKind::Window, "picture");
        opening_on(&mut m, h, 6.0, 1.0, OpeningKind::Window, "picture");

        let gaps = poché_gaps(&m, h);
        assert_eq!(gaps.len(), 2, "expected 2 merged gaps; got {} gaps: {:?}", gaps.len(), gaps);
        assert!((gaps[0].0 - 0.44).abs() < 1e-6, "gap[0].start = {}", gaps[0].0);
        assert!((gaps[0].1 - 2.36).abs() < 1e-6, "gap[0].end = {}", gaps[0].1);
        assert!((gaps[1].0 - 5.44).abs() < 1e-6, "gap[1].start = {}", gaps[1].0);
        assert!((gaps[1].1 - 6.56).abs() < 1e-6, "gap[1].end = {}", gaps[1].1);
        assert!(gaps[0].1 <= gaps[1].0, "merged gaps still overlap");
    }

    #[test]
    fn symbol_is_none_for_a_missing_host() {
        let mut m = ArchModel::default();
        let _ = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        opening_on(&mut m, ArchId(999), 0.0, 0.9, OpeningKind::Door, "hinged");
        let o = &m.openings[m.openings.len() - 1];
        let s = opening_symbol(&m, o);
        assert!(s.is_none(), "expected None for missing host wall");
    }

    #[test]
    fn symbol_is_none_for_zero_thickness_wall() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.0);
        let idx = opening_on(&mut m, h, 3.0, 0.9, OpeningKind::Door, "hinged");
        let o = &m.openings[idx];
        let s = opening_symbol(&m, o);
        assert!(s.is_none(), "expected None for zero-thickness wall");
    }

    #[test]
    fn symbol_is_none_for_zero_length_wall() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::new(5.0, 5.0), Vec2::new(5.0, 5.0), 0.2);
        let idx = opening_on(&mut m, h, 0.0, 0.9, OpeningKind::Door, "hinged");
        let o = &m.openings[idx];
        let s = opening_symbol(&m, o);
        assert!(s.is_none(), "expected None for zero-length wall");
    }

    #[test]
    fn slider_window_has_six_polylines() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 1.0, OpeningKind::Window, "slider");
        let o = &m.openings[idx];
        let s = opening_symbol(&m, o).unwrap();
        assert_finite(&s);
        assert_eq!(s.polylines.len(), 6, "slider window should have 6 polylines");
        assert_eq!(s.layer, "A-GLAZ");
    }

    #[test]
    fn poché_gaps_empty_for_no_openings() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let gaps = poché_gaps(&m, h);
        assert!(gaps.is_empty(), "expected empty gaps for wall with no openings");
    }

    #[test]
    fn poché_gaps_skips_non_finite_openings() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);

        // Add an opening with NaN offset — should be skipped
        let mut o1 = Opening::new(h, 1.0, 1.0, 2.0, OpeningKind::Window);
        o1.offset = f64::NAN;
        o1.style = "picture".to_string();
        m.push_opening(o1);

        // Add a valid opening
        opening_on(&mut m, h, 5.0, 1.0, OpeningKind::Window, "picture");

        let gaps = poché_gaps(&m, h);
        assert_eq!(gaps.len(), 1, "expected 1 gap (NaN opening skipped)");
    }

    #[test]
    fn symbol_handles_nan_offset_with_default() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, f64::NAN, 0.9, OpeningKind::Door, "hinged");
        let o = &m.openings[idx];
        let s = opening_symbol(&m, o).unwrap();
        assert_finite(&s);
        // With NaN offset, the default 0.0 is used
        assert_eq!(s.polylines.len(), 4, "hinged door with NaN offset should have 4 polylines");
    }

    #[test]
    fn symbol_handles_large_values() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(1000000.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 500000.0, 100.0, OpeningKind::Door, "hinged");
        let o = &m.openings[idx];
        let s = opening_symbol(&m, o).unwrap();
        assert_finite(&s);
        // 100 m wide: a pair of leaves, so two jambs, two leaf lines and two arcs.
        assert_eq!(s.polylines.len(), 6);
    }

    #[test]
    fn poche_gaps_skip_niches() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        opening_on(&mut m, h, 4.0, 0.6, OpeningKind::Niche, "niche");
        assert!(poché_gaps(&m, h).is_empty());
        opening_on(&mut m, h, 7.0, 0.9, OpeningKind::Door, "hinged");
        assert_eq!(poché_gaps(&m, h).len(), 1);
    }

    #[test]
    fn niche_has_no_symbol() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 4.0, 0.6, OpeningKind::Niche, "niche");
        assert!(opening_symbol(&m, &m.openings[idx]).is_none());
    }

    #[test]
    fn poché_gap_and_symbol_agree_for_a_frameless_shower_door() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.01);
        let idx = opening_on(&mut m, h, 5.0, 0.7, OpeningKind::Door, "shower");
        // The shower command writes the exact cut back into the rough size.
        m.openings[idx].rough_width = 0.7;
        m.openings[idx].rough_height = 1.9;

        let gaps = poché_gaps(&m, h);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert!((gaps[0].0 - 4.65).abs() < 1e-9 && (gaps[0].1 - 5.35).abs() < 1e-9, "gap {:?} is not the exact cut", gaps[0]);

        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert_eq!(s.polylines.len(), 3, "leaf and two arcs, no jambs: {:?}", s.polylines);
        let leaf = &s.polylines[0];
        assert!((leaf[1].x - leaf[0].x - 0.7).abs() < 1e-9, "the leaf line spans the width: {leaf:?}");
        for arc in s.polylines.iter().skip(1) {
            for p in arc {
                assert!((p.dist(leaf[0]) - 0.7).abs() < 1e-6, "arc radius {} is not the width", p.dist(leaf[0]));
            }
        }

        // A niche beside it leaves no through gap, whatever its rough size.
        let n = opening_on(&mut m, h, 2.0, 0.6, OpeningKind::Niche, "niche");
        assert!(opening_symbol(&m, &m.openings[n]).is_none());
        assert_eq!(poché_gaps(&m, h).len(), 1, "a niche is not a through gap");
    }

    #[test]
    fn shower_symbol_has_two_swing_arcs() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.01);
        let idx = opening_on(&mut m, h, 5.0, 0.7, OpeningKind::Door, "shower");
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert_finite(&s);
        assert_eq!(s.polylines.len(), 3);
        let arcs: Vec<_> = s.polylines.iter().filter(|p| p.len() == 17).collect();
        assert_eq!(arcs.len(), 2);
        assert!(arcs.iter().any(|a| a[16].y > 0.5) && arcs.iter().any(|a| a[16].y < -0.5));
    }

    /// A frameless shower door draws its leaf and one exact quarter circle on each side of the
    /// wall, whatever the offset it was handed: a hostile offset falls back to the wall's start
    /// and every arc point sits one finished width from the hinge.
    #[test]
    fn shower_arcs_are_exact_quarter_circles_of_the_width() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.01);
        let idx = opening_on(&mut m, h, f64::NAN, 0.7, OpeningKind::Door, "shower");
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert_eq!(s.polylines.len(), 3, "{:?}", s.polylines);
        let leaf = &s.polylines[0];
        assert!((leaf[0].dist(leaf[1]) - 0.7).abs() < 1e-9, "the leaf spans the width: {leaf:?}");
        let hinge = leaf[0];
        for arc in s.polylines.iter().skip(1) {
            assert_eq!(arc.len(), 17);
            for p in arc {
                assert!(p.is_finite(), "arc point is not finite");
                assert!((p.dist(hinge) - 0.7).abs() < 1e-9, "arc radius {} is not the width", p.dist(hinge));
            }
        }
        // The two arcs leave the hinge in opposite directions across the wall.
        let ends: Vec<f64> = s.polylines.iter().skip(1).map(|a| a[16].y).collect();
        assert!(ends[0] * ends[1] < 0.0 || ends.iter().all(|y| *y == 0.0), "arc ends: {ends:?}");
    }

    /// Two rough spans that exactly touch merge into one gap, as overlapping ones do: the merge
    /// rule is `s <= last.1`, so a boundary a script computes from the spans is not left as two
    /// gaps touching at a point.
    #[test]
    fn poché_gaps_merge_spans_that_exactly_touch() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        for offset in [3.0, 4.0] {
            let mut o = Opening::new(h, offset, 1.0, 2.0, OpeningKind::Window);
            // The exact cut, so the spans are [2.5, 3.5] and [3.5, 4.5].
            o.rough_width = 1.0;
            m.push_opening(o);
        }
        let gaps = poché_gaps(&m, h);
        assert_eq!(gaps.len(), 1, "touching spans merge into one gap: {gaps:?}");
        assert!((gaps[0].0 - 2.5).abs() < 1e-12 && (gaps[0].1 - 4.5).abs() < 1e-12, "gap {:?} is not 2.5..4.5", gaps[0]);

        // A hostile opening is skipped, and a niche leaves no gap at all.
        let mut hostile = Opening::new(h, 6.0, 1.0, 2.0, OpeningKind::Window);
        hostile.rough_width = f64::NAN;
        m.push_opening(hostile);
        m.push_opening(Opening { host: h, offset: 7.0, width: 0.6, kind: OpeningKind::Niche, ..Opening::default() });
        assert_eq!(poché_gaps(&m, h), vec![(2.5, 4.5)], "{:?}", poché_gaps(&m, h));
    }

    /// A niche never opens a through gap whatever its rough size says, and an opening with a
    /// non-finite rough width is skipped rather than read: the gaps are the real openings only.
    #[test]
    fn poché_gaps_ignore_a_niche_and_a_hostile_neighbour() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);

        let mut niche = Opening::new(h, 4.0, 0.6, 0.9, OpeningKind::Niche);
        niche.rough_width = f64::NAN;
        m.push_opening(niche);
        let mut bad = Opening::new(h, 7.0, 0.9, 2.1, OpeningKind::Door);
        bad.rough_width = f64::INFINITY;
        m.push_opening(bad);
        assert!(poché_gaps(&m, h).is_empty(), "a niche is not a gap and a hostile width is skipped");

        m.push_opening(Opening::new(h, 7.0, 0.9, 2.1, OpeningKind::Door));
        let gaps = poché_gaps(&m, h);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert!((gaps[0].0 - 6.49).abs() < 1e-9 && (gaps[0].1 - 7.51).abs() < 1e-9, "{gaps:?}");
    }

    /// A bay's plan reaches its depth past the wall's exterior face: the wall runs along +x at
    /// y = 0 with a 0.2 m thickness, so the exterior face is at y = -0.1 (the right side of
    /// start → end) and a 0.6 m bay tops out at y = -0.7.
    #[test]
    fn a_bay_symbol_reaches_its_depth() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 4.0, 2.4, OpeningKind::Window, "bay");
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        let reach = s.polylines.iter().flat_map(|p| p.iter()).map(|p| p.y).fold(f64::INFINITY, f64::min);
        assert!((reach + 0.7).abs() < 1e-6, "the bay's plan reaches y = {reach}, not its 0.6 m depth past the exterior face");
    }

    /// A projecting window's plan outline lies outside the wall's exterior face — the right side of
    /// start → end, whichever way the wall runs — and its seat line stays on the room face.
    #[test]
    fn plan_outline_lies_outside_the_exterior_face() {
        let (depth, face) = (0.6, 0.1);
        for (start, end) in [(Vec2::ZERO, Vec2::new(10.0, 0.0)), (Vec2::new(10.0, 0.0), Vec2::ZERO)] {
            let mut m = ArchModel::default();
            let h = test_wall(&mut m, start, end, 0.2);
            let idx = opening_on(&mut m, h, 4.0, 2.4, OpeningKind::Window, "bay");
            let s = opening_symbol(&m, &m.openings[idx]).unwrap();
            // The exterior normal of a wall along +x is (0, -1), and of one along -x is (0, 1).
            let out = if start.x < end.x { (|p: &Vec2| -p.y) } else { (|p: &Vec2| p.y) };
            let mut reach = (f64::NEG_INFINITY, f64::INFINITY);
            for poly in &s.polylines {
                for p in poly {
                    reach = (reach.0.max(out(p)), reach.1.min(out(p)));
                }
            }
            assert!((reach.0 - (face + depth)).abs() < 1e-6, "the bay's outline reaches {:?} past the exterior face", reach.0);
            assert!((reach.1 + face).abs() < 1e-6, "the seat line is not on the room face: {:?}", reach.1);
        }
    }

    /// A bow draws one outer line and one glass line per arc panel, over the flat unit lines in
    /// the wall (the four frame lines and one glass line per sash) and the seat line on the
    /// room side.
    #[test]
    fn a_bow_symbol_has_one_line_per_panel() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 1.2, OpeningKind::Window, "bow");
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        let sashes = m.openings[idx].window_type().map(|w| w.sashes as usize).unwrap_or(1);
        let panels = sashes.max(2);
        let unit = 4 + sashes;
        assert_eq!(s.polylines.len(), unit + 2 * panels + 1, "{:?}", s.polylines);
        assert!(s.polylines.iter().all(|p| p.len() == 2), "{:?}", s.polylines);
    }

    /// A bow's plan outline reaches its projection depth past the exterior face.
    #[test]
    fn a_bow_plan_outline_reaches_its_depth() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = bow_window_on(&mut m, h, 3.0, 1.2, 5);
        let s = opening_symbol(&m, &m.openings[idx]).expect("bow symbol");
        let face = m.wall(h).expect("wall").thickness / 2.0;
        let reach = s.polylines.iter().flat_map(|p| p.iter()).map(|p| -p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!((reach - (face + 0.6)).abs() < 0.03, "the bow's plan reaches {reach}, not its 0.6 m depth past the exterior face");
    }

    /// A bow draws one outer panel line and one glass line per sash, plus the seat line.
    #[test]
    fn a_bow_plan_outline_has_one_panel_per_sash() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = bow_window_on(&mut m, h, 3.0, 1.2, 5);
        let s = opening_symbol(&m, &m.openings[idx]).expect("bow symbol");
        let sashes = m.openings[idx].window_type().map(|w| w.sashes as usize).expect("bow sashes");
        let unit = 4 + sashes;
        assert_eq!(s.polylines.len(), unit + 2 * sashes + 1, "{:?}", s.polylines);
        assert_eq!(s.polylines.iter().skip(unit).take(2 * sashes).step_by(2).count(), sashes, "one outer panel per sash");
    }

    /// A bow with one sash splits its arc into two panels (the rule is sashes.max(2)), so the
    /// outline still reaches the full depth.
    #[test]
    fn a_bow_with_one_sash_uses_two_panels() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = bow_window_on(&mut m, h, 3.0, 1.2, 1);
        let s = opening_symbol(&m, &m.openings[idx]).expect("bow symbol");
        let sashes = m.openings[idx].window_type().map(|w| w.sashes as usize).expect("bow sashes");
        let panels = sashes.max(2);
        let unit = 4 + sashes;
        assert_eq!(s.polylines.len(), unit + 2 * panels + 1, "{:?}", s.polylines);
        let face = m.wall(h).expect("wall").thickness / 2.0;
        let reach = s.polylines.iter().flat_map(|p| p.iter()).map(|p| -p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!((reach - (face + 0.6)).abs() < 0.03, "the bow's plan reaches {reach}, not its 0.6 m depth");
    }

    /// A bow with a non-finite projection depth has no symbol: the non-finite vertex is caught by
    /// the final finiteness check, not by projection_panels.
    #[test]
    fn a_bow_with_nan_depth_has_no_symbol() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 1.2, OpeningKind::Window, "bow");
        m.openings[idx].window_type = Some(cadcraft_doc::arch::WindowType {
            operation: WindowOperation::Fixed,
            projection: cadcraft_doc::arch::opening_type::Projection::Bow,
            projection_depth: f64::NAN,
            side_angle: 0.0,
            sashes: 5,
            ..Default::default()
        });
        let s = opening_symbol(&m, &m.openings[idx]);
        assert!(s.is_none(), "bow with NaN depth should have no symbol");
    }

    /// A bow with many sashes (the u8 maximum) still reaches its full depth: the symbol code does
    /// not clamp the panel count. The flat glass lines in the wall are clamped to 9, but the bow's
    /// projection panels are not clamped by the symbol code (projection_panels may return fewer
    /// than requested based on the geometry).
    #[test]
    fn a_bow_with_many_sashes_stays_bounded() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = bow_window_on(&mut m, h, 3.0, 1.2, 255);
        let s = opening_symbol(&m, &m.openings[idx]).expect("bow symbol with 255 sashes");
        let sashes = m.openings[idx].window_type().map(|w| w.sashes as usize).expect("bow sashes");
        let unit_glass = sashes.min(9);
        let unit = 4 + unit_glass;
        // The projection adds at least 2 panels (one outer and one glass line each) plus the seat line.
        let projection_polys = s.polylines.len() - unit;
        assert!(projection_polys >= 5, "the bow should have at least 2 projection panels: {projection_polys} polylines");
        let panels = (projection_polys - 1) / 2;
        assert!(panels <= sashes, "the bow should have at most one panel per sash: {panels} > {sashes}");
        let face = m.wall(h).expect("wall").thickness / 2.0;
        let reach = s.polylines.iter().flat_map(|p| p.iter()).map(|p| -p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!((reach - (face + 0.6)).abs() < 0.03, "the bow's plan reaches {reach}, not its 0.6 m depth");
    }

    /// A three-leaf swing door draws three arcs: the two outer leaves hang from the jambs,
    /// the middle leaf follows the hinge.
    #[test]
    fn a_three_leaf_swing_door_has_three_arcs() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 2.7, DoorOperation::Swing, 3);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        let a = arcs(&s);
        assert_eq!(a.len(), 3, "{:?}", s.polylines);
    }

    /// A four-leaf swing door draws four arcs: two on each side, meeting at the centre.
    #[test]
    fn a_four_leaf_swing_door_has_four_arcs() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 3.6, DoorOperation::Swing, 4);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        let a = arcs(&s);
        assert_eq!(a.len(), 4, "{:?}", s.polylines);
    }

    /// A dual-swing pair draws four arcs: each leaf swings both ways.
    #[test]
    fn a_dual_swing_pair_has_four_arcs() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 1.8, DoorOperation::DualSwing, 2);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        let a = arcs(&s);
        assert_eq!(a.len(), 4, "{:?}", s.polylines);
    }

    /// A pocket door pair draws two leaf lines running into the wall, one each side.
    #[test]
    fn a_pocket_door_pair_has_two_leaf_lines() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 1.8, DoorOperation::Pocket, 2);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        // Two jambs + two leaf lines = 4 polylines, all straight.
        assert_eq!(s.polylines.len(), 4, "{:?}", s.polylines);
        assert!(s.polylines.iter().all(|p| p.len() == 2), "{:?}", s.polylines);
    }

    /// An overhead door draws four parallel horizontal lines across the opening.
    #[test]
    fn an_overhead_door_has_four_parallel_lines() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_door(&mut m, h, 2.4, DoorOperation::Overhead, 1);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        // Four parallel lines, all horizontal (same y for both endpoints).
        assert_eq!(s.polylines.len(), 4, "{:?}", s.polylines);
        for p in &s.polylines {
            assert_eq!(p.len(), 2);
            assert!((p[0].y - p[1].y).abs() < 1e-9, "line not horizontal: {p:?}");
        }
    }

    /// A three-sash casement window draws three glass lines and two mullion ticks.
    #[test]
    fn a_three_sash_casement_has_mullion_ticks() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = typed_window(&mut m, h, 2.4, WindowOperation::Casement, 3);
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        // 4 frame lines + 3 glass lines + 2 mullion ticks = 9 polylines.
        assert_eq!(s.polylines.len(), 9, "{:?}", s.polylines);
        // The two mullion ticks are vertical (same x for both endpoints).
        let ticks: Vec<&Vec<Vec2>> = s.polylines.iter().skip(7).collect();
        for t in ticks {
            assert!((t[0].x - t[1].x).abs() < 1e-9, "tick not vertical: {t:?}");
        }
    }

    /// A window with NaN width falls back to the default width and still draws.
    #[test]
    fn a_window_with_nan_width_falls_back_to_default() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, f64::NAN, OpeningKind::Window, "fixed");
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert_finite(&s);
        assert_eq!(s.polylines.len(), 5, "{:?}", s.polylines);
    }

    /// A zero-width opening draws nothing (the symbol is None).
    #[test]
    fn a_zero_width_opening_has_no_symbol() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 0.0, OpeningKind::Door, "hinged");
        let s = opening_symbol(&m, &m.openings[idx]);
        assert!(s.is_none(), "zero-width opening should have no symbol");
    }

    /// A bow's plan outline lies outside the wall's exterior face whichever way the wall runs,
    /// and its seat line stays on the room face — the same rule the bay test checks.
    #[test]
    fn a_bow_outline_lies_outside_the_exterior_face_both_directions() {
        let (depth, face) = (0.6, 0.1);
        for (start, end) in [(Vec2::ZERO, Vec2::new(10.0, 0.0)), (Vec2::new(10.0, 0.0), Vec2::ZERO)] {
            let mut m = ArchModel::default();
            let h = test_wall(&mut m, start, end, 0.2);
            let idx = bow_window_on(&mut m, h, 4.0, 2.4, 5);
            let s = opening_symbol(&m, &m.openings[idx]).expect("bow symbol");
            let out = if start.x < end.x { (|p: &Vec2| -p.y) } else { (|p: &Vec2| p.y) };
            let mut reach = (f64::NEG_INFINITY, f64::INFINITY);
            for poly in &s.polylines {
                for p in poly {
                    reach = (reach.0.max(out(p)), reach.1.min(out(p)));
                }
            }
            assert!((reach.0 - (face + depth)).abs() < 0.03, "the bow's outline reaches {:?} past the exterior face", reach.0);
            assert!((reach.1 + face).abs() < 1e-6, "the seat line is not on the room face: {:?}", reach.1);
        }
    }

    /// A flat window's symbol stays inside the wall's poché: nothing projects.
    #[test]
    fn flat_windows_stay_inside_the_wall() {
        for style in ["fixed", "picture", "slider", "casement", "awning", "hopper", "single-hung", "double-hung"] {
            let mut m = ArchModel::default();
            let h = test_wall(&mut m, Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
            let idx = opening_on(&mut m, h, 3.0, 1.0, OpeningKind::Window, style);
            let s = opening_symbol(&m, &m.openings[idx]).unwrap();
            for poly in &s.polylines {
                for p in poly {
                    assert!(p.y.abs() <= 0.1 + 1e-9, "{style}: {p:?} is outside the wall's poché");
                }
            }
        }
    }

    #[test]
    fn fixed_door_with_grille_symbol_has_no_swing_arc() {
        let mut m = ArchModel::default();
        let h = test_wall(&mut m, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2);
        let idx = opening_on(&mut m, h, 3.0, 0.9, OpeningKind::Door, "fixed");
        m.openings[idx].grille = Some(cadcraft_doc::arch::Grille { across: 2, down: 2, top_only: false, ..Default::default() });
        let s = opening_symbol(&m, &m.openings[idx]).unwrap();
        assert_finite(&s);
        assert!(s.polylines.iter().all(|p| p.len() == 2), "fixed door with grille should have only straight lines, no swing arc");
    }

    /// The plan outline of a projecting window lies outside the wall's exterior face for every
    /// wall direction, not just ±x: the exterior face is always the right side of start → end.
    #[test]
    fn plan_outline_lies_outside_the_exterior_face_for_all_wall_directions() {
        let directions = [
            (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)),  // +x
            (Vec2::new(10.0, 0.0), Vec2::new(0.0, 0.0)),  // -x
            (Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0)),  // +y
            (Vec2::new(0.0, 10.0), Vec2::new(0.0, 0.0)),  // -y
            (Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0)), // diagonal
        ];
        for (start, end) in directions {
            let mut m = ArchModel::default();
            let h = test_wall(&mut m, start, end, 0.2);
            let idx = opening_on(&mut m, h, 4.0, 2.4, OpeningKind::Window, "bay");
            let s = opening_symbol(&m, &m.openings[idx]).unwrap();
            let dir = crate::wall::wall_dir(m.wall(h).unwrap()).unwrap();
            let exterior = Vec2::new(dir.y, -dir.x);
            let face = 0.1;
            let depth = 0.6;

            let mut max_dist = f64::NEG_INFINITY;
            let mut min_dist = f64::INFINITY;
            for poly in &s.polylines {
                for p in poly {
                    let rel = *p - start;
                    let dist = rel.dot(exterior);
                    max_dist = max_dist.max(dist);
                    min_dist = min_dist.min(dist);
                }
            }
            // The bay's plan must reach at least to the exterior face + depth (the centre panel).
            assert!(
                max_dist > face + depth - 0.01,
                "the bay's plan does not reach the exterior face (wall {:?}->{:?}, max dist {})",
                start,
                end,
                max_dist
            );
            // The seat line must not go past the room face.
            assert!(min_dist >= -face - 0.01, "the bay's plan goes past the room face (wall {:?}->{:?}, min dist {})", start, end, min_dist);
        }
    }
}
