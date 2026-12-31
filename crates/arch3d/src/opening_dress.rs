//! The boards round a door, window or cased opening ([`OpeningTrim`]), standing on the wall's face:
//! side boards with plinths, a head board with a cap or an arched band with a keystone, a sill and
//! an apron, and the lining between the frame and that face.

use cadcraft_arch::opening_top;
use cadcraft_arch::opening_trim::{PLINTH_PROUD, dressed};
use cadcraft_doc::arch::{Opening, OpeningKind, OpeningTop, OpeningTrim, Side, Wall, WallEnd};
use cadcraft_geom::Vec2;

use crate::boards::{append, named};
use crate::mesh::Mesh;
use crate::openings::{CornerBuild, FaceLine};
use crate::solid::Frame;
use crate::timber::{Grain, push_strip};

/// How much thicker a head board is than the side boards under it.
const HEAD: f64 = 1.2;

/// The opening's outline on the wall, along it from its start and up from the wall's foot.
struct Shape {
    middle: f64,
    /// Half the width between the outer edges of the frame's jambs, and of the hole in the wall.
    half: f64,
    hole: f64,
    foot: f64,
    /// The top of the straight sides.
    left: f64,
    right: f64,
    /// The top of the frame from its right side over to its left, when it is not straight.
    arch: Option<Vec<Vec2>>,
}

fn shape(o: &Opening, top: f64, roof_top: Option<&[Vec2]>) -> Option<Shape> {
    let straight = (o.sill + o.height).min(top);
    let hole = (o.width + cadcraft_arch::opening::cut_allowance(o)) / 2.0;
    let mut s = Shape { middle: o.offset, half: (o.width + o.frame_width) / 2.0, hole, foot: o.sill, left: straight, right: straight, arch: None };
    if o.top != OpeningTop::Square {
        let outline = opening_top::finished_outline(o, o.sill, roof_top)?;
        let chain = outline.get(2..).filter(|c| c.len() >= 2)?;
        (s.right, s.left) = (chain.first()?.y, chain.last()?.y);
        s.arch = Some(chain.to_vec());
    }
    let numbers = [s.middle, s.half, s.hole, s.foot, s.left, s.right];
    (numbers.iter().all(|v| v.is_finite()) && s.left.min(s.right) - s.foot > 0.05).then_some(s)
}

/// One mesh per side the opening is dressed on, and one per keystone. `base` and `top` are the
/// host wall's span. Next to a window joined at a `corner` there is no side board, and the level ones run on to those of
/// the other window.
pub(crate) fn meshes(
    o: &Opening,
    wall: &Wall,
    (base, top): (f64, f64),
    roof_top: Option<&[Vec2]>,
    prefix: &str,
    corner: Option<&CornerBuild>,
) -> Vec<Mesh> {
    let mut out = Vec::new();
    for side in [Side::Right, Side::Left] {
        let Some(t) = dressed(o, side) else { continue };
        let (Some(frame), Some(shape)) = (Frame::new(wall.start, wall.end - wall.start, base), shape(o, top - base, roof_top)) else { continue };
        let sign = if side == Side::Left { 1.0 } else { -1.0 };
        let face = Face {
            sign,
            half: wall.thickness / 2.0,
            frame,
            top: top - base,
            roof: roof_top.unwrap_or_default(),
            corner: corner.map(|c| (wall.start, c)),
        };
        let name = |part: &str| named(&format!("{prefix}-trim-{part}"), t.material.as_deref());
        let mut boards = Mesh::new(&name(if side == Side::Left { "left" } else { "right" }), o.id);
        face.sides(&mut boards, o, t, &shape);
        face.foot(&mut boards, o, t, &shape);
        face.lining(&mut boards, o, &shape);
        let mut key = Mesh::new(&name("key"), o.id);
        match &shape.arch {
            None => face.head(&mut boards, t, &shape),
            Some(arch) => face.band(&mut boards, &mut key, t, &shape, arch),
        }
        out.extend([boards, key]);
    }
    out.retain(|m| !m.indices.is_empty());
    out
}

/// One face of the wall: `sign` is +1 on its left.
struct Face<'a> {
    sign: f64,
    half: f64,
    frame: Frame,
    /// The top of the wall over its foot, and the line of a sloped one.
    top: f64,
    roof: &'a [Vec2],
    /// Where the wall starts, and the corner the window is joined at.
    corner: Option<(Vec2, &'a CornerBuild)>,
}

impl Face<'_> {
    /// Whether the side `sign` of the window (+1 towards the end of the wall) is the one at its corner.
    fn is_joined(&self, sign: f64) -> bool {
        self.corner.is_some_and(|(_, c)| (c.geo.end == WallEnd::End) == (sign > 0.0))
    }

    /// Runs the end of the level board `mesh` at `u` on to the board of the other window: each of its faces to the same
    /// one of that.
    fn to_the_corner(&self, mesh: &mut Mesh, u: (f64, f64)) {
        let Some((start, c)) = self.corner else { return };
        let (dir, normal) = (c.geo.dir, c.geo.normal);
        let (at, way) = if c.geo.end == WallEnd::End { (u.1, 1.0) } else { (u.0, -1.0) };
        let same = if self.sign == c.outer_sign { c.other_outer_sign } else { -c.other_outer_sign };
        // How far along this wall a face `out` of its surface meets the other wall's.
        let meets = |out: f64| {
            let mine = FaceLine::new(start, dir, self.sign * (self.half + out));
            mine.meeting(FaceLine::new(c.other_center, c.other_dir, same * (c.geo.other_thickness / 2.0 + out))).map(|(p, _)| p)
        };
        let Some(cut) = meets(0.0).zip(meets(1.0)).map(|(p, q)| (q - p).normalized().perp()) else { return };
        let cut = if cut.dot(dir) * way < 0.0 { -cut } else { cut };
        for (p, n) in mesh.positions.iter_mut().zip(&mut mesh.normals) {
            let here = Vec2::new(f64::from(p[0]), f64::from(p[1]));
            if ((here - start).dot(dir) - at).abs() > 1e-4 {
                continue;
            }
            if let Some(q) = meets(self.sign * (here - start).dot(normal) - self.half) {
                (p[0], p[1]) = (q.x as f32, q.y as f32);
            }
            if (f64::from(n[0]) * dir.x + f64::from(n[1]) * dir.y).abs() > 0.9 {
                *n = [cut.x as f32, cut.y as f32, 0.0];
            }
        }
    }

    /// `line` between the foot and the top of the wall.
    fn within(&self, line: &[Vec2]) -> Vec<Vec2> {
        let top = |u: f64| cadcraft_arch::boards::height_on(self.roof, u, u).unwrap_or(self.top);
        line.iter().map(|p| Vec2::new(p.x, p.y.min(top(p.x)).max(0.0))).collect()
    }

    /// The heights `v` of a level board over `u` between the foot of the wall and its lowest top there.
    fn level_within(&self, u: (f64, f64), v: (f64, f64)) -> (f64, f64) {
        let bends = self.roof.iter().map(|p| p.x).filter(|x| *x > u.0 && *x < u.1);
        let ends: Vec<Vec2> = [u.0, u.1].into_iter().chain(bends).map(|x| Vec2::new(x, v.1)).collect();
        let top = self.within(&ends).iter().map(|p| p.y).fold(v.1, f64::min);
        (v.0.max(0.0), top)
    }

    /// The stretch across the wall from `a` to `b` out of the face.
    fn across(&self, a: f64, b: f64) -> (f64, f64) {
        let (p, q) = (self.sign * (self.half + a), self.sign * (self.half + b));
        (p.min(q), p.max(q))
    }

    fn strip(&self, mesh: &mut Mesh, lower: &[Vec2], upper: &[Vec2], depth: (f64, f64)) {
        let (lower, upper) = (&self.within(lower), &self.within(upper));
        if lower.iter().zip(upper).all(|(a, b)| a.dist(*b) < 1e-4) {
            return;
        }
        let mut one = Mesh::new("", mesh.object);
        push_strip(&mut one, lower, upper, self.across(depth.0, depth.1), &self.frame, Grain::Along);
        append(mesh, one);
    }

    fn level(&self, mesh: &mut Mesh, u: (f64, f64), v: (f64, f64), depth: (f64, f64)) {
        let v = self.level_within(u, v);
        if u.1 - u.0 > 1e-4 && v.1 - v.0 > 1e-4 {
            let mut one = Mesh::new("", mesh.object);
            self.strip(&mut one, &[Vec2::new(u.0, v.0), Vec2::new(u.1, v.0)], &[Vec2::new(u.0, v.1), Vec2::new(u.1, v.1)], depth);
            self.to_the_corner(&mut one, u);
            append(mesh, one);
        }
    }

    fn upright(&self, mesh: &mut Mesh, u: (f64, f64), v: (f64, f64), depth: (f64, f64)) {
        let v = self.level_within(u, v);
        if u.1 - u.0 > 1e-4 && v.1 - v.0 > 1e-4 {
            self.strip(mesh, &[Vec2::new(u.1, v.0), Vec2::new(u.1, v.1)], &[Vec2::new(u.0, v.0), Vec2::new(u.0, v.1)], depth);
        }
    }

    /// The boards up both sides, on their plinths where the opening stands on the floor.
    fn sides(&self, mesh: &mut Mesh, o: &Opening, t: &OpeningTrim, s: &Shape) {
        let block = if o.kind == OpeningKind::Window || s.foot > 1e-6 { 0.0 } else { t.plinth.min((s.left.min(s.right) - s.foot) / 2.0) };
        for (sign, top) in [(-1.0, s.left), (1.0, s.right)].into_iter().filter(|(sign, _)| !self.is_joined(*sign)) {
            let u = |out: f64| {
                let (a, b) = (s.middle + sign * s.half, s.middle + sign * (s.half + out));
                (a.min(b), a.max(b))
            };
            self.upright(mesh, u(t.width), (s.foot + block, top), (0.0, t.thickness));
            if block > 0.0 {
                self.upright(mesh, u(t.width + PLINTH_PROUD), (s.foot, s.foot + block), (0.0, t.thickness + PLINTH_PROUD));
            }
        }
    }

    /// The sill board and apron of a window, or the board that closes its frame at the foot.
    fn foot(&self, mesh: &mut Mesh, o: &Opening, t: &OpeningTrim, s: &Shape) {
        if o.kind != OpeningKind::Window {
            return;
        }
        let out = s.half + t.width;
        let u = |more: f64| (s.middle - out - more, s.middle + out + more);
        if t.sill <= 0.0 {
            self.level(mesh, u(0.0), (s.foot - t.width, s.foot), (0.0, t.thickness));
            return;
        }
        self.level(mesh, u(t.projection), (s.foot - t.sill, s.foot), (0.0, t.thickness + t.projection));
        self.level(mesh, u(0.0), (s.foot - t.sill - t.apron, s.foot - t.sill), (0.0, t.thickness));
    }

    /// The head board and its cap.
    fn head(&self, mesh: &mut Mesh, t: &OpeningTrim, s: &Shape) {
        let out = s.half + t.width + t.head_overhang;
        let proud = t.projection / 2.0;
        let u = |more: f64| (s.middle - out - more, s.middle + out + more);
        let top = s.left + t.head;
        self.level(mesh, u(0.0), (s.left, top), (0.0, t.thickness * HEAD));
        self.level(mesh, u(proud), (top, top + t.cap), (0.0, t.thickness * HEAD + proud));
    }

    /// The board bent round an arched top, and the block at its crown.
    fn band(&self, mesh: &mut Mesh, key: &mut Mesh, t: &OpeningTrim, s: &Shape, arch: &[Vec2]) {
        let gap = s.half * 2.0 - (arch.first().map_or(0.0, |p| p.x) - arch.last().map_or(0.0, |p| p.x));
        let inner = opening_top::around(arch, gap / 2.0);
        let outer = opening_top::around(arch, gap / 2.0 + t.width);
        self.strip(mesh, &inner, &outer, (0.0, t.thickness));
        let crown = |line: &[Vec2]| line.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p.y));
        let (low, high) = (crown(&inner) - 0.01, crown(&outer) + 0.02);
        if t.keystone > 0.0 && high > low {
            let ends = |v: f64, w: f64| [Vec2::new(s.middle - w, v), Vec2::new(s.middle + w, v)];
            self.strip(key, &ends(low, 0.4 * t.keystone), &ends(high, 0.5 * t.keystone), (0.0, t.thickness * 1.8));
        }
    }

    /// The jambs' lining from the back of the frame out to this face, over the gap round the frame.
    fn lining(&self, mesh: &mut Mesh, o: &Opening, s: &Shape) {
        // The frame stands at its recess from the right face, inside the wall.
        let deep = o.frame_depth.min(2.0 * self.half);
        let from = (o.recess - self.half).clamp(-self.half, self.half - deep);
        let back = if self.sign > 0.0 { from + deep } else { -from };
        let depth = (back - self.half, 0.0);
        if depth.1 - depth.0 < 1e-3 {
            return;
        }
        if !self.is_joined(-1.0) {
            self.upright(mesh, (s.middle - s.hole, s.middle - s.half), (s.foot, s.left), depth);
        }
        if !self.is_joined(1.0) {
            self.upright(mesh, (s.middle + s.half, s.middle + s.hole), (s.foot, s.right), depth);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scene3d;
    use crate::timber::tests::{normals_agree, volume};
    use cadcraft_doc::arch::{ArchModel, OpeningSides};

    fn craftsman() -> OpeningTrim {
        OpeningTrim {
            width: 0.1,
            thickness: 0.02,
            head: 0.14,
            head_overhang: 0.03,
            cap: 0.03,
            sill: 0.03,
            projection: 0.04,
            apron: 0.09,
            plinth: 0.2,
            ..Default::default()
        }
    }

    fn wall_with(o: Opening) -> ArchModel {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { height: 2.7, ..Wall::new(Vec2::ZERO, Vec2::new(5.0, 0.0), 0.2) });
        m.push_opening(Opening { host, offset: 2.5, ..o });
        m
    }

    fn trims(m: &ArchModel) -> Vec<Mesh> {
        let scene = Scene3d::build(m);
        let out: Vec<Mesh> = scene.meshes.into_iter().filter(|m| m.material.contains("-trim-")).collect();
        for m in &out {
            assert!(m.is_manifold() && normals_agree(m) && volume(m) > 0.0, "{}", m.material);
            assert_eq!((crate::object_key(m).kind, crate::probe::part_of(m)), (crate::ObjectKind::Opening, "casing"));
        }
        out
    }

    #[test]
    fn the_boards_of_two_windows_at_a_corner_meet_and_leave_the_glass_free() {
        use cadcraft_doc::arch::{ArchId, CornerWindow};
        // The outside corner is the end of the first wall or its start, and square or not.
        for (corners, turned) in [
            ([(0.0, 0.0), (6.0, 0.0), (6.0, 5.0)], false),
            ([(0.0, 0.0), (6.0, 0.0), (9.0, 3.0)], false),
            ([(6.0, 5.0), (6.0, 0.0), (0.0, 0.0)], true),
        ] {
            let at = |k: usize| Vec2::new(corners[k].0, corners[k].1);
            let mut m = ArchModel::default();
            for (a, b) in [(0, 1), (1, 2)] {
                m.push_wall(Wall { height: 2.7, exterior: true, thickness: 0.2, ..Wall::new(at(a), at(b), 0.2) });
            }
            // What closes the house, so that it is known which side is outside.
            m.push_wall(Wall { height: 2.7, exterior: true, thickness: 0.2, ..Wall::new(at(2), at(0), 0.2) });
            let trim = Some(OpeningTrim { sides: OpeningSides::BOTH, ..craftsman() });
            for (host, end, offset) in [(0, WallEnd::End, m.walls[0].length() - 0.75), (1, WallEnd::Start, 0.75)] {
                let corner = Some(Box::new(CornerWindow { other: ArchId(1 - host), end, ..Default::default() }));
                let o = Opening::new(ArchId(host), offset, 1.5, 1.2, OpeningKind::Window);
                m.push_opening(Opening { sill: 0.9, trim: trim.clone(), corner, ..o });
            }
            let found = trims(&m);
            assert_eq!(found.len(), 4, "two faces of two windows, {corners:?}");
            let corner = at(1);
            let near = |m: &Mesh| -> Vec<[i64; 3]> {
                let here = m.positions.iter().filter(|p| corner.dist(Vec2::new(f64::from(p[0]), f64::from(p[1]))) < 0.4);
                let mut out: Vec<[i64; 3]> = here.map(|p| p.map(|v| (f64::from(v) * 1e4).round() as i64)).collect();
                out.sort_unstable();
                out.dedup();
                out
            };
            for name in ["left", "right"] {
                let ends: Vec<_> = found.iter().filter(|m| m.material.ends_with(name)).map(near).collect();
                assert!(ends[0] == ends[1] && ends[0].len() >= 8, "{corners:?} {turned} {name}: {ends:?}");
                // Nothing stands between the sill and the head.
                assert!(ends[0].iter().all(|p| p[2] <= 9000 || p[2] >= 21000), "{corners:?} {name}: {ends:?}");
            }
        }
    }

    #[test]
    fn a_craftsman_door_has_boards_on_both_faces_in_place_of_its_casing() {
        let m = wall_with(Opening { width: 0.9, height: 2.1, trim: Some(craftsman()), ..Default::default() });
        let all = trims(&m);
        assert_eq!(all.iter().map(|m| m.material.as_str()).collect::<Vec<_>>(), ["door-trim-right", "door-trim-left"]);
        let b = all[1].bounds();
        // Half the frame's outside, a board, the head's overhang and half the projection.
        let half = 0.48 + 0.1 + 0.03 + 0.02;
        assert!((b.min[0] - (2.5 - half)).abs() < 1e-5 && (b.max[0] - (2.5 + half)).abs() < 1e-5, "{b:?}");
        assert!((b.max[2] - (2.1 + 0.14 + 0.03)).abs() < 1e-5 && b.min[2].abs() < 1e-6);
        assert!((b.max[1] - (0.1 + 0.024 + 0.02)).abs() < 1e-5, "it stands on the face: {b:?}");
        // The lining reaches back to the frame.
        assert!((b.min[1] - 0.0).abs() < 1e-5, "{b:?}");
        assert!(!Scene3d::build(&m).meshes.iter().any(|m| m.material.contains("casing")));
        // On the inside only, the outside keeps its plain casing.
        let trim = OpeningTrim { sides: OpeningSides::parse("left").expect("a side"), ..craftsman() };
        let m = wall_with(Opening { width: 0.9, height: 2.1, trim: Some(trim), ..Default::default() });
        assert_eq!(trims(&m).len(), 1);
        assert!(Scene3d::build(&m).meshes.iter().any(|m| m.material == "door-casing"));
    }

    #[test]
    fn a_window_has_a_sill_and_apron_and_an_arched_one_a_bent_board_with_a_keystone() {
        let window = Opening { width: 1.0, height: 1.2, sill: 0.9, kind: OpeningKind::Window, ..Default::default() };
        let all = trims(&wall_with(Opening { trim: Some(craftsman()), ..window.clone() }));
        assert!((all[0].bounds().min[2] - (0.9 - 0.12)).abs() < 1e-5);
        for (top, rise) in [(OpeningTop::Round, 0.0), (OpeningTop::Segment, 0.2), (OpeningTop::Ellipse, 0.3), (OpeningTop::Tudor, 0.3)] {
            let trim = OpeningTrim { keystone: 0.12, ..craftsman() };
            let all = trims(&wall_with(Opening { top, top_rise: rise, trim: Some(trim), ..window.clone() }));
            assert_eq!(all.len(), 4, "{top:?}");
            let head = all[0].bounds().max[2];
            assert!((head - (2.1 + 0.03 + 0.1)).abs() < 2e-2, "{top:?}: the band follows the arch: {head}");
        }
    }

    #[test]
    fn a_dressed_opening_stays_between_the_floor_and_the_top_of_its_wall() {
        // The head board and its cap would pass the wall's top (2.7), the sill board and apron the floor.
        for (top, rise) in [(OpeningTop::Square, 0.0), (OpeningTop::Segment, 0.2), (OpeningTop::Round, 0.0)] {
            let trim = OpeningTrim { keystone: 0.12, head: 0.2, width: 0.15, ..craftsman() };
            let kind = OpeningKind::Window;
            let m = wall_with(Opening { width: 1.0, height: 2.6, sill: 0.05, kind, top, top_rise: rise, trim: Some(trim), ..Default::default() });
            for t in trims(&m) {
                let b = t.bounds();
                assert!(b.min[2] >= -1e-6 && b.max[2] <= 2.7 + 1e-6, "{top:?} {}: {:?} {:?}", t.material, b.min, b.max);
            }
            assert!(trims(&m).iter().any(|t| t.bounds().max[2] > 2.69), "{top:?}: the head goes up to the top");
        }
        // Under a sloped roof the boards stay under its line.
        let mut m = wall_with(Opening { width: 0.9, height: 2.1, ..Default::default() });
        let o = Opening { trim: Some(craftsman()), ..m.openings.remove(0) };
        let line = [Vec2::new(0.0, 2.0), Vec2::new(2.5, 2.45), Vec2::new(5.0, 2.0)];
        for t in meshes(&o, &m.walls[0], (0.0, 2.0), Some(&line), "door", None) {
            for p in &t.positions {
                let (u, z) = (f64::from(p[0]), f64::from(p[2]));
                assert!(z <= 2.45 - (u - 2.5).abs() * 0.18 + 1e-5, "{} at {u}: {z}", t.material);
            }
        }
    }

    #[test]
    fn an_arched_cased_opening_is_cut_lined_and_dressed() {
        for (top, rise) in [(OpeningTop::Round, 0.0), (OpeningTop::Ellipse, 0.4), (OpeningTop::Tudor, 0.5)] {
            let o = Opening {
                width: 1.4,
                height: 2.2,
                top,
                top_rise: rise,
                trim: Some(craftsman()),
                ..Opening::new(Default::default(), 2.5, 1.4, 2.2, OpeningKind::CasedOpening)
            };
            let m = wall_with(o);
            let scene = Scene3d::build(&m);
            assert_eq!(trims(&m).len(), 2, "{top:?}");
            let wall = scene.meshes.iter().find(|m| m.material == "wall").expect("the wall");
            let frame = scene.meshes.iter().find(|m| m.material == "door-frame").expect("the lining");
            assert!(frame.is_manifold() && (frame.bounds().max[2] - 2.23).abs() < 2e-3, "{top:?}");
            let at = |u: f64, z: f64| cadcraft_geom::Vec3::new(u, 0.0, z);
            assert!(!crate::probe::probe_mesh(wall, at(2.5, 2.1)), "{top:?}: open under the crown");
            assert!(crate::probe::probe_mesh(wall, at(2.5 + 0.72, 2.19)), "{top:?}: the corner beside the arch is wall");
            assert!(!scene.meshes.iter().any(|m| m.material.contains("glass") || m.material.contains("leaf")));
        }
    }
}
