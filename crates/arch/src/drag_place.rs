//! Pure rules for dragging and dropping objects onto walls.
//!
//! This module implements the "back to wall" logic used when a user drags an object (like a
//! cabinet or fixture) near a wall. It determines if the object should snap to the wall face,
//! how it should rotate, and whether the final position is valid.

use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::Vec2;

/// The distance in meters within which an object snaps its back to a wall face.
pub const BACK_SNAP: f64 = 0.3;

/// How far into a wall a point may round and still count as on its face, in meters.
const ON_FACE: f64 = 1e-6;

/// The result of a drop operation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dropped {
    /// The final center position of the object.
    pub at: Vec2,
    /// The final rotation in degrees (counter-clockwise).
    pub rotation: f64,
    /// The wall the object is backed against, if any.
    pub against: Option<ArchId>,
}

/// Reasons why a drop might be refused.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DropRefusal {
    /// The object would overlap the body of a wall.
    InsideWall(ArchId),
    /// Input coordinates were not finite.
    NotFinite,
}

/// Snap an angle in degrees to the nearest multiple of `step`.
///
/// The result is normalized to the range `[0, 360)`.
/// If `step` is 0 or non-finite, returns the input normalized to `[0, 360)`.
pub fn snap_angle(degrees: f64, step: f64) -> f64 {
    if !degrees.is_finite() {
        return 0.0;
    }
    let mut d = degrees % 360.0;
    if d < 0.0 {
        d += 360.0;
    }
    if !step.is_finite() || step <= 0.0 {
        return d;
    }

    // Find the nearest multiple.
    // We check the two nearest multiples: floor and ceil.
    let lower = (d / step).floor() * step;
    let upper = (d / step).ceil() * step;

    let dist_lower = (d - lower).abs();
    let dist_upper = (d - upper).abs();

    let mut snapped = if dist_lower <= dist_upper { lower } else { upper };

    let mut result = snapped % 360.0;
    if result < 0.0 {
        result += 360.0;
    }
    // Avoid returning -0.0
    if result == 0.0 { 0.0 } else { result }
}

/// Calculate the four corners of a rotated rectangle.
///
/// `center` is the center of the rectangle.
/// `size` is `[width, depth]` (local x, local y).
/// `rotation_deg` is the rotation in degrees counter-clockwise.
fn rect_corners(center: Vec2, size: [f64; 2], rotation_deg: f64) -> [Vec2; 4] {
    let hw = size[0] / 2.0;
    let hd = size[1] / 2.0;
    let rad = rotation_deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();

    // Local corners relative to center
    // 0: bottom-left (-hw, -hd)
    // 1: bottom-right (hw, -hd)
    // 2: top-right (hw, hd)
    // 3: top-left (-hw, hd)
    let pts = [Vec2::new(-hw, -hd), Vec2::new(hw, -hd), Vec2::new(hw, hd), Vec2::new(-hw, hd)];

    let mut out = [Vec2::ZERO; 4];
    for (i, p) in pts.iter().enumerate() {
        // Rotate CCW
        let rx = p.x * cos - p.y * sin;
        let ry = p.x * sin + p.y * cos;
        out[i] = Vec2::new(center.x + rx, center.y + ry);
    }
    out
}

/// Check if a point is inside a wall's 2D footprint (ignoring Z).
///
/// Walls are treated as rectangles defined by their centerline and thickness.
fn point_in_wall(p: Vec2, wall: &Wall) -> bool {
    if wall.thickness <= 0.0 {
        return false;
    }
    let start = wall.start;
    let end = wall.end;
    let dir = end - start;
    let len = dir.len();
    if len <= 1e-6 {
        // Degenerate wall, treat as circle or point?
        // For simplicity, if length is near zero, check distance to start.
        return (p - start).len() <= wall.thickness / 2.0;
    }
    let len_sq = len * len;

    // Project p onto line segment start-end
    let t = (p - start).dot(dir) / len_sq;
    // Clamp t to [0, 1] to find closest point on segment
    let clamped_t = t.clamp(0.0, 1.0);
    let closest = start + dir * clamped_t;
    let dist = (p - closest).len();

    dist <= wall.thickness / 2.0
}

/// Calculate the four corners of a wall's 2D footprint.
fn wall_corners(wall: &Wall) -> [Vec2; 4] {
    let start = wall.start;
    let end = wall.end;
    let dir = end - start;
    let len = dir.len();
    if len <= 1e-6 {
        // Degenerate wall
        let r = wall.thickness / 2.0;
        return [
            Vec2::new(start.x - r, start.y - r),
            Vec2::new(start.x + r, start.y - r),
            Vec2::new(start.x + r, start.y + r),
            Vec2::new(start.x - r, start.y + r),
        ];
    }
    let unit_dir = dir / len;
    let normal = Vec2::new(-unit_dir.y, unit_dir.x);
    let half_thick = wall.thickness / 2.0;

    // Wall corners: start-left, start-right, end-right, end-left
    // Or simply: start + n*h, start - n*h, end - n*h, end + n*h
    let c0 = start + normal * half_thick;
    let c1 = start - normal * half_thick;
    let c2 = end - normal * half_thick;
    let c3 = end + normal * half_thick;

    [c0, c1, c2, c3]
}

/// Check if two convex polygons (rectangles) intersect using Separating Axis Theorem.
///
/// Returns true if they overlap.
fn rects_intersect(a: &[Vec2; 4], b: &[Vec2; 4]) -> bool {
    // Helper to get axes for a polygon (normals of edges)
    let get_axes = |poly: &[Vec2; 4]| -> [Vec2; 2] {
        // Only need 2 unique axes for a rectangle (orthogonal pairs)
        let e0 = poly[1] - poly[0];
        let e1 = poly[2] - poly[1];
        // Normal to e0 and e1
        [Vec2::new(-e0.y, e0.x), Vec2::new(-e1.y, e1.x)]
    };

    let axes_a = get_axes(a);
    let axes_b = get_axes(b);

    for axis in axes_a.iter().chain(axes_b.iter()) {
        // Project both polygons onto axis
        let mut min_a = f64::MAX;
        let mut max_a = f64::MIN;
        for p in a.iter() {
            let proj = p.dot(*axis);
            if proj < min_a {
                min_a = proj;
            }
            if proj > max_a {
                max_a = proj;
            }
        }

        let mut min_b = f64::MAX;
        let mut max_b = f64::MIN;
        for p in b.iter() {
            let proj = p.dot(*axis);
            if proj < min_b {
                min_b = proj;
            }
            if proj > max_b {
                max_b = proj;
            }
        }

        // Check for separation
        if max_a < min_b || max_b < min_a {
            return false;
        }
    }

    true
}

/// Check if the rotated rectangle overlaps the wall's body.
fn rect_overlaps_wall(corners: &[Vec2; 4], wall: &Wall) -> bool {
    let wall_rect = wall_corners(wall);
    rects_intersect(corners, &wall_rect)
}

/// Find the nearest wall face to a rotated rectangle, considering only walls on `level`.
///
/// Returns `(wall_id, face_normal, face_point, distance)`.
/// `face_normal` points away from the wall body.
/// `distance` is the minimum distance from the rectangle to the wall face.
fn nearest_wall_face_rect(model: &ArchModel, level: usize, rect_corners: &[Vec2; 4], at: Vec2) -> Option<(ArchId, Vec2, Vec2, f64)> {
    let mut best: Option<(ArchId, Vec2, Vec2, f64)> = None;
    let mut best_dist = f64::MAX;

    let levels = &model.levels;
    let current_level = levels.get(level)?;

    for wall in model.walls.iter() {
        if !wall.spans_level(current_level, levels) {
            continue;
        }
        if wall.thickness <= 0.0 {
            continue; // Room divider
        }

        let start = wall.start;
        let end = wall.end;
        let dir = end - start;
        let len = dir.len();
        if len <= 1e-6 {
            continue;
        }
        let unit_dir = dir / len;
        let normal = Vec2::new(-unit_dir.y, unit_dir.x); // Left normal

        // Determine which side of the wall the center 'at' is on
        // to pick the relevant face.
        let v_center = at - start;
        let dot_normal_center = v_center.dot(normal);

        // We evaluate distance to both faces, but primarily care about the one
        // facing the object.

        let half_thick = wall.thickness / 2.0;

        // Calculate distance from rectangle to wall centerline
        // We can approximate by checking distance from each corner to the segment
        let mut min_dist_to_center = f64::MAX;
        let mut closest_point_on_segment = Vec2::ZERO;

        for &p in rect_corners {
            let t = (p - start).dot(unit_dir);
            let clamped_t = t.clamp(0.0, len);
            let closest = start + unit_dir * clamped_t;
            let d = (p - closest).len();
            if d < min_dist_to_center {
                min_dist_to_center = d;
                closest_point_on_segment = closest;
            }
        }

        // Distance to face is distance to centerline minus half thickness
        let dist_to_face = (min_dist_to_center - half_thick).max(0.0);

        // Determine which face is closer to the rectangle's center
        // If the center is on the left side, the left face is the primary candidate.
        // If the center is on the right side, the right face is the primary candidate.

        let face_normal;
        let face_point;

        if dot_normal_center >= 0.0 {
            face_normal = normal;
            face_point = closest_point_on_segment + normal * half_thick;
        } else {
            face_normal = -normal;
            face_point = closest_point_on_segment - normal * half_thick;
        }

        // If the rectangle overlaps the wall, distance is 0.
        // We use the SAT check later for exact overlap, but for snapping distance,
        // if it overlaps, dist is 0.
        let wall_rect = wall_corners(wall);
        let overlaps = rects_intersect(rect_corners, &wall_rect);
        let effective_dist = if overlaps { 0.0 } else { dist_to_face };

        if effective_dist < best_dist {
            best_dist = effective_dist;
            best = Some((wall.id, face_normal, face_point, effective_dist));
        }
    }

    best
}

/// Drop an object onto the model, potentially snapping it to a wall.
///
/// `size` is `[width, depth]` in local coordinates (x, y).
/// `at` is the desired center position.
/// `rotation` is the desired rotation in degrees.
/// `level` is the level index.
pub fn drop_object(model: &ArchModel, level: usize, size: [f64; 2], at: Vec2, rotation: f64) -> Result<Dropped, DropRefusal> {
    if !at.is_finite() || !rotation.is_finite() || !size[0].is_finite() || !size[1].is_finite() {
        return Err(DropRefusal::NotFinite);
    }

    let mut final_at = at;
    let mut final_rot = rotation;
    let mut against = None;

    let levels = &model.levels;
    let current_level = levels.get(level).ok_or(DropRefusal::NotFinite)?;
    for wall in model.walls.iter() {
        if !wall.spans_level(current_level, levels) || wall.thickness <= 0.0 {
            continue;
        }
        if point_in_wall(at, wall) {
            return Err(DropRefusal::InsideWall(wall.id));
        }
    }

    let corners = rect_corners(at, size, rotation);

    // Find nearest wall face to the rectangle
    if let Some((wall_id, face_normal, face_point, dist)) = nearest_wall_face_rect(model, level, &corners, at) {
        let wall = model.wall(wall_id).ok_or(DropRefusal::NotFinite)?; // Should exist

        // Check if we should snap
        // Condition 1: Overlap with wall body
        let overlaps = rect_overlaps_wall(&corners, wall);

        // Condition 2: Within BACK_SNAP of the face on the side of 'at'
        if overlaps || dist <= BACK_SNAP {
            // Snap logic based on tests:
            // 1. Rotation: Align Local -Y (Back) with Wall Outward Normal.
            //    This means the object's Front (Local +Y) points towards the wall.
            //    Local -Y is (0, -1). We want rotated (0, -1) to be (nx, ny).
            //    Rotation R maps (0, -1) to (nx, ny).
            //    (sin R, -cos R) = (nx, ny) => sin R = nx, cos R = -ny.
            //    R = atan2(nx, -ny).
            let target_rot_rad = face_normal.x.atan2(-face_normal.y);
            let target_rot_deg = target_rot_rad.to_degrees();

            final_rot = target_rot_deg;
            if final_rot < 0.0 {
                final_rot += 360.0;
            }

            // 2. Position: Move along face normal so Back lies on the face.
            //    The Back is the local -Y edge.
            //    With the rotation above, local -Y aligns with face_normal (away from wall).
            //    So the vector from center to back center is face_normal * (depth/2).
            //    back_center = final_at - face_normal * (size[1] / 2.0).
            //    We want back_center to lie on the face.
            //    The face is at distance wall.thickness/2 from the centerline.
            //    So final_at should be at distance wall.thickness/2 + size[1]/2 from centerline.
            //    We keep the position along the wall by projecting 'at' onto the wall segment.

            let wall = model.wall(wall_id).ok_or(DropRefusal::NotFinite)?;
            let start = wall.start;
            let end = wall.end;
            let dir = end - start;
            let len_sq = dir.dot(dir);

            // Project 'at' onto the wall segment to keep position along the wall
            let t = if len_sq > 1e-12 { ((at - start).dot(dir) / len_sq).clamp(0.0, 1.0) } else { 0.0 };
            let projected_center = start + dir * t;

            // Offset from centerline: half wall thickness + half object depth
            let offset_dist = wall.thickness / 2.0 + size[1] / 2.0;

            final_at = projected_center + face_normal * offset_dist;
            against = Some(wall_id);
        }
    }

    // Final overlap check
    let final_corners = rect_corners(final_at, size, final_rot);

    for wall in model.walls.iter() {
        if !wall.spans_level(current_level, levels) {
            continue;
        }
        if wall.thickness <= 0.0 {
            continue;
        }

        // If we backed onto this wall, we allow touching (tolerance 1e-6)
        if against == Some(wall.id) {
            // Check for deep overlap, not just touching.
            // We use SAT to check intersection. If they intersect, we check if the
            // intersection is significant (more than just touching).
            // Since SAT returns true for touching, we can shrink the object slightly
            // or check penetration depth.
            // Simpler approach: if SAT says they intersect, check if any corner of the
            // object is strictly inside the wall (distance to centerline < half_thick - eps).

            let wall_rect = wall_corners(wall);
            if rects_intersect(&final_corners, &wall_rect) {
                // Check for strict interior penetration
                let half_thick = wall.thickness / 2.0;
                let mut deep_overlap = false;
                for &c in &final_corners {
                    if point_in_wall(c, wall) {
                        // Check depth of penetration
                        let start = wall.start;
                        let end = wall.end;
                        let dir = end - start;
                        let len = dir.len();
                        if len > 1e-6 {
                            let unit_dir = dir / len;
                            let t = (c - start).dot(unit_dir).clamp(0.0, len);
                            let closest = start + unit_dir * t;
                            let dist = (c - closest).len();
                            if dist < half_thick - 1e-6 {
                                deep_overlap = true;
                                break;
                            }
                        }
                    }
                }
                if deep_overlap {
                    return Err(DropRefusal::InsideWall(wall.id));
                }
            }
        } else {
            if rect_overlaps_wall(&final_corners, wall) {
                return Err(DropRefusal::InsideWall(wall.id));
            }
        }
    }

    Ok(Dropped { at: final_at, rotation: final_rot, against })
}

/// The placement frame used when dropping an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropFrame {
    /// The stored point is the object centre; its front is local `-y`.
    CenterFrontMinusY,
    /// The stored point is the centre of the back edge; its front is local `+y`.
    BackEdgeFrontPlusY,
}

/// Drop an object using the placement frame its owner stores.
pub fn drop_object_with_frame(
    model: &ArchModel,
    level: usize,
    size: [f64; 2],
    at: Vec2,
    rotation: f64,
    frame: DropFrame,
) -> Result<Dropped, DropRefusal> {
    match frame {
        DropFrame::CenterFrontMinusY => drop_object(model, level, size, at, rotation),
        DropFrame::BackEdgeFrontPlusY => drop_casework_object(model, level, size, at, rotation),
    }
}

/// Calculate the four corners of a casework footprint whose stored point is the back-edge centre.
fn rect_corners_from_back(center: Vec2, size: [f64; 2], rotation_deg: f64) -> [Vec2; 4] {
    let half_width = size[0] / 2.0;
    let depth = size[1];
    let rad = rotation_deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();
    let right = Vec2::new(cos, sin);
    let forward = Vec2::new(-sin, cos);
    [
        center - right * half_width,
        center + right * half_width,
        center + right * half_width + forward * depth,
        center - right * half_width + forward * depth,
    ]
}

/// Find the nearest wall face to a point, considering only walls on `level`.
fn nearest_wall_face_point(model: &ArchModel, level: usize, at: Vec2) -> Option<(ArchId, Vec2, f64)> {
    let levels = &model.levels;
    let current_level = levels.get(level)?;
    let mut best: Option<(ArchId, Vec2, f64)> = None;
    let mut best_dist = f64::MAX;

    for wall in model.walls.iter() {
        if !wall.spans_level(current_level, levels) || wall.thickness <= 0.0 {
            continue;
        }
        let start = wall.start;
        let end = wall.end;
        let dir = end - start;
        let len = dir.len();
        if len <= 1e-6 {
            continue;
        }
        let unit_dir = dir / len;
        let normal = Vec2::new(-unit_dir.y, unit_dir.x);
        let v = at - start;
        let t = v.dot(unit_dir).clamp(0.0, len);
        let closest = start + unit_dir * t;
        let dist_to_center = (at - closest).len();
        let dist_to_face = (dist_to_center - wall.thickness / 2.0).max(0.0);
        let face_normal = if v.dot(normal) >= 0.0 { normal } else { -normal };
        if dist_to_face < best_dist {
            best_dist = dist_to_face;
            best = Some((wall.id, face_normal, dist_to_face));
        }
    }

    best
}

/// Drop a cabinet or fixture whose stored point is the centre of its back edge.
pub fn drop_casework_object(model: &ArchModel, level: usize, size: [f64; 2], at: Vec2, rotation: f64) -> Result<Dropped, DropRefusal> {
    if !at.is_finite() || !rotation.is_finite() || !size[0].is_finite() || !size[1].is_finite() {
        return Err(DropRefusal::NotFinite);
    }

    let levels = &model.levels;
    let current_level = levels.get(level).ok_or(DropRefusal::NotFinite)?;
    for wall in model.walls.iter() {
        if !wall.spans_level(current_level, levels) || wall.thickness <= 0.0 {
            continue;
        }
        let within = Wall { thickness: wall.thickness - 2.0 * ON_FACE, ..wall.clone() };
        if point_in_wall(at, &within) {
            return Err(DropRefusal::InsideWall(wall.id));
        }
    }

    let mut final_at = at;
    let mut final_rot = rotation;
    let mut against = None;

    if let Some((wall_id, face_normal, dist)) = nearest_wall_face_point(model, level, at) {
        if dist <= BACK_SNAP {
            // Casework stores the centre of its back edge and faces local +y, so align +y with the face normal.
            let target_rot_rad = (-face_normal.x).atan2(face_normal.y);
            final_rot = target_rot_rad.to_degrees();
            if final_rot < 0.0 {
                final_rot += 360.0;
            }

            let wall = model.wall(wall_id).ok_or(DropRefusal::NotFinite)?;
            let start = wall.start;
            let end = wall.end;
            let dir = end - start;
            let len_sq = dir.dot(dir);
            let t = if len_sq > 1e-12 { ((at - start).dot(dir) / len_sq).clamp(0.0, 1.0) } else { 0.0 };
            let projected_center = start + dir * t;
            final_at = projected_center + face_normal * (wall.thickness / 2.0);
            against = Some(wall_id);
        }
    }

    let final_corners = rect_corners_from_back(final_at, size, final_rot);
    for wall in model.walls.iter() {
        if !wall.spans_level(current_level, levels) || wall.thickness <= 0.0 {
            continue;
        }
        if against == Some(wall.id) {
            let wall_rect = wall_corners(wall);
            if rects_intersect(&final_corners, &wall_rect) {
                let half_thick = wall.thickness / 2.0;
                let mut deep_overlap = false;
                for &c in &final_corners {
                    if point_in_wall(c, wall) {
                        let start = wall.start;
                        let end = wall.end;
                        let dir = end - start;
                        let len = dir.len();
                        if len > 1e-6 {
                            let unit_dir = dir / len;
                            let t = (c - start).dot(unit_dir).clamp(0.0, len);
                            let closest = start + unit_dir * t;
                            let dist = (c - closest).len();
                            if dist < half_thick - 1e-6 {
                                deep_overlap = true;
                                break;
                            }
                        }
                    }
                }
                if deep_overlap {
                    return Err(DropRefusal::InsideWall(wall.id));
                }
            }
        } else if rect_overlaps_wall(&final_corners, wall) {
            return Err(DropRefusal::InsideWall(wall.id));
        }
    }

    Ok(Dropped { at: final_at, rotation: final_rot, against })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::{ArchModel, Wall};
    use cadcraft_geom::Vec2;

    #[test]
    fn snap_angle_rounds_to_fifteen_degrees() {
        assert_eq!(snap_angle(0.0, 15.0), 0.0);
        assert_eq!(snap_angle(7.0, 15.0), 0.0);
        assert_eq!(snap_angle(8.0, 15.0), 15.0);
        assert_eq!(snap_angle(14.0, 15.0), 15.0);
        assert_eq!(snap_angle(16.0, 15.0), 15.0);
        assert_eq!(snap_angle(22.0, 15.0), 15.0);
        assert_eq!(snap_angle(23.0, 15.0), 30.0);
        assert_eq!(snap_angle(359.0, 15.0), 0.0);
        assert_eq!(snap_angle(-10.0, 15.0), 345.0);

        assert_eq!(snap_angle(100.0, 15.0), 105.0);
        assert_eq!(snap_angle(100.0, 0.0), 100.0);
    }

    #[test]
    fn a_drop_in_open_floor_is_unchanged() {
        let mut model = ArchModel::default();
        // Add a wall far away
        model.push_wall(Wall::new(Vec2::new(10.0, 10.0), Vec2::new(10.0, 20.0), 0.2));

        let at = Vec2::new(0.0, 0.0);
        let rotation = 45.0;
        let size = [1.0, 1.0];

        let result = drop_object(&model, 0, size, at, rotation).unwrap();

        assert_eq!(result.at, at);
        assert_eq!(result.rotation, rotation);
        assert_eq!(result.against, None);
    }

    #[test]
    fn a_drop_near_a_wall_backs_onto_its_face() {
        let mut model = ArchModel::default();
        // Wall along X axis at y=0, from x=0 to x=10. Thickness 0.2.
        // Face at y=0.1 (top) and y=-0.1 (bottom).
        let wall_id = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        // Drop object at (5, 0.2) with rotation 0.
        // Object size 1x1.
        // At (5, 0.2). Wall face at y=0.1.
        // Distance to face = 0.1. < BACK_SNAP (0.3).
        // Should snap.

        let at = Vec2::new(5.0, 0.2);
        let rotation = 0.0;
        let size = [1.0, 1.0];

        let result = drop_object(&model, 0, size, at, rotation).unwrap();

        assert_eq!(result.against, Some(wall_id));

        // Back should be on face y=0.1.
        // Object back is local -Y.
        // If it backs onto the top face (y=0.1), it should face UP (away from wall).
        // Wall is at y=0. Top face normal is (0, 1).
        // Object back (local -Y) should align with (0, 1).
        // Local -Y is (0, -1). To align with (0, 1), rotate 180 degrees.
        // So rotation should be 180.

        assert!((result.rotation - 180.0).abs() < 1e-6);

        // Position: Back center should be at y=0.1.
        // Object center is at y = back_center + depth/2 * normal.
        // depth = 1.0. normal = (0, 1).
        // center y = 0.1 + 0.5 = 0.6.
        assert!((result.at.y - 0.6).abs() < 1e-6);
        // X position kept.
        assert!((result.at.x - 5.0).abs() < 1e-6);
    }

    #[test]
    fn a_backed_object_faces_the_room() {
        let mut model = ArchModel::default();
        // Wall along X axis at y=0.
        let wall_id = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        // Drop object from below (y < 0).
        let at = Vec2::new(5.0, -0.2);
        let rotation = 0.0;
        let size = [1.0, 1.0];

        let result = drop_object(&model, 0, size, at, rotation).unwrap();

        assert_eq!(result.against, Some(wall_id));

        // Wall bottom face at y=-0.1. Normal (0, -1).
        // Object back (local -Y) should align with (0, -1).
        // Local -Y is (0, -1). Already aligned. Rotation 0.
        assert!((result.rotation - 0.0).abs() < 1e-6);

        // Back center at y=-0.1.
        // Center y = -0.1 - 0.5 = -0.6.
        assert!((result.at.y - (-0.6)).abs() < 1e-6);
    }

    #[test]
    fn a_drop_into_a_corner_too_tight_is_refused() {
        let mut model = ArchModel::default();
        // Two walls forming a corner.
        // Wall 1: (0,0) to (10,0).
        // Wall 2: (0,0) to (0,10).
        let w1 = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let w2 = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0), 0.2));

        // Drop a large object in the corner.
        // Size 1x1.
        // Try to drop at (0.1, 0.1) with rotation 0.
        // It will try to back onto one of the walls.
        // Let's say it backs onto Wall 1 (y=0).
        // It rotates 180, moves to y=0.6.
        // Its footprint is x in [-0.5, 0.5], y in [0.1, 1.1].
        // Wall 2 is at x=0, thickness 0.2. Body x in [-0.1, 0.1].
        // The object overlaps Wall 2.
        // Should be refused.

        let at = Vec2::new(0.1, 0.1);
        let rotation = 0.0;
        let size = [1.0, 1.0];

        let result = drop_object(&model, 0, size, at, rotation);

        assert!(matches!(result, Err(DropRefusal::InsideWall(_))));
    }

    #[test]
    fn drop_rejects_non_finite_input() {
        let model = ArchModel::default();
        let at = Vec2::new(f64::NAN, 0.0);
        let rotation = 0.0;
        let size = [1.0, 1.0];

        let result = drop_object(&model, 0, size, at, rotation);
        assert!(matches!(result, Err(DropRefusal::NotFinite)));
    }

    #[test]
    fn casework_drop_backs_back_edge_onto_wall_face() {
        let mut model = ArchModel::default();
        let wall_id = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let at = Vec2::new(5.0, 0.2);
        let size = [1.0, 0.6];

        let result = drop_casework_object(&model, 0, size, at, 0.0).unwrap();

        assert_eq!(result.against, Some(wall_id));
        assert!(result.rotation.abs() < 1e-6);
        assert!((result.at.y - 0.1).abs() < 1e-6);
        let corners = rect_corners_from_back(result.at, size, result.rotation);
        assert!(corners.iter().all(|p| p.y >= 0.1 - 1e-9));
    }

    #[test]
    fn casework_drop_from_below_faces_the_room() {
        let mut model = ArchModel::default();
        let wall_id = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let at = Vec2::new(5.0, -0.2);
        let size = [1.0, 0.6];

        let result = drop_casework_object(&model, 0, size, at, 0.0).unwrap();

        assert_eq!(result.against, Some(wall_id));
        assert!((result.rotation - 180.0).abs() < 1e-6);
        assert!((result.at.y + 0.1).abs() < 1e-6);
        let corners = rect_corners_from_back(result.at, size, result.rotation);
        assert!(corners.iter().all(|p| p.y <= -0.1 + 1e-9));
    }

    #[test]
    fn casework_drop_inside_a_wall_is_refused() {
        let mut model = ArchModel::default();
        let wall_id = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let at = Vec2::new(5.0, 0.0);
        let size = [1.0, 0.6];

        let result = drop_casework_object(&model, 0, size, at, 0.0);

        assert!(matches!(result, Err(DropRefusal::InsideWall(id)) if id == wall_id));
    }

    #[test]
    fn drop_object_with_frame_uses_the_casework_frame() {
        let mut model = ArchModel::default();
        let wall_id = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let at = Vec2::new(5.0, 0.2);
        let size = [1.0, 0.6];

        let result = drop_object_with_frame(&model, 0, size, at, 0.0, DropFrame::BackEdgeFrontPlusY).unwrap();

        assert_eq!(result.against, Some(wall_id));
        assert!((result.at.y - 0.1).abs() < 1e-6);
    }
}
