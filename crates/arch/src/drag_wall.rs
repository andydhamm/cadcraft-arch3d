use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::{Vec2, line_line_infinite};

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
    (quant.round()) * STEP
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
    let u = (p - a) / d.len();
    let proj = (p - a).dot(d.normalized());
    proj >= -tol && proj <= d.len() + tol && (p - (a + d.normalized() * proj)).len() <= tol * 4.0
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

fn candidate_end_point(w: &Wall, end_is_start: bool) -> Vec2 {
    if end_is_start { w.start } else { w.end }
}

fn nice_move(w: &Wall, end_is_start: bool, to: Vec2) -> Option<WallEndMove> {
    let mut next = w.clone();
    if end_is_start {
        next.start = to;
    } else {
        next.end = to;
    }
    if !next.start.is_finite() || !next.end.is_finite() || (next.end - next.start).len() < MIN_LENGTH {
        return None;
    }
    Some(WallEndMove { wall: w.id, end_is_start, to })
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

    let mut neighbours = Vec::new();
    for other in &model.walls {
        if other.id == wall {
            continue;
        }
        let mut updates = Vec::new();

        let start_on_end = other.start.near(base.start, ENDPOINT_TOL) || other.start.near(base.end, ENDPOINT_TOL);
        let end_on_end = other.end.near(base.start, ENDPOINT_TOL) || other.end.near(base.end, ENDPOINT_TOL);
        if start_on_end {
            let hit = if is_parallel(base, other) {
                other.start + delta
            } else {
                line_intersection(other.start, other.end, new_start, new_end).unwrap_or(other.start + delta)
            };
            updates.push((true, hit));
        }
        if end_on_end {
            let hit = if is_parallel(base, other) {
                other.end + delta
            } else {
                line_intersection(other.start, other.end, new_start, new_end).unwrap_or(other.end + delta)
            };
            updates.push((false, hit));
        }

        let start_on_body = point_to_line_distance(other.start, base.start, base.end) <= ENDPOINT_TOL;
        let end_on_body = point_to_line_distance(other.end, base.start, base.end) <= ENDPOINT_TOL;
        if start_on_body && !start_on_end {
            let proj = new_start + dir * (other.start - new_start).dot(dir);
            updates.push((true, proj));
        }
        if end_on_body && !end_on_end {
            let proj = new_start + dir * (other.end - new_start).dot(dir);
            updates.push((false, proj));
        }

        for (end_is_start, to) in updates {
            let mut next = other.clone();
            if end_is_start {
                next.start = to;
            } else {
                next.end = to;
            }
            if !next.start.is_finite() || !next.end.is_finite() || (next.end - next.start).len() < MIN_LENGTH {
                return Err(WallMoveRefusal::Collapses);
            }
            if (next.end - next.start).normalized().dot((other.end - other.start).normalized()) < -1e-9 {
                return Err(WallMoveRefusal::Collapses);
            }
            neighbours.push(WallEndMove { wall: other.id, end_is_start, to });
        }
    }

    if neighbours.len() > model.walls.len() {
        neighbours.truncate(model.walls.len());
    }

    Ok(WallMove { distance, start: new_start, end: new_end, neighbours })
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
}
