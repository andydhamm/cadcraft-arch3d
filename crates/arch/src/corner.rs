//! Two windows joined glass to glass at an outside corner.
//!
//! One place says where a corner window ends. The glass, the frame and the hole in the wall all
//! run to the mitre between the two walls, but each at its own distance from the wall's centre
//! line, so each ends at a different place along the wall. Every consumer — the 3D build, the
//! plan, the frame, the exits and IFC — asks here, and none computes the mitre a second time.

use cadcraft_doc::arch::{ArchId, CornerWindow, Opening, OpeningKind, Wall, WallEnd, opening_label, opening_type::Projection};
use cadcraft_doc::arch::{ArchModel, Side};
use cadcraft_geom::Vec2;

use crate::opening::{MIN_SEPARATION, PlacementError, ROUGH_ALLOWANCE, check_height, min_segment, min_width};
use crate::outer_side::outer_side;

/// The smallest and largest angle between the two walls a corner window can turn through.
pub const CORNER_MIN_ANGLE: f64 = 60.0;
pub const CORNER_MAX_ANGLE: f64 = 135.0;
/// A post between the panes is at least this wide, and at most that.
pub const CORNER_MIN_POST: f64 = 0.02;
pub const CORNER_MAX_POST: f64 = 0.3;
/// Sills and head heights of the two windows must agree within this much.
pub const CORNER_SAME_EPS: f64 = 0.001;
/// How near two wall ends must be to be the same corner point.
const MEET_EPS: f64 = 1e-6;

/// Where a corner window ends, worked out from the corner it is joined at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerGeometry {
    /// The shared centre-line end of the two walls.
    pub corner: Vec2,
    /// The angle between the two walls, measured between the rays that run from the corner
    /// into each wall, in degrees.
    pub angle: f64,
    /// Unit vector from the corner toward where the two outside faces meet.
    pub mitre: Vec2,
    /// This wall's thickness, and the other wall's.
    pub thickness: f64,
    pub other_thickness: f64,
    /// This wall's length, its direction (start to end) and its left normal.
    pub len: f64,
    pub dir: Vec2,
    pub normal: Vec2,
    /// The other wall's length and direction (start to end).
    pub other_len: f64,
    pub other_dir: Vec2,
    /// The end of this wall, and the end of the other wall, at the corner.
    pub end: WallEnd,
    pub other_end: WallEnd,
    /// The other window of the pair.
    pub other: ArchId,
}

/// The end point of `wall` at `end`.
pub fn corner_point(wall: &Wall, end: WallEnd) -> Vec2 {
    match end {
        WallEnd::Start => wall.start,
        WallEnd::End => wall.end,
    }
}

/// The two ends of the two walls that meet at one point, if exactly one pair does.
pub fn corner_ends(a: &Wall, b: &Wall) -> Option<(WallEnd, WallEnd)> {
    let mut found = None;
    for (ea, pa) in [(WallEnd::Start, a.start), (WallEnd::End, a.end)] {
        for (eb, pb) in [(WallEnd::Start, b.start), (WallEnd::End, b.end)] {
            if pa.dist(pb) <= MEET_EPS {
                if found.is_some() {
                    return None;
                }
                found = Some((ea, eb));
            }
        }
    }
    found
}

/// The intersection of the two face lines offset from the centre lines by `o1` and `o2`
/// (signed along each wall's left normal) through `corner`.
fn face_lines(corner: Vec2, dir1: Vec2, o1: f64, dir2: Vec2, o2: f64) -> Option<Vec2> {
    let (n1, n2) = (dir1.perp(), dir2.perp());
    let det = n1.x * n2.y - n1.y * n2.x;
    if det.abs() < 1e-9 {
        return None;
    }
    let a = (o1 * n2.y - o2 * n1.y) / det;
    let b = (n1.x * o2 - n2.x * o1) / det;
    Some(corner + Vec2::new(a, b))
}

/// The geometry of the corner `o` is joined at, from the two openings' stored link; `None`
/// when the link is not answered, the walls do not meet at the named end, or the walls are
/// curved or degenerate.
pub fn corner_geometry(model: &ArchModel, o: &Opening) -> Option<CornerGeometry> {
    let corner = o.corner.as_ref()?;
    let other = model.opening(corner.other)?;
    let (Some(wall), Some(other_wall)) = (model.wall(o.host), model.wall(other.host)) else { return None };
    if wall.is_curved()
        || other_wall.is_curved()
        || !wall.start.is_finite()
        || !wall.end.is_finite()
        || !other_wall.start.is_finite()
        || !other_wall.end.is_finite()
    {
        return None;
    }
    let len = wall.length();
    if !(len.is_finite() && len > 1e-9) {
        return None;
    }
    let (end, other_end) = corner_ends(wall, other_wall)?;
    if end != corner.end {
        return None;
    }
    if other.corner.as_ref().is_none_or(|c| c.other != o.id || c.end != other_end) {
        return None;
    }
    let corner_pt = corner_point(wall, end);
    let dir = (wall.end - wall.start).normalized();
    let other_dir = (other_wall.end - other_wall.start).normalized();
    let ray = |dir: Vec2, end: WallEnd| if end == WallEnd::End { -dir } else { dir };
    let (r1, r2) = (ray(dir, end), ray(other_dir, other_end));
    let angle = r1.dot(r2).clamp(-1.0, 1.0).acos().to_degrees();
    let sign = |wall: &Wall| match outer_side(model, wall) {
        Side::Left => 1.0,
        Side::Right => -1.0,
    };
    let outer = face_lines(corner_pt, dir, sign(wall) * wall.thickness / 2.0, other_dir, sign(other_wall) * other_wall.thickness / 2.0)?;
    if outer.dist(corner_pt) < 1e-9 {
        return None;
    }
    Some(CornerGeometry {
        corner: corner_pt,
        angle,
        mitre: (outer - corner_pt).normalized(),
        thickness: wall.thickness,
        other_thickness: other_wall.thickness,
        len,
        dir,
        normal: dir.perp(),
        other_len: other_wall.length(),
        other_dir,
        end,
        other_end,
        other: corner.other,
    })
}

/// The `u` (distance from the wall's start) at which the line through `corner` at distance
/// `tau` along the wall's left normal meets the mitre: the glass, the frame and the hole each
/// end here, at their own `tau`.
pub fn corner_u_end(geo: &CornerGeometry, tau: f64) -> f64 {
    let base = match geo.end {
        WallEnd::Start => 0.0,
        WallEnd::End => geo.len,
    };
    let along = geo.mitre.dot(geo.normal);
    if along.abs() < 1e-9 {
        return base;
    }
    base + tau * geo.mitre.dot(geo.dir) / along
}

/// The `u` at which `o`'s line at distance `tau` from its centre line ends at its corner;
/// `None` when `o` has no sound corner.
pub fn corner_u_end_for(model: &ArchModel, o: &Opening, tau: f64) -> Option<f64> {
    corner_geometry(model, o).map(|geo| corner_u_end(&geo, tau))
}

/// The offsets that put both windows at their corner, each keeping its width: the window
/// grows away from the corner when it is widened.
pub fn corner_offsets(model: &ArchModel, a: &Opening, b: &Opening) -> Option<(f64, f64)> {
    let offset = |o: &Opening| {
        let wall = model.wall(o.host)?;
        let len = wall.length();
        let end = o.corner.as_ref()?.end;
        Some(match end {
            WallEnd::End => len - o.width / 2.0,
            WallEnd::Start => o.width / 2.0,
        })
    };
    Some((offset(a)?, offset(b)?))
}

/// Put every answered corner pair back at its corner, after a wall moved or a width changed.
/// Returns whether any offset changed.
pub fn settle_corners(model: &mut ArchModel) -> bool {
    let mut changed = false;
    let ids: Vec<ArchId> = model.openings.iter().filter_map(|o| o.corner.as_ref().map(|_| o.id)).collect();
    for id in ids {
        let Some((host, width, end, other)) =
            model.openings.iter().find(|o| o.id == id).and_then(|o| o.corner.as_ref().map(|c| (o.host, o.width, c.end, c.other)))
        else {
            continue;
        };
        let answered = model.openings.iter().find(|o| o.id == other).is_some_and(|o| o.corner.as_ref().is_some_and(|c| c.other == id));
        if !answered {
            continue;
        }
        let Some(len) = model.wall(host).map(|w| w.length()) else { continue };
        let want = match end {
            WallEnd::End => len - width / 2.0,
            WallEnd::Start => width / 2.0,
        };
        if let Some(o) = model.openings.iter_mut().find(|o| o.id == id) {
            if (o.offset - want).abs() > 1e-12 {
                o.offset = want;
                changed = true;
            }
        }
    }
    changed
}

/// Whether `o` is a plain window: a flat window, not a bay, box or bow, and not a door, a
/// garage door, a niche or a cased opening.
pub fn is_plain_window(o: &Opening) -> bool {
    o.kind == OpeningKind::Window && matches!(o.opening_type(), cadcraft_doc::arch::OpeningType::Window(w) if w.projection == Projection::Flat)
}

/// Whether the corner is an inside one: the mitre toward where the two outer faces meet points
/// into the wedge between the rays that run from the corner into the walls. At an outside corner
/// the outer faces meet on the far side of the corner from that wedge, so the mitre points away
/// from it. The footprint is not asked: it is itself a thickness larger than the walls, and a
/// probe a thickness out from the corner falls in it at an outside corner too.
fn is_inside_corner(model: &ArchModel, wall_a: &Wall, end_a: WallEnd, wall_b: &Wall, end_b: WallEnd, corner_pt: Vec2, r1: Vec2, r2: Vec2) -> bool {
    let dir_a = (wall_a.end - wall_a.start).normalized();
    let dir_b = (wall_b.end - wall_b.start).normalized();
    let sign = |wall: &Wall| match outer_side(model, wall) {
        Side::Left => 1.0,
        Side::Right => -1.0,
    };
    let Some(outer) = face_lines(corner_pt, dir_a, sign(wall_a) * wall_a.thickness / 2.0, dir_b, sign(wall_b) * wall_b.thickness / 2.0) else {
        return false;
    };
    let mitre = outer - corner_pt;
    let wedge = r1 + r2;
    mitre.len() > 1e-9 && wedge.len() > 1e-9 && mitre.dot(wedge) > 0.0
}

/// Whether joining `a` and `b` at a corner with a `post` (0 for glass meeting glass) is
/// allowed, and why not when it is not.
#[allow(clippy::too_many_arguments)]
pub fn validate_corner(model: &ArchModel, a: &Opening, b: &Opening, post: f64) -> Result<(), PlacementError> {
    let bad = |msg: String| PlacementError(msg);
    if a.id == b.id {
        return Err(bad(format!("opening {} cannot be joined to itself", opening_label(a.id))));
    }
    if !post.is_finite() || !(post == 0.0 || (CORNER_MIN_POST..=CORNER_MAX_POST).contains(&post)) {
        return Err(bad(format!("post {post} is not 0 or between {CORNER_MIN_POST} and {CORNER_MAX_POST} m")));
    }
    for o in [a, b] {
        if o.kind != OpeningKind::Window {
            return Err(bad(format!("opening {} is a {:?}: only windows are joined at a corner", opening_label(o.id), o.kind)));
        }
        if !is_plain_window(o) {
            let kind = match o.opening_type() {
                cadcraft_doc::arch::OpeningType::Window(w) => match w.projection {
                    Projection::Bay => "bay",
                    Projection::Box => "box bay",
                    Projection::Bow => "bow",
                    Projection::Flat => "window",
                },
                _ => "window",
            };
            return Err(bad(format!("opening {} is a {} window: only flat windows are joined at a corner", opening_label(o.id), kind)));
        }
        if o.shutters.is_some() {
            return Err(bad(format!("opening {} has shutters: take them off before joining at a corner", opening_label(o.id))));
        }
        if o.window_box.is_some() {
            return Err(bad(format!("opening {} has a window box: take it off before joining at a corner", opening_label(o.id))));
        }
        if !o.width.is_finite() || !o.height.is_finite() || !o.sill.is_finite() || o.width <= 0.0 || o.height <= 0.0 || o.sill < 0.0 {
            return Err(bad(format!("opening {} has no usable size", opening_label(o.id))));
        }
    }
    if a.host == b.host {
        return Err(bad(format!("openings {} and {} are in the same wall", opening_label(a.id), opening_label(b.id))));
    }
    let (Some(wall_a), Some(wall_b)) = (model.wall(a.host), model.wall(b.host)) else {
        return Err(bad("a corner window's wall is not there".into()));
    };
    if wall_a.is_curved() || wall_b.is_curved() {
        return Err(bad("corner windows go in straight walls".into()));
    }
    if !wall_a.exterior || !wall_b.exterior {
        return Err(bad("corner windows go in outside walls".into()));
    }
    if wall_a.base_level != wall_b.base_level {
        return Err(bad(format!("walls {} and {} are on different levels", a.host, b.host)));
    }
    if (a.sill - b.sill).abs() > CORNER_SAME_EPS {
        return Err(bad(format!("openings {} and {} have different sills", opening_label(a.id), opening_label(b.id))));
    }
    if ((a.sill + a.height) - (b.sill + b.height)).abs() > CORNER_SAME_EPS {
        return Err(bad(format!("openings {} and {} have different head heights", opening_label(a.id), opening_label(b.id))));
    }
    let Some((end_a, end_b)) = corner_ends(wall_a, wall_b) else {
        return Err(bad(format!("walls {} and {} do not meet at a corner", a.host, b.host)));
    };
    let corner_pt = corner_point(wall_a, end_a);
    if model
        .walls
        .iter()
        .any(|w| w.id != wall_a.id && w.id != wall_b.id && (w.start.dist(corner_pt) <= MEET_EPS || w.end.dist(corner_pt) <= MEET_EPS))
    {
        return Err(bad("a third wall meets at this corner".into()));
    }
    let dir_a = (wall_a.end - wall_a.start).normalized();
    let dir_b = (wall_b.end - wall_b.start).normalized();
    let ray = |dir: Vec2, end: WallEnd| if end == WallEnd::End { -dir } else { dir };
    let (r1, r2) = (ray(dir_a, end_a), ray(dir_b, end_b));
    let angle = r1.dot(r2).clamp(-1.0, 1.0).acos().to_degrees();
    if !(CORNER_MIN_ANGLE..=CORNER_MAX_ANGLE).contains(&angle) {
        return Err(bad(format!("the corner is {angle:.0} degrees: corner windows need {CORNER_MIN_ANGLE:.0} to {CORNER_MAX_ANGLE:.0} degrees")));
    }
    if is_inside_corner(model, wall_a, end_a, wall_b, end_b, corner_pt, r1, r2) {
        return Err(bad("windows are joined at outside corners".into()));
    }
    for (o, wall, end) in [(a, wall_a, end_a), (b, wall_b, end_b)] {
        let ch = check_height(model, o);
        if o.sill + ch > wall.height + 1e-9 {
            return Err(bad(format!("opening {} does not fit under the top of its wall", opening_label(o.id))));
        }
        if o.width < min_width(o.kind, &o.opening_type()) {
            return Err(bad(format!("opening {} is too narrow", opening_label(o.id))));
        }
        // The far side keeps the ordinary segment; the rough span is clamped at the corner
        // end, where it runs to the mitre.
        let len = wall.length();
        let (offset, rough) = match end {
            WallEnd::End => (len - o.width / 2.0, o.width + ROUGH_ALLOWANCE),
            WallEnd::Start => (o.width / 2.0, o.width + ROUGH_ALLOWANCE),
        };
        let (r0, r1) = ((offset - rough / 2.0).clamp(0.0, len), (offset + rough / 2.0).clamp(0.0, len));
        let seg = min_segment(&o.opening_type());
        if end == WallEnd::End && r0 < seg - 1e-9 || end == WallEnd::Start && r1 > len - seg + 1e-9 {
            return Err(bad(format!("wall w{} is too short for opening {} at its corner", wall.id.0, opening_label(o.id))));
        }
        for other in model.openings_on(wall.id) {
            if other.id == o.id || !other.rough_width.is_finite() {
                continue;
            }
            let (o0, o1) = (other.offset - other.rough_width / 2.0, other.offset + other.rough_width / 2.0);
            let gap = (o0 - r1).max(r0 - o1);
            let need = if other.mull_group.is_some() { 0.0 } else { MIN_SEPARATION };
            if gap < need - 1e-9 {
                return Err(bad(format!(
                    "opening {} is too close to opening {} on wall w{}",
                    opening_label(o.id),
                    opening_label(other.id),
                    wall.id.0
                )));
            }
        }
    }
    Ok(())
}

/// The corner links `a` and `b` carry when joined at `end_a` / `end_b` with a `post`.
pub fn corner_pair(a: &Opening, b: &Opening, end_a: WallEnd, end_b: WallEnd, post: f64) -> (CornerWindow, CornerWindow) {
    (CornerWindow { other: b.id, end: end_a, post, ..Default::default() }, CornerWindow { other: a.id, end: end_b, post, ..Default::default() })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{OpeningKind, Wall};

    fn box_b() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        m
    }

    fn window(host: u32, offset: f64) -> Opening {
        let mut o = Opening::new(ArchId(host), offset, 1.2, 1.2, OpeningKind::Window);
        o.sill = 0.9;
        o
    }

    fn joined(m: &mut ArchModel, a: &Opening, b: &Opening, post: f64) {
        let mut a = a.clone();
        a.id = ArchId(0);
        let mut b = b.clone();
        b.id = ArchId(1);
        let (ca, cb) = corner_pair(&a, &b, WallEnd::End, WallEnd::Start, post);
        a.corner = Some(Box::new(ca));
        b.corner = Some(Box::new(cb));
        m.put_opening(a);
        m.put_opening(b);
    }

    #[test]
    fn a_right_angle_corner_ends_glass_on_the_mitre() {
        let mut m = box_b();
        let a = window(0, 9.3);
        let b = window(1, 2.0);
        joined(&mut m, &a, &b, 0.0);
        let a = m.opening(ArchId(0)).unwrap().clone();
        let geo = corner_geometry(&m, &a).unwrap();
        assert!((geo.angle - 90.0).abs() < 1e-9);
        // A line 5 cm to the outside of the centre line meets the mitre 5 cm past the end.
        assert!((corner_u_end(&geo, -0.05) - 10.05).abs() < 1e-9);
        assert!((corner_u_end(&geo, -0.005) - 10.005).abs() < 1e-9);
        // The centre line itself ends at the corner point.
        assert!((corner_u_end(&geo, 0.0) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn unequal_thicknesses_move_the_mitre() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.3));
        let a = window(0, 9.3);
        let b = window(1, 2.0);
        joined(&mut m, &a, &b, 0.0);
        let a = m.opening(ArchId(0)).unwrap().clone();
        let geo = corner_geometry(&m, &a).unwrap();
        // Outer faces meet at (10.15, -0.1); a line 5 cm outside the south wall meets
        // the mitre through (10, 0) and (10.15, -0.1) at x = 10.075.
        assert!((corner_u_end(&geo, -0.05) - 10.075).abs() < 1e-9, "{}", corner_u_end(&geo, -0.05));
    }

    #[test]
    fn settle_puts_both_back_at_the_corner() {
        let mut m = box_b();
        joined(&mut m, &window(0, 9.3), &window(1, 2.0), 0.0);
        let a = m.opening(ArchId(0)).unwrap().clone();
        let b = m.opening(ArchId(1)).unwrap().clone();
        assert!(validate_corner(&m, &a, &b, 0.0).is_ok());
        for o in &mut m.openings {
            o.offset = 5.0;
        }
        assert!(settle_corners(&mut m));
        assert!((m.opening(ArchId(0)).unwrap().offset - 9.4).abs() < 1e-9);
        assert!((m.opening(ArchId(1)).unwrap().offset - 0.6).abs() < 1e-9);
    }

    #[test]
    fn a_shallow_outside_corner_of_thick_walls_joins() {
        // [0,0] [6,0] [9.54,3.54] is 135 degrees, outside, at 0.3 thick: a probe a thickness
        // out from the corner falls in the footprint, but the mitre points away from the wedge.
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), 0.3));
        m.push_wall(Wall::new(Vec2::new(6.0, 0.0), Vec2::new(9.54, 3.54), 0.3));
        let mut b = window(1, 2.0);
        b.id = ArchId(1);
        assert!(validate_corner(&m, &window(0, 5.0), &b, 0.0).is_ok());
    }

    #[test]
    fn a_window_joined_to_itself_and_a_door_are_refused() {
        let mut m = box_b();
        let a = window(0, 5.0);
        let e = validate_corner(&m, &a, &a, 0.0).unwrap_err();
        assert!(e.0.contains("itself"), "{}", e.0);
        let mut door = Opening::new(ArchId(0), 5.0, 0.9, 2.1, OpeningKind::Door);
        door.sill = 0.9;
        let mut other = window(1, 2.0);
        other.id = ArchId(1);
        let e = validate_corner(&m, &door, &other, 0.0).unwrap_err();
        assert!(e.0.contains("only windows"), "{}", e.0);
    }

    #[test]
    fn different_sills_and_a_bad_post_are_refused() {
        let m = box_b();
        let mut b = window(1, 2.0);
        b.id = ArchId(1);
        b.sill = 0.95;
        assert!(validate_corner(&m, &window(0, 5.0), &b, 0.0).unwrap_err().0.contains("different sills"));
        let (mut a, mut b) = (window(0, 5.0), window(1, 2.0));
        b.id = ArchId(1);
        assert!(validate_corner(&m, &a, &b, 0.01).unwrap_err().0.contains("post"));
        assert!(validate_corner(&m, &a, &b, 0.4).unwrap_err().0.contains("post"));
        assert!(validate_corner(&m, &a, &b, 0.05).is_ok());
    }
}
