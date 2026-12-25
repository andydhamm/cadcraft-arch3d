//! The face of a cast concrete wall: panels with joints between them, the marks of the form's
//! boards, and the holes its ties leave, worked out as plates that stand on the wall.

use cadcraft_doc::arch::{ArchId, ArchModel, CastFace, CastForm, Side, Wall};
use cadcraft_geom::Vec2;

use crate::boards::{Face, Hole, Patch, Span, between_lines, openings_on, outlines};
use crate::join::WallShape;
use crate::molding_runs::wall_z_span;

/// How far the marks of two form boards differ at most (m).
const RELIEF: f64 = 0.005;
/// Thickness of the skin behind the panels, which shows in the joints and the tie holes (m).
pub const SKIN: f64 = 0.002;
/// Most plates, and most tie holes, on one face of a wall. A larger wall has larger panels.
const MOST: usize = 4000;

/// One plate on a face: a rectangle with round holes, between two depths out of the wall.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plate {
    pub patch: Patch,
    /// Its border along the face and up, counter-clockwise, when it does not fill its rectangle.
    pub outline: Vec<Vec2>,
    /// Centres of the holes, along the face and up (absolute).
    pub holes: Vec<Vec2>,
    pub depth: (f64, f64),
}

impl Plate {
    fn new(patch: Patch, depth: (f64, f64)) -> Plate {
        Plate { patch, depth, ..Default::default() }
    }

    /// A plate with a border of its own.
    fn bent(outline: Vec<Vec2>, depth: (f64, f64)) -> Plate {
        let far = Patch::new(f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        let patch = outline.iter().fold(far, |r, p| Patch::new(r.u0.min(p.x), r.u1.max(p.x), r.z0.min(p.y), r.z1.max(p.y)));
        Plate { patch, outline, ..Plate::new(patch, depth) }
    }

    /// What `openings` leave of the rectangle `r` under the line `top`, close along their curved heads, with the
    /// `ties` (and the radius of their holes) that find room in it.
    fn cut(r: Patch, (ties, radius): (&[Vec2], f64), openings: &[Hole], top: &[Vec2], depth: (f64, f64)) -> Vec<Plate> {
        let bend = |spans: &[Span]| outlines(spans).into_iter().map(move |o| Plate::bent(o, depth)).collect::<Vec<_>>();
        let mut out: Vec<Plate> = Vec::new();
        for q in r.minus(&Hole::patches(openings)) {
            let clear = |p: &&Vec2| p.x - radius > q.u0 && p.x + radius < q.u1 && p.y - radius > q.z0 && p.y + radius < q.z1;
            let whole = Plate { holes: ties.iter().filter(clear).copied().collect(), ..Plate::new(q, depth) };
            let spans = between_lines(q, &[], top);
            let full = |s: &Span| s.top.0.min(s.top.1) > q.z1 - 1e-6;
            if top.is_empty() || (spans.iter().all(full) && spans.iter().map(|s| s.u.1 - s.u.0).sum::<f64>() > q.u1 - q.u0 - 1e-5) {
                out.push(whole);
                continue;
            }
            for cell in one_hole_each(whole) {
                for mut p in bend(&between_lines(cell.patch, &[], top)) {
                    let inside = |c: &&Vec2| {
                        (0..12).all(|k| {
                            cadcraft_geom::point_in_polygon(&p.outline, Vec2::polar(**c, radius, f64::from(k) * std::f64::consts::FRAC_PI_6))
                        })
                    };
                    p.holes = cell.holes.iter().filter(inside).copied().collect();
                    out.push(p);
                }
            }
        }
        for (part, hole) in Hole::corners(r, openings) {
            out.extend(bend(&between_lines(part, &hole.head, top)));
        }
        out
    }
}

/// `p` cut halfway between its holes until each piece has one at most.
pub fn one_hole_each(p: Plate) -> Vec<Plate> {
    let mut out = Vec::new();
    let mut todo = vec![p];
    while let Some(p) = todo.pop() {
        let first = p.holes.first().copied();
        let off = |v: &&Vec2| first.is_some_and(|f| (v.x - f.x).abs().max((v.y - f.y).abs()) > 1e-6);
        let (Some(first), Some(next)) = (first, p.holes.iter().find(off).copied()) else {
            out.push(p);
            continue;
        };
        let (q, mid) = (p.patch, first.mid(next));
        let (low, high): (Patch, Patch) = if (first.x - next.x).abs() > (first.y - next.y).abs() {
            (Patch { u1: mid.x, ..q }, Patch { u0: mid.x, ..q })
        } else {
            (Patch { z1: mid.y, ..q }, Patch { z0: mid.y, ..q })
        };
        for r in [low, high] {
            let within = |h: &&Vec2| h.x > r.u0 && h.x < r.u1 && h.y > r.z0 && h.y < r.z1;
            todo.push(Plate { holes: p.holes.iter().filter(within).copied().collect(), ..Plate::new(r, p.depth) });
        }
    }
    out
}

/// The plates of one face of a wall.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CastSide {
    pub face: Face,
    /// The plates up to a level top.
    pub plates: Vec<Plate>,
    pub hole: f64,
    /// Which face of the wall it is; `None` for a free end or a step in its thickness.
    pub side: Option<Side>,
    form: CastFace,
    wall: ArchId,
    whole: Patch,
    openings: Vec<Hole>,
}

impl CastSide {
    /// The plates under `top`, the line along the face the wall really goes up to. The panels go on over the level
    /// top in the same steps.
    pub fn under(&self, top: &[Vec2]) -> Vec<Plate> {
        let level = top.iter().all(|p| (p.y - self.whole.z1).abs() < 1e-3);
        if level { self.plates.clone() } else { self.laid(top) }
    }

    fn laid(&self, top: &[Vec2]) -> Vec<Plate> {
        if self.side.is_some() {
            return plates(self, top);
        }
        let high = top.iter().map(|p| p.y).fold(self.whole.z1, f64::max);
        Plate::cut(Patch { z1: high, ..self.whole }, (&[], 0.0), &[], top, (0.0, SKIN + self.form.depth))
    }
}

/// Everything the cast skin of one wall is built from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CastWall {
    pub sides: Vec<CastSide>,
    /// The top of the wall in plan and its height, when nothing goes on above it there.
    pub lid: Option<(Vec<Vec2>, f64)>,
    pub material: Option<String>,
}

fn cast_of(w: &Wall) -> Option<&CastFace> {
    w.cast.as_ref().filter(|c| c.check().is_ok() && !w.divider && !w.is_curved() && !w.is_glass())
}

/// The ends of `side` of `w` along its solved outline, from its start, in metres.
fn reach(w: &Wall, shape: &WallShape, side: Side) -> Option<(f64, f64)> {
    let dir = (w.end - w.start).normalized();
    let half = if side == Side::Left { w.thickness / 2.0 } else { -w.thickness / 2.0 };
    let on = shape.polygon.iter().filter(|p| ((**p - w.start).cross(dir) + half).abs() < 1e-4).map(|p| (*p - w.start).dot(dir));
    let (lo, hi) = on.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| (a.min(s), b.max(s)));
    (hi - lo > 1e-3).then_some((lo, hi))
}

/// Whether any wall meets `w` at `p`.
fn joined(model: &ArchModel, w: &Wall, p: Vec2) -> bool {
    model.walls.iter().any(|o| beside(o, w) && crate::poly::point_segment_dist(p, o.start, o.end) < 0.02)
}

fn beside(o: &Wall, w: &Wall) -> bool {
    o.id != w.id && o.base_level == w.base_level && !o.divider
}

fn cast_on(w: &Wall, side: Side) -> Option<&CastFace> {
    cast_of(w).filter(|c| if side == Side::Left { c.sides.left } else { c.sides.right })
}

/// Where the skin on `side` of a wall goes on round one of its ends.
struct Next<'a> {
    wall: &'a Wall,
    /// How deep the skin on its face there is; 0 when that face is not cast.
    depth: f64,
    /// The angle between the two faces, on their outside.
    angle: f64,
}

/// The first wall round the end `p` of `w` from its `side`, when it ends there too.
fn next<'a>(model: &'a ArchModel, w: &Wall, p: Vec2, side: Side) -> Option<Next<'a>> {
    let from_start = |o: &Wall| p.dist(o.start) < p.dist(o.end);
    let away = |o: &Wall| if from_start(o) { (o.end - o.start).normalized() } else { (o.start - o.end).normalized() };
    let here = away(w);
    // Turning left from the wall to its left face, seen from the end it starts at.
    let sign = if (side == Side::Left) == from_start(w) { 1.0 } else { -1.0 };
    let angle = |d: Vec2| (sign * here.cross(d)).atan2(here.dot(d)).rem_euclid(std::f64::consts::TAU);
    let ends = |o: &Wall| p.dist(o.start) < 0.02 || p.dist(o.end) < 0.02;
    let near = model.walls.iter().filter(|o| beside(o, w) && crate::poly::point_segment_dist(p, o.start, o.end) < 0.02);
    // A wall that runs on through the end is met on both its ways.
    let first = near.flat_map(|o| [Some(angle(away(o))), (!ends(o)).then(|| angle(-away(o)))].into_iter().flatten().map(move |a| (o, a)));
    let (wall, angle) = first.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(o, _)| ends(o))?;
    let facing = if (sign < 0.0) == from_start(wall) { Side::Left } else { Side::Right };
    Some(Next { wall, depth: cast_on(wall, facing).map_or(0.0, |c| SKIN + c.depth), angle })
}

/// The cast skin of `w`, whose solved outline is `shape`.
pub fn cast_wall(model: &ArchModel, w: &Wall, shape: &WallShape) -> Option<CastWall> {
    let c = cast_of(w)?;
    let (foot, top) = wall_z_span(model, w)?;
    let dir = (w.end - w.start).normalized();
    let mut out = CastWall { material: c.material.clone(), ..Default::default() };
    let depth = SKIN + c.depth;
    let mut steps = Vec::new();
    let made = |face: Face, side: Option<Side>, wide: f64, openings: Vec<Hole>| {
        let (whole, hole) = (Patch::new(0.0, wide, foot, top), if side.is_some() { c.tie_diameter / 2.0 } else { 0.0 });
        let mut out = CastSide { face, hole, side, form: c.clone(), wall: w.id, whole, openings, ..Default::default() };
        out.plates = out.laid(&[]);
        out
    };
    let plain = |face: Face, wide: f64| made(face, None, wide, Vec::new());
    for side in [Side::Right, Side::Left].into_iter().filter(|s| cast_on(w, *s).is_some()) {
        let Some((lo, hi)) = reach(w, shape, side) else { continue };
        let out_of = if side == Side::Left { dir.perp() } else { -dir.perp() };
        let at = |s: f64| w.start + dir * s + out_of * (w.thickness / 2.0);
        let mut face = Face::new(at(lo), at(hi), side == Side::Right);
        for (slot, p, back) in [(0, w.start, -dir), (1, w.end, dir)] {
            let Some(n) = next(model, w, p, side) else { continue };
            if n.depth > 0.0 {
                // Two skins as deep as each other meet on the line halfway between the faces.
                face.mitre[slot] = Some(-1.0 / (n.angle / 2.0).tan()).filter(|k| k.is_finite()).map_or(0.0, |k| k.clamp(-4.0, 4.0));
            }
            // Where a thinner wall goes on straight, the step down to it is cast as well.
            let (near, far) = (n.wall.thickness / 2.0 + n.depth, w.thickness / 2.0 + depth);
            if (n.angle - std::f64::consts::PI).abs() < 0.1 && n.wall.thickness < w.thickness - 1e-6 && far > near {
                face.mitre[slot] = 0.0;
                steps.push(plain(Face { a: p + out_of * near, b: p + out_of * far, out: back, ..Default::default() }, far - near));
            }
        }
        let holes = openings_on(model, w, side, face.a, dir);
        out.sides.push(made(face, Some(side), hi - lo, holes));
    }
    out.sides.extend(steps);
    // A free end is cast like the faces, across both skins.
    let skin = |side: Side| if cast_on(w, side).is_some() { depth } else { 0.0 };
    for (end, back) in [(w.start, -dir), (w.end, dir)] {
        if joined(model, w, end) {
            continue;
        }
        let half = w.thickness / 2.0;
        let (l, r) = (end + dir.perp() * (half + skin(Side::Left)), end - dir.perp() * (half + skin(Side::Right)));
        let (a, b) = if back.dot(dir) < 0.0 { (l, r) } else { (r, l) };
        out.sides.push(plain(Face { a, b, out: back, ..Default::default() }, a.dist(b)));
    }
    let above = model.walls.iter().any(|o| o.base_level > w.base_level) || model.roofs.iter().any(|r| r.level == w.base_level);
    if !above && shape.polygon.len() >= 3 {
        out.lid = Some((shape.polygon.clone(), top));
    }
    Some(out)
}

/// A number from 0 to 1 that is always the same for the `n`-th board of wall `id`.
fn mark(id: ArchId, n: usize) -> f64 {
    let mut z = (u64::from(id.0) << 32 | n as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) % 1000) as f64 / 999.0
}

/// `from`..`to` cut into even lengths near `size`.
fn even(from: f64, to: f64, size: f64) -> Vec<(f64, f64)> {
    let n = ((to - from) / size).round().clamp(1.0, MOST as f64);
    (0..n as usize).map(|k| (from + (to - from) * k as f64 / n, from + (to - from) * (k as f64 + 1.0) / n)).collect()
}

/// `c` with its panels, form boards and ties far enough apart for a face of `long` by `high` to stay within
/// the limit.
fn sized(c: &CastFace, long: f64, high: f64) -> CastFace {
    let mut c = c.clone();
    let count = |of: f64, size: f64| (of / size).round().max(1.0);
    let strips = |c: &CastFace| count(high, c.panel_height) + if c.form == CastForm::Boards { count(high, c.board) } else { 0.0 };
    while count(long, c.panel_width) * strips(&c) > MOST as f64 * 0.9 {
        (c.panel_width, c.panel_height, c.board) = (c.panel_width * 1.25, c.panel_height * 1.25, c.board * 1.25);
    }
    let ties = |c: &CastFace| {
        let (cols, rows) = (count(long, c.panel_width), count(high, c.panel_height));
        cols * count(long / cols, c.tie_spacing) * rows * count(high / rows, c.tie_spacing)
    };
    while c.tie_spacing > 0.0 && ties(&c) > MOST as f64 {
        c.tie_spacing *= 1.25;
        if c.tie_spacing > long.max(high) {
            c.tie_spacing = 0.0;
        }
    }
    c
}

/// [`even`] from `from` to `to`, going on over it in the same steps up to `high`.
fn rows(from: f64, to: f64, high: f64, size: f64) -> Vec<(f64, f64)> {
    let mut out = even(from, to, size);
    let step = out.first().map_or(size, |r| r.1 - r.0).max(1e-3);
    while let Some(last) = out.last_mut().filter(|r| r.1 < high - 1e-9) {
        // What is left over is no row of its own when it is low.
        let next = last.1 + step;
        if high - last.1 < step * 0.2 {
            last.1 = high;
        } else {
            let from = last.1;
            out.push((from, next.min(high)));
        }
    }
    out
}

fn plates(s: &CastSide, top: &[Vec2]) -> Vec<Plate> {
    let whole = Patch { z1: top.iter().map(|p| p.y).fold(s.whole.z1, f64::max), ..s.whole };
    let c = &sized(&s.form, whole.u1 - whole.u0, whole.z1 - whole.z0);
    // The skin covers the wall from edge to edge.
    let mut out = Plate::cut(whole, (&[], 0.0), &s.openings, top, (0.0, SKIN));
    let gap = c.joint / 2.0;
    let boards = match c.form {
        CastForm::Boards => rows(whole.z0, s.whole.z1, whole.z1, c.board),
        CastForm::Smooth => vec![(whole.z0, whole.z1)],
    };
    for (z0, z1) in rows(whole.z0, s.whole.z1, whole.z1, c.panel_height) {
        for (u0, u1) in even(whole.u0, whole.u1, c.panel_width) {
            // No joint at the ends of the wall, its foot and its top.
            let inner = |v: f64, edge: f64, d: f64| if (v - edge).abs() < 1e-9 { v } else { v + d };
            let panel = Patch::new(inner(u0, whole.u0, gap), inner(u1, whole.u1, -gap), inner(z0, whole.z0, gap), inner(z1, whole.z1, -gap));
            let ties = if c.tie_spacing > 0.0 { ties(c, (u0, u1), (z0, z1)) } else { Vec::new() };
            for (k, (b0, b1)) in boards.iter().enumerate() {
                let strip = Patch::new(panel.u0, panel.u1, panel.z0.max(*b0), panel.z1.min(*b1));
                if strip.z1 - strip.z0 < 1e-3 {
                    continue;
                }
                let thick = c.depth - if c.form == CastForm::Boards { RELIEF.min(c.depth / 2.0) * mark(s.wall, k) } else { 0.0 };
                // A tie comes through the middle of its board.
                let on = |p: &Vec2| Vec2::new(p.x, if c.form == CastForm::Boards && (*b0..*b1).contains(&p.y) { (b0 + b1) / 2.0 } else { p.y });
                let ties: Vec<Vec2> = ties.iter().map(on).collect();
                out.extend(Plate::cut(strip, (&ties, c.tie_diameter / 2.0 + 0.004), &s.openings, top, (SKIN, SKIN + thick)));
            }
        }
    }
    out
}

/// The tie holes of one panel: even rows and columns near the spacing, half a step from its edges.
fn ties(c: &CastFace, u: (f64, f64), z: (f64, f64)) -> Vec<Vec2> {
    let middles = |(a, b): (f64, f64)| even(a, b, c.tie_spacing).into_iter().map(|(a, b)| (a + b) / 2.0).collect::<Vec<_>>();
    let rows = middles(z);
    middles(u).into_iter().flat_map(|x| rows.iter().map(move |y| Vec2::new(x, *y))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::Opening;

    fn wall(form: CastForm) -> ArchModel {
        let mut m = ArchModel::default();
        let mut w = Wall::new(Vec2::ZERO, Vec2::new(4.8, 0.0), 0.2);
        w.cast = Some(CastFace { form, panel_width: 2.4, panel_height: 1.2, tie_spacing: 1.2, ..Default::default() });
        m.push_wall(w);
        m
    }

    fn cast(m: &ArchModel, i: usize) -> CastWall {
        let shapes = crate::join::solve_joins(m);
        cast_wall(m, &m.walls[i], &shapes[i]).expect("a cast wall")
    }

    #[test]
    fn a_smooth_wall_has_its_panels_their_joints_and_two_ties_a_row() {
        let m = wall(CastForm::Smooth);
        let c = cast(&m, 0);
        assert_eq!(c.sides.len(), 4, "two faces and two free ends");
        let face = &c.sides[0];
        let panels: Vec<&Plate> = face.plates.iter().filter(|p| p.depth.0 > 0.0).collect();
        assert_eq!((panels.len(), panels.iter().map(|p| p.holes.len()).sum::<usize>()), (4, 8));
        let joint = panels[1].patch.u0 - panels[0].patch.u1;
        assert!((joint - CastFace::default().joint).abs() < 1e-9, "{joint}");
        assert!(panels[0].holes[0].near(Vec2::new(0.6, 0.6), 1e-9), "{:?}", panels[0].holes[0]);
        assert!(c.lid.is_some());
    }

    #[test]
    fn form_boards_leave_level_marks_that_stay_the_same() {
        let m = wall(CastForm::Boards);
        let c = cast(&m, 0);
        assert_eq!(c, cast(&m, 0));
        let depths: std::collections::BTreeSet<u64> = c.sides[0].plates.iter().map(|p| (p.depth.1 * 1e7) as u64).collect();
        assert!(depths.len() > 8, "{depths:?}");
        let limit = SKIN + CastFace::default().depth + 1e-9;
        assert!(c.sides.iter().flat_map(|s| &s.plates).all(|p| p.depth.1 <= limit && p.patch.u1 > p.patch.u0));
        assert_eq!(c.sides[0].plates.iter().map(|p| p.holes.len()).sum::<usize>(), 8);
    }

    #[test]
    fn plates_stay_clear_of_a_window_and_meet_round_a_corner() {
        let mut m = wall(CastForm::Smooth);
        m.push_opening(Opening {
            offset: 2.4,
            width: 1.2,
            height: 1.0,
            sill: 0.8,
            kind: cadcraft_doc::arch::OpeningKind::Window,
            ..Default::default()
        });
        let mut w = Wall::new(Vec2::new(4.8, 0.0), Vec2::new(4.8, 3.0), 0.2);
        w.cast = m.walls[0].cast.clone();
        m.push_wall(w);
        let c = cast(&m, 0);
        let hole = Patch::new(1.9, 3.0, 0.85, 1.7);
        for p in &c.sides[0].plates {
            let q = p.patch;
            assert!(q.u1 <= hole.u0 || q.u0 >= hole.u1 || q.z1 <= hole.z0 || q.z0 >= hole.z1, "{q:?}");
        }
        assert_eq!(c.sides.len(), 3, "one end is free");
        assert!((c.sides[0].face.mitre[1] - 1.0).abs() < 1e-6 && (c.sides[1].face.mitre[1] + 1.0).abs() < 1e-6, "{:?}", c.sides[0].face.mitre);
        assert_eq!(c.sides[0].face.mitre[0], 0.0);
    }

    #[test]
    fn a_round_topped_window_is_cast_round_up_to_its_glass() {
        let mut m = wall(CastForm::Smooth);
        let top = cadcraft_doc::arch::OpeningTop::Round;
        let kind = cadcraft_doc::arch::OpeningKind::Window;
        m.push_opening(Opening {
            offset: 2.4,
            width: 1.0,
            height: 1.2,
            sill: 0.8,
            kind,
            top,
            casing_width: 0.0,
            frame_width: 0.06,
            ..Default::default()
        });
        let c = cast(&m, 0);
        // The hole: 1.06 wide up to the spring line at 1.5 and a half circle of 24 or more sides over it.
        let hole = 1.06 * 0.7 + std::f64::consts::PI * 0.53 * 0.53 / 2.0;
        let area = |p: &Plate| {
            if p.outline.is_empty() { (p.patch.u1 - p.patch.u0) * (p.patch.z1 - p.patch.z0) } else { crate::join::polygon_area(&p.outline) }
        };
        let skin: f64 = c.sides[0].plates.iter().filter(|p| p.depth.0 == 0.0).map(area).sum();
        assert!((4.8 * 2.4 - hole - skin).abs() < 0.01, "{skin}");
        let covers =
            |p: Vec2| c.sides[0].plates.iter().any(|q| q.depth.0 == 0.0 && !q.outline.is_empty() && cadcraft_geom::point_in_polygon(&q.outline, p));
        assert!(covers(Vec2::new(1.95, 1.95)) && covers(Vec2::new(2.85, 1.95)) && !covers(Vec2::new(2.4, 1.95)));
        assert!(c.sides[0].plates.iter().all(|p| area(p) > 0.0));
    }

    #[test]
    fn skins_meet_round_a_corner_of_a_thick_and_a_thin_wall() {
        let mut m = wall(CastForm::Smooth);
        let mut w = Wall::new(Vec2::new(4.8, 0.0), Vec2::new(4.8, 3.0), 0.4);
        w.cast = m.walls[0].cast.clone();
        m.push_wall(w);
        for m in std::iter::once(m.clone()).chain(crate::drawn::every_way(&m)) {
            let (a, b) = (cast(&m, 0), cast(&m, 1));
            let mitres = |c: &CastWall| c.sides.iter().flat_map(|s| s.face.mitre).filter(|k| *k != 0.0).collect::<Vec<_>>();
            for c in [&a, &b] {
                let k = mitres(c);
                assert!(k.len() == 2 && (k[0] + k[1]).abs() < 1e-6 && (k[0].abs() - 1.0).abs() < 1e-6, "{k:?}");
            }
        }
    }

    #[test]
    fn the_step_between_a_thick_and_a_thin_wall_is_cast_too() {
        let mut m = wall(CastForm::Smooth);
        let mut w = Wall::new(Vec2::new(4.8, 0.0), Vec2::new(8.0, 0.0), 0.4);
        w.cast = m.walls[0].cast.clone();
        m.push_wall(w);
        for m in std::iter::once(m.clone()).chain(crate::drawn::every_way(&m)) {
            let c = cast(&m, 1);
            assert_eq!(c.sides.len(), 5, "two faces, a free end and a step on each side");
            let steps: Vec<&CastSide> = c.sides.iter().filter(|s| s.face.len() < 0.2).collect();
            assert_eq!(steps.len(), 2);
            for s in steps {
                assert!(s.face.out.near(Vec2::new(-1.0, 0.0), 1e-9) && (s.face.len() - 0.1).abs() < 1e-9 && (s.face.a.x - 4.8).abs() < 1e-9);
            }
            assert_eq!(cast(&m, 0).sides.len(), 3);
        }
    }

    #[test]
    fn a_wall_of_any_size_has_no_more_plates_than_the_limit() {
        for (len, height) in [(300.0, 300.0), (3000.0, 9.0), (3000.0, 3000.0)] {
            let mut m = wall(CastForm::Boards);
            m.walls[0].end.x = len;
            m.walls[0].height = height;
            m.walls[0].cast.as_mut().expect("cast").tie_spacing = 0.3;
            let c = cast(&m, 0);
            let plates: usize = c.sides.iter().map(|s| s.plates.len()).sum();
            let ties: usize = c.sides.iter().flat_map(|s| &s.plates).map(|p| p.holes.len()).sum();
            assert!(plates > 100 && plates <= 2 * MOST && ties <= 2 * MOST, "{len} x {height}: {plates} plates, {ties} ties");
            // The panels still cover the whole face.
            let area = |p: &Plate| (p.patch.u1 - p.patch.u0) * (p.patch.z1 - p.patch.z0);
            let covered: f64 = c.sides[0].plates.iter().filter(|p| p.depth.0 > 0.0).map(area).sum();
            assert!(covered > 0.98 * len * height, "{covered}");
        }
    }
}
