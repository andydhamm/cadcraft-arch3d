//! The face of a cast concrete wall: panels with joints between them, the marks of the form's
//! boards, and the holes its ties leave, worked out as plates that stand on the wall.

use cadcraft_doc::arch::{ArchId, ArchModel, CastFace, CastForm, Side, Wall};
use cadcraft_geom::Vec2;

use crate::boards::{Face, Hole, Patch, between_lines, openings_on, outlines};
use crate::join::WallShape;
use crate::molding_runs::wall_z_span;

/// How far the marks of two form boards differ at most (m).
const RELIEF: f64 = 0.005;
/// Thickness of the skin behind the panels, which shows in the joints and the tie holes (m).
pub const SKIN: f64 = 0.002;
/// Most plates on one wall.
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

    /// What `openings` leave of the rectangle `r`, close along their curved heads.
    fn cut(r: Patch, openings: &[Hole], depth: (f64, f64)) -> Vec<Plate> {
        let mut out: Vec<Plate> = r.minus(&Hole::patches(openings)).into_iter().map(|r| Plate::new(r, depth)).collect();
        for (part, hole) in Hole::corners(r, openings) {
            out.extend(outlines(&between_lines(part, &hole.head, &[])).into_iter().map(|o| Plate::bent(o, depth)));
        }
        out
    }
}

/// The plates of one face of a wall.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CastSide {
    pub face: Face,
    pub plates: Vec<Plate>,
    pub hole: f64,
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

/// Whether a cast wall meets `w` at `p`, and any wall at all.
fn meets(model: &ArchModel, w: &Wall, p: Vec2) -> (bool, bool) {
    let at = |o: &&Wall| o.id != w.id && o.base_level == w.base_level && !o.divider && crate::poly::point_segment_dist(p, o.start, o.end) < 0.02;
    let round = |o: &Wall| p.dist(o.start) < 0.02 || p.dist(o.end) < 0.02;
    let near: Vec<&Wall> = model.walls.iter().filter(at).collect();
    (near.iter().any(|o| cast_of(o).is_some() && round(o)), !near.is_empty())
}

/// The cast skin of `w`, whose solved outline is `shape`.
pub fn cast_wall(model: &ArchModel, w: &Wall, shape: &WallShape) -> Option<CastWall> {
    let c = cast_of(w)?;
    let (foot, top) = wall_z_span(model, w)?;
    let dir = (w.end - w.start).normalized();
    let len = w.start.dist(w.end);
    let mut out = CastWall { material: c.material.clone(), ..Default::default() };
    let (at_start, at_end) = (meets(model, w, w.start), meets(model, w, w.end));
    let depth = SKIN + c.depth;
    for side in [Side::Right, Side::Left] {
        if !(if side == Side::Left { c.sides.left } else { c.sides.right }) {
            continue;
        }
        let Some((lo, hi)) = reach(w, shape, side) else { continue };
        let out_of = if side == Side::Left { dir.perp() } else { -dir.perp() };
        let at = |s: f64| w.start + dir * s + out_of * (w.thickness / 2.0);
        let mut face = Face::new(at(lo), at(hi), side == Side::Right);
        // Round a corner the outline runs on by half the wall's thickness for each unit of the mitre.
        let k = |cast: bool, more: f64| if cast { (more / (w.thickness / 2.0)).clamp(-4.0, 4.0) } else { 0.0 };
        face.mitre = [k(at_start.0, -lo), k(at_end.0, hi - len)];
        let holes = openings_on(model, w, side, face.a, dir);
        let plates = plates(c, w.id, Patch::new(0.0, hi - lo, foot, top), &holes);
        out.sides.push(CastSide { face, plates, hole: c.tie_diameter / 2.0 });
    }
    // A free end is cast like the faces, across both skins.
    let skin = |left: bool| if if left { c.sides.left } else { c.sides.right } { depth } else { 0.0 };
    for (end, joined) in [(w.start, at_start.1), (w.end, at_end.1)] {
        if joined {
            continue;
        }
        let back = if end == w.start { -dir } else { dir };
        let (l, r) = (end + dir.perp() * (w.thickness / 2.0 + skin(true)), end - dir.perp() * (w.thickness / 2.0 + skin(false)));
        let (a, b) = if back.dot(dir) < 0.0 { (l, r) } else { (r, l) };
        let face = Face { a, b, out: back, ..Default::default() };
        let whole = Patch::new(0.0, a.dist(b), foot, top);
        out.sides.push(CastSide { face, plates: vec![Plate::new(whole, (0.0, depth))], hole: 0.0 });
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
    let n = ((to - from) / size).round().clamp(1.0, 500.0);
    (0..n as usize).map(|k| (from + (to - from) * k as f64 / n, from + (to - from) * (k as f64 + 1.0) / n)).collect()
}

fn plates(c: &CastFace, id: ArchId, whole: Patch, openings: &[Hole]) -> Vec<Plate> {
    // The skin covers the wall from edge to edge.
    let mut out = Plate::cut(whole, openings, (0.0, SKIN));
    let gap = c.joint / 2.0;
    let boards = match c.form {
        CastForm::Boards => even(whole.z0, whole.z1, c.board),
        CastForm::Smooth => vec![(whole.z0, whole.z1)],
    };
    for (z0, z1) in even(whole.z0, whole.z1, c.panel_height) {
        for (u0, u1) in even(whole.u0, whole.u1, c.panel_width) {
            // No joint at the ends of the wall, its foot and its top.
            let inner = |v: f64, edge: f64, d: f64| if (v - edge).abs() < 1e-9 { v } else { v + d };
            let panel = Patch::new(inner(u0, whole.u0, gap), inner(u1, whole.u1, -gap), inner(z0, whole.z0, gap), inner(z1, whole.z1, -gap));
            let ties = if c.tie_spacing > 0.0 { ties(c, (u0, u1), (z0, z1)) } else { Vec::new() };
            for (k, (b0, b1)) in boards.iter().enumerate() {
                let strip = Patch::new(panel.u0, panel.u1, panel.z0.max(*b0), panel.z1.min(*b1));
                if strip.z1 - strip.z0 < 1e-3 || out.len() > MOST {
                    continue;
                }
                let thick = c.depth - if c.form == CastForm::Boards { RELIEF.min(c.depth / 2.0) * mark(id, k) } else { 0.0 };
                // A tie comes through the middle of its board.
                let on = |p: &Vec2| Vec2::new(p.x, if c.form == CastForm::Boards && (*b0..*b1).contains(&p.y) { (b0 + b1) / 2.0 } else { p.y });
                let r = c.tie_diameter / 2.0 + 0.004;
                for mut plate in Plate::cut(strip, openings, (SKIN, SKIN + thick)) {
                    let q = plate.patch;
                    let clear = |p: &Vec2| p.x - r > q.u0 && p.x + r < q.u1 && p.y - r > q.z0 && p.y + r < q.z1;
                    if plate.outline.is_empty() {
                        plate.holes = ties.iter().map(on).filter(clear).collect();
                    }
                    out.push(plate);
                }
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
}
