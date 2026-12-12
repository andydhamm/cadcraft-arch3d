use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::{Vec2, line_line_infinite};

use crate::graph::WallGraph;

/// Travel in metres is quantised to 5 cm steps when moving a wall parallel to itself.
pub const STEP: f64 = 0.05;
const ENDPOINT_TOL: f64 = 1e-6;
const MIN_LENGTH: f64 = 0.05;

/// A wall end that was moved as a result of the drag.
#[derive(Clone, Debug, PartialEq)]
pub struct WallEndMove {
    pub wall: ArchId,
    pub end_is_start: bool,
    pub to: Vec2,
}

/// The result of moving a wall parallel to itself.
#[derive(Clone, Debug, PartialEq)]
pub struct WallMove {
    pub distance: f64,
    pub start: Vec2,
    pub end: Vec2,
    pub neighbours: Vec<WallEndMove>,
}

/// Reasons a wall-parallel move may be refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallMoveRefusal {
    NoSuchWall,
    Collapses,
    NotStraight,
}

fn wall_dir(w: &Wall) -> Option<Vec2> {
    let delta = w.end - w.start;
    if !delta.is_finite() || delta.len() <= 1e-12 {
        return None;
    }
    Some(delta.normalized())
}

fn round_step(across: f64) -> f64 {
    let quant = across / STEP;
    quant.round() * STEP
}

fn point_to_line_distance(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let d = b - a;
    if d.len() <= 1e-12 {
        return (p - a).len();
    }
    let normal = d.perp().normalized();
    (p - a).dot(normal).abs()
}

fn point_on_segment(p: Vec2, a: Vec2, b: Vec2, tol: f64) -> bool {
    let d = b - a;
    if d.len() <= 1e-12 {
        return (p - a).len() <= tol;
    }
    let dir = d.normalized();
    let proj = (p - a).dot(dir);
    proj >= -tol && proj <= d.len() + tol && (p - (a + dir * proj)).len() <= tol * 4.0
}

fn line_intersection(a1: Vec2, a2: Vec2, b1: Vec2, b2: Vec2) -> Option<Vec2> {
    let d1 = a2 - a1;
    let d2 = b2 - b1;
    let det = d1.cross(d2);
    if det.abs() <= 1e-12 {
        return None;
    }
    let t = (b1 - a1).cross(d2) / det;
    Some(a1 + d1 * t)
}

fn is_parallel(a: &Wall, b: &Wall) -> bool {
    let Some(ad) = wall_dir(a) else { return false };
    let Some(bd) = wall_dir(b) else { return false };
    let cross = ad.cross(bd);
    cross.abs() <= 1e-9 || (ad - bd).len() <= 1e-9 || (ad + bd).len() <= 1e-9
}

fn validate_length(a: &Wall, b: &Wall) -> Result<(), WallMoveRefusal> {
    if !a.start.is_finite() || !a.end.is_finite() || !b.start.is_finite() || !b.end.is_finite() {
        return Err(WallMoveRefusal::Collapses);
    }
    let length = (b.end - b.start).len();
    if length < MIN_LENGTH {
        return Err(WallMoveRefusal::Collapses);
    }
    let before = (a.end - a.start).normalized();
    let after = (b.end - b.start).normalized();
    if before.is_finite() && after.is_finite() && before.dot(after) < -1e-9 {
        return Err(WallMoveRefusal::Collapses);
    }
    Ok(())
}

/// Move a wall parallel to itself by the requested travel across the left normal.
pub fn move_wall_parallel(model: &ArchModel, wall: ArchId, across: f64) -> Result<WallMove, WallMoveRefusal> {
    let Some(base) = model.wall(wall) else {
        return Err(WallMoveRefusal::NoSuchWall);
    };
    if !base.start.is_finite() || !base.end.is_finite() || !across.is_finite() {
        return Err(WallMoveRefusal::Collapses);
    }
    let Some(dir) = wall_dir(base) else {
        return Err(WallMoveRefusal::NotStraight);
    };

    let distance = round_step(across);
    let delta = dir.perp() * distance;
    let new_start = base.start + delta;
    let new_end = base.end + delta;
    if !new_start.is_finite() || !new_end.is_finite() {
        return Err(WallMoveRefusal::Collapses);
    }

    // A zero-distance move is a no-op: no neighbours are affected.
    if distance == 0.0 {
        return Ok(WallMove { distance: 0.0, start: new_start, end: new_end, neighbours: Vec::new() });
    }

    let mut neighbours = Vec::new();
    let graph = WallGraph::build(model);
    let start_cluster = graph.ends_at(base.start);
    let end_cluster = graph.ends_at(base.end);

    for other in &model.walls {
        if other.id == wall || other.base_level != base.base_level {
            continue;
        }

        let mut updates: Vec<(bool, Vec2, bool)> = Vec::new();

        // Determine which endpoints of `other` touch which endpoints of `base`.
        let other_start_at_base_start = start_cluster.iter().any(|(id, _)| *id == other.id) || other.start.near(base.start, ENDPOINT_TOL);
        let other_start_at_base_end = end_cluster.iter().any(|(id, _)| *id == other.id) || other.start.near(base.end, ENDPOINT_TOL);
        let other_end_at_base_start = start_cluster.iter().any(|(id, _)| *id == other.id) || other.end.near(base.start, ENDPOINT_TOL);
        let other_end_at_base_end = end_cluster.iter().any(|(id, _)| *id == other.id) || other.end.near(base.end, ENDPOINT_TOL);

        if other_start_at_base_start {
            let hit = if is_parallel(base, other) {
                other.start + delta
            } else {
                let Some(hit) = line_intersection(other.start, other.end, new_start, new_end) else {
                    return Err(WallMoveRefusal::Collapses);
                };
                if !point_on_segment(hit, other.start, other.end, ENDPOINT_TOL) {
                    return Err(WallMoveRefusal::Collapses);
                }
                hit
            };
            updates.push((true, hit, false));
        }
        if other_start_at_base_end {
            let hit = if is_parallel(base, other) {
                other.start + delta
            } else {
                let Some(hit) = line_intersection(other.start, other.end, new_start, new_end) else {
                    return Err(WallMoveRefusal::Collapses);
                };
                if !point_on_segment(hit, other.start, other.end, ENDPOINT_TOL) {
                    return Err(WallMoveRefusal::Collapses);
                }
                hit
            };
            updates.push((true, hit, false));
        }
        if other_end_at_base_start {
            let hit = if is_parallel(base, other) {
                other.end + delta
            } else {
                let Some(hit) = line_intersection(other.start, other.end, new_start, new_end) else {
                    return Err(WallMoveRefusal::Collapses);
                };
                if !point_on_segment(hit, other.start, other.end, ENDPOINT_TOL) {
                    return Err(WallMoveRefusal::Collapses);
                }
                hit
            };
            updates.push((false, hit, false));
        }
        if other_end_at_base_end {
            let hit = if is_parallel(base, other) {
                other.end + delta
            } else {
                let Some(hit) = line_intersection(other.start, other.end, new_start, new_end) else {
                    return Err(WallMoveRefusal::Collapses);
                };
                if !point_on_segment(hit, other.start, other.end, ENDPOINT_TOL) {
                    return Err(WallMoveRefusal::Collapses);
                }
                hit
            };
            updates.push((false, hit, false));
        }

        // T-junctions: the other wall's endpoint rests on the moved wall's body.
        if !other_start_at_base_start && !other_start_at_base_end && !other_end_at_base_start && !other_end_at_base_end {
            let start_on_body = point_on_segment(other.start, base.start, base.end, ENDPOINT_TOL)
                || point_to_line_distance(other.start, base.start, base.end) <= ENDPOINT_TOL;
            let end_on_body = point_on_segment(other.end, base.start, base.end, ENDPOINT_TOL)
                || point_to_line_distance(other.end, base.start, base.end) <= ENDPOINT_TOL;
            if start_on_body {
                let t = (other.start - base.start).dot(dir);
                let proj = new_start + dir * t.clamp(0.0, (new_end - new_start).len());
                updates.push((true, proj, true));
            }
            if end_on_body {
                let t = (other.end - base.start).dot(dir);
                let proj = new_start + dir * t.clamp(0.0, (new_end - new_start).len());
                updates.push((false, proj, true));
            }
        }

        for (end_is_start, to, is_t) in updates {
            let mut next = other.clone();
            if end_is_start {
                next.start = to;
            } else {
                next.end = to;
            }
            if !next.start.is_finite() || !next.end.is_finite() || (next.end - next.start).len() < MIN_LENGTH {
                return Err(WallMoveRefusal::Collapses);
            }
            if !is_t {
                let before = (other.end - other.start).normalized();
                let after = (next.end - next.start).normalized();
                if before.is_finite() && after.is_finite() && before.dot(after) < -1e-9 {
                    return Err(WallMoveRefusal::Collapses);
                }
            }
            neighbours.push(WallEndMove { wall: other.id, end_is_start, to });
        }
    }

    let mut unique = Vec::new();
    for m in neighbours {
        if !unique.iter().any(|n: &WallEndMove| n.wall == m.wall && n.end_is_start == m.end_is_start) {
            unique.push(m);
        }
    }
    if unique.len() > model.walls.len() {
        unique.truncate(model.walls.len());
    }

    Ok(WallMove { distance, start: new_start, end: new_end, neighbours: unique })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::{ArchModel, Wall};
    use cadcraft_geom::Vec2;

    fn house() -> ArchModel {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0), 0.1));
        model.push_wall(Wall::new(Vec2::new(6.0, 3.0), Vec2::new(6.0, 8.0), 0.1));
        model
    }

    fn wall_id(model: &ArchModel, start: Vec2, end: Vec2) -> ArchId {
        model
            .walls
            .iter()
            .find(|w| (w.start.near(start, 1e-9) && w.end.near(end, 1e-9)) || (w.start.near(end, 1e-9) && w.end.near(start, 1e-9)))
            .unwrap()
            .id
    }

    #[test]
    fn parallel_move_keeps_direction_and_length_of_a_partition() {
        let model = house();
        let id = wall_id(&model, Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0));
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        assert!((r.start - Vec2::new(0.0, 4.0)).len() < 1e-9);
        assert!((r.end - Vec2::new(10.0, 4.0)).len() < 1e-9);
        assert!((r.end - r.start).len() - 10.0 < 1e-9);
    }

    #[test]
    fn parallel_move_of_an_exterior_wall_stretches_both_neighbours() {
        let model = house();
        let id = wall_id(&model, Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        assert!((r.start - Vec2::new(0.0, 1.0)).len() < 1e-9);
        assert!((r.end - Vec2::new(10.0, 1.0)).len() < 1e-9);
        assert!(r.neighbours.iter().any(|m| m.wall == wall_id(&model, Vec2::new(0.0, 0.0), Vec2::new(0.0, 8.0))));
        assert!(r.neighbours.iter().any(|m| m.wall == wall_id(&model, Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0))));
    }

    #[test]
    fn a_wall_teeing_into_the_moved_wall_follows_it() {
        let model = house();
        let id = wall_id(&model, Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0));
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        let tee = wall_id(&model, Vec2::new(6.0, 3.0), Vec2::new(6.0, 8.0));
        let tee_move = r.neighbours.iter().find(|m| m.wall == tee).unwrap();
        assert!((tee_move.to - Vec2::new(6.0, 4.0)).len() < 1e-6);
    }

    #[test]
    fn parallel_move_rounds_to_five_centimetres() {
        let model = house();
        let id = wall_id(&model, Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0));
        let r = move_wall_parallel(&model, id, 0.026).unwrap();
        assert!((r.distance - 0.05).abs() < 1e-9);
        assert!((r.start - Vec2::new(0.0, 3.05)).len() < 1e-9);
    }

    #[test]
    fn a_move_that_collapses_a_neighbour_is_refused() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(2.0, 0.0), Vec2::new(2.0, 0.02), 0.2));
        let id = model.walls[0].id;
        assert_eq!(move_wall_parallel(&model, id, 1.0), Err(WallMoveRefusal::Collapses));
    }

    #[test]
    fn parallel_move_rejects_non_finite_travel() {
        let model = house();
        let id = wall_id(&model, Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0));
        assert_eq!(move_wall_parallel(&model, id, f64::NAN), Err(WallMoveRefusal::Collapses));
        assert_eq!(move_wall_parallel(&model, id, f64::INFINITY), Err(WallMoveRefusal::Collapses));
    }

    #[test]
    fn move_wall_parallel_refuses_nonexistent_wall() {
        let model = house();
        assert_eq!(move_wall_parallel(&model, ArchId(999), 1.0), Err(WallMoveRefusal::NoSuchWall));
    }

    #[test]
    fn move_wall_parallel_refuses_zero_length_wall() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2));
        let id = model.walls[0].id;
        assert_eq!(move_wall_parallel(&model, id, 1.0), Err(WallMoveRefusal::NotStraight));
    }

    #[test]
    fn move_wall_parallel_with_negative_travel() {
        let model = house();
        let id = wall_id(&model, Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0));
        let r = move_wall_parallel(&model, id, -1.0).unwrap();
        assert!((r.start - Vec2::new(0.0, 2.0)).len() < 1e-9);
        assert!((r.end - Vec2::new(10.0, 2.0)).len() < 1e-9);
        // The T-junction wall should follow down as well.
        let tee = wall_id(&model, Vec2::new(6.0, 3.0), Vec2::new(6.0, 8.0));
        let tee_move = r.neighbours.iter().find(|m| m.wall == tee).unwrap();
        assert!((tee_move.to - Vec2::new(6.0, 2.0)).len() < 1e-6);
    }

    #[test]
    fn move_wall_parallel_on_empty_model() {
        let model = ArchModel::default();
        assert_eq!(move_wall_parallel(&model, ArchId(0), 1.0), Err(WallMoveRefusal::NoSuchWall));
    }

    #[test]
    fn move_wall_parallel_with_nan_wall_coordinates() {
        let mut model = ArchModel::default();
        let w = Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(1.0, 0.0), thickness: 0.2, ..Wall::default() };
        model.push_wall(w);
        let id = model.walls[0].id;
        assert_eq!(move_wall_parallel(&model, id, 1.0), Err(WallMoveRefusal::Collapses));
    }

    #[test]
    fn move_wall_parallel_by_zero_is_a_noop() {
        let model = house();
        let id = wall_id(&model, Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0));
        let r = move_wall_parallel(&model, id, 0.0).unwrap();
        assert!((r.distance).abs() < 1e-9);
        assert!((r.start - Vec2::new(0.0, 3.0)).len() < 1e-9);
        assert!((r.end - Vec2::new(10.0, 3.0)).len() < 1e-9);
        assert!(r.neighbours.is_empty());
    }

    #[test]
    fn move_wall_parallel_with_huge_coordinates() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(-1e12, 0.0), Vec2::new(1e12, 0.0), 0.2));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        assert!(r.start.is_finite());
        assert!(r.end.is_finite());
        assert!((r.start - Vec2::new(-1e12, 1.0)).len() < 1e-3);
        assert!((r.end - Vec2::new(1e12, 1.0)).len() < 1e-3);
    }

    #[test]
    fn move_wall_parallel_single_wall_no_neighbours() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 2.0).unwrap();
        assert!((r.start - Vec2::new(0.0, 2.0)).len() < 1e-9);
        assert!((r.end - Vec2::new(5.0, 2.0)).len() < 1e-9);
        assert!(r.neighbours.is_empty());
    }

    #[test]
    fn move_wall_parallel_collinear_continuation_moves_by_same_vector() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        assert!((r.start - Vec2::new(0.0, 1.0)).len() < 1e-9);
        assert!((r.end - Vec2::new(5.0, 1.0)).len() < 1e-9);
        let other = wall_id(&model, Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0));
        let other_move = r.neighbours.iter().find(|m| m.wall == other).unwrap();
        assert!((other_move.to - Vec2::new(5.0, 1.0)).len() < 1e-6);
    }

    #[test]
    fn move_wall_parallel_multiple_t_junctions_follow() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(2.0, 0.0), Vec2::new(2.0, 3.0), 0.1));
        model.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 3.0), 0.1));
        model.push_wall(Wall::new(Vec2::new(8.0, 0.0), Vec2::new(8.0, 3.0), 0.1));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        // All three T-junction walls should follow up by 1.
        for i in 1..4 {
            let move_ = r.neighbours.iter().find(|m| m.wall == model.walls[i].id).unwrap();
            assert!((move_.to.y - 1.0).abs() < 1e-6, "wall {} y: {}", i, move_.to.y);
        }
    }

    #[test]
    fn move_wall_parallel_t_junction_clamps_to_end() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        // T-junction just past the wall's end (within line distance tolerance).
        model.push_wall(Wall::new(Vec2::new(10.0001, 0.0), Vec2::new(10.0001, 3.0), 0.1));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        // The T-junction should clamp to the end of the new wall.
        let move_ = r.neighbours.iter().find(|m| m.wall == model.walls[1].id).unwrap();
        assert!((move_.to - Vec2::new(10.0, 1.0)).len() < 1e-3, "to: {:?}", move_.to);
    }

    #[test]
    fn move_wall_parallel_large_distance() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 3.0), 0.1));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 100.0).unwrap();
        assert!((r.start - Vec2::new(0.0, 100.0)).len() < 1e-9);
        assert!((r.end - Vec2::new(10.0, 100.0)).len() < 1e-9);
        let move_ = r.neighbours.iter().find(|m| m.wall == model.walls[1].id).unwrap();
        assert!((move_.to - Vec2::new(5.0, 100.0)).len() < 1e-6);
    }

    #[test]
    fn move_wall_parallel_diagonal_wall() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 3.0), 0.2));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        // Wall direction (0.8, 0.6), left normal (-0.6, 0.8).
        assert!((r.start - Vec2::new(-0.6, 0.8)).len() < 1e-9);
        assert!((r.end - Vec2::new(3.4, 3.8)).len() < 1e-9);
    }

    #[test]
    fn move_wall_parallel_coincident_walls() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.1));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        // The coincident wall should have both endpoints moved.
        let start_move = r.neighbours.iter().find(|m| m.wall == model.walls[1].id && m.end_is_start).unwrap();
        let end_move = r.neighbours.iter().find(|m| m.wall == model.walls[1].id && !m.end_is_start).unwrap();
        assert!((start_move.to - Vec2::new(0.0, 1.0)).len() < 1e-6);
        assert!((end_move.to - Vec2::new(10.0, 1.0)).len() < 1e-6);
    }

    #[test]
    fn move_wall_parallel_t_junction_on_other_side() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        // T-junction on the other side of the moved wall (below it).
        model.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, -3.0), 0.1));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 1.0).unwrap();
        // The T-junction wall's start should move to (5, 1).
        let move_ = r.neighbours.iter().find(|m| m.wall == model.walls[1].id).unwrap();
        assert!((move_.to - Vec2::new(5.0, 1.0)).len() < 1e-6);
    }

    #[test]
    fn move_wall_parallel_t_junction_at_midpoint() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 3.0), 0.1));
        let id = model.walls[0].id;
        let r = move_wall_parallel(&model, id, 2.0).unwrap();
        let move_ = r.neighbours.iter().find(|m| m.wall == model.walls[1].id).unwrap();
        assert!((move_.to - Vec2::new(5.0, 2.0)).len() < 1e-6);
    }
}
