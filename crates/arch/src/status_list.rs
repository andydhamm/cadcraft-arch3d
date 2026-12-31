//! What reads as one remodel status, for a list of what is to be demolished (phase 39).
//!
//! [`by_status`] is pure: it reads the drawing as stored and counts every kind that carries a
//! status, by the status the object *reads* as, so an opening without a mark of its own counts
//! with its wall. The demolition list (`arch.demolition`) uses it for `demolish`; phase 37's
//! materials list can call it for `new` when it lands. Nothing here is stored: a wall's length
//! is the shorter of its two faces as [`crate::join::solve_joins`] solves them among their
//! neighbours in the house that stage keeps (the as-built house for existing and demolished
//! walls, the house as it will be for new ones), along the curve for a curved wall; its face
//! area is that length times its height, openings still in it, and `net_area` the same with
//! the openings that read as the status taken out.

use cadcraft_doc::arch::{ArchId, ArchModel, ObjectStatus, RoomType, Wall};

/// One wall that reads as a status, with its length and face areas in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusWall {
    pub id: ArchId,
    /// The shorter of the wall's two solved faces.
    pub length: f64,
    /// `length` times the wall's height, openings still in it.
    pub area: f64,
    /// `area` less the openings that read as the same status, each at its width times height.
    pub net_area: f64,
}

/// The walls of one status, and how many of each other kind reads as it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatusSummary {
    pub walls: Vec<StatusWall>,
    pub openings: usize,
    pub stairs: usize,
    pub cabinets: usize,
    pub fixtures: usize,
    pub roofs: usize,
    pub posts: usize,
    pub decks: usize,
}

/// Whether `id` of `kind` reads as `status` in `model`. An object with no mark in a marked
/// drawing reads as existing; a drawing with no marks reads as existing too.
fn reads_as(model: &ArchModel, kind: &str, id: ArchId, status: &ObjectStatus) -> bool {
    model.effective_status(kind, id).filter(|s| s.is_known()).unwrap_or(ObjectStatus::Existing) == *status
}

/// The model of the stage `status` is measured in: demolished and existing walls as they
/// stood in the as-built house, new walls in the house as it will be.
fn stage_model(model: &ArchModel, status: &ObjectStatus) -> ArchModel {
    match status {
        ObjectStatus::New => crate::stage::at_stage(model, crate::stage::Stage::After).unwrap_or_else(|| model.clone()),
        _ => crate::stage::as_built_model(model),
    }
}

/// The shorter of the two long faces of a solved wall ring, along the centre line for a
/// curved wall. The ring runs along one face and back along the other; the face a vertex
/// is on is the side of the centre line it projects to, so the split is where the side
/// changes. `None` when the ring does not have that shape.
fn shorter_face_length(shape: &crate::join::WallShape, wall: &Wall) -> Option<f64> {
    let Some(path) = wall.path() else { return None };
    if shape.polygon.len() < 4 {
        return None;
    }
    let sides: Vec<bool> = shape.polygon.iter().map(|p| path.project(*p).1 > 0.0).collect();
    let split = sides.iter().skip(1).position(|side| *side != sides[0]).map_or(usize::MAX, |i| i + 1);
    if split + 1 >= shape.polygon.len() {
        return None;
    }
    let chain = |from: usize, to: usize| -> f64 { (from..to).map(|i| shape.polygon[i].dist(shape.polygon[i + 1])).sum() };
    let (first, second) = (chain(0, split), chain(split, shape.polygon.len() - 1));
    if first.is_finite() && second.is_finite() && first > 0.0 && second > 0.0 { Some(first.min(second)) } else { None }
}

/// The walls with length and face area, and the counts of the other kinds, of every object
/// that reads as `status`, in id order.
pub fn by_status(model: &ArchModel, status: ObjectStatus) -> StatusSummary {
    let mut out = StatusSummary::default();
    let staged = stage_model(model, &status);
    let shapes = crate::join::solve_joins(&staged);
    for wall in &model.walls {
        if !reads_as(model, "wall", wall.id, &status) {
            continue;
        }
        if !wall.thickness.is_finite() || !wall.height.is_finite() || wall.thickness < 0.0 || wall.height < 0.0 {
            continue;
        }
        let length = shapes.iter().find(|s| s.id == wall.id).and_then(|shape| shorter_face_length(shape, wall)).unwrap_or_else(|| {
            let centre = wall.path().map(|p| p.length()).unwrap_or_else(|| wall.start.dist(wall.end));
            if centre.is_finite() { (centre - wall.thickness).max(0.0) } else { 0.0 }
        });
        if !length.is_finite() {
            continue;
        }
        let area = length * wall.height;
        let opened: f64 = model
            .openings
            .iter()
            .filter(|o| o.host == wall.id && reads_as(model, "opening", o.id, &status))
            .filter(|o| o.width.is_finite() && o.height.is_finite() && o.width > 0.0 && o.height > 0.0)
            .map(|o| o.width * o.height)
            .sum();
        out.walls.push(StatusWall { id: wall.id, length, area, net_area: (area - opened).max(0.0) });
    }
    out.openings = model.openings.iter().filter(|o| reads_as(model, "opening", o.id, &status)).count();
    out.stairs = model.stairs.iter().filter(|s| reads_as(model, "stair", s.id, &status)).count();
    out.cabinets = model.cabinets.iter().filter(|c| reads_as(model, "cabinet", c.id, &status)).count();
    out.fixtures = model.fixtures.iter().filter(|f| reads_as(model, "fixture", f.id, &status)).count();
    out.roofs = model.roofs.iter().chain(model.covered_roofs.iter()).filter(|r| reads_as(model, "roof", r.id, &status)).count();
    out.posts = model.posts.iter().filter(|p| reads_as(model, "post", p.id, &status)).count();
    out.decks = model.rooms.iter().filter(|r| r.room_type == RoomType::Deck && reads_as(model, "room", r.id, &status)).count();
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use cadcraft_doc::arch::{Cabinet, Fixture, Opening, Wall};
    use cadcraft_geom::Vec2;

    /// House H: a 10 x 8 rectangle of 0.2 walls and the inner wall from (6, 0) to (6, 8).
    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(6.0, 0.0), Vec2::new(6.0, 8.0), 0.2));
        m
    }

    /// The inner wall of `house`.
    const INNER: ArchId = ArchId(4);

    #[test]
    fn a_demolished_wall_counts_at_eight_less_its_thickness() {
        let mut m = house();
        m.set_status("wall", INNER, Some(ObjectStatus::Demolish));
        let got = by_status(&m, ObjectStatus::Demolish);
        assert_eq!(got.walls.len(), 1);
        assert!((got.walls[0].length - 7.8).abs() < 1e-9, "{}", got.walls[0].length);
        assert!((got.walls[0].area - 7.8 * m.walls[INNER.0 as usize].height).abs() < 1e-9);
        assert!((got.walls[0].net_area - got.walls[0].area).abs() < 1e-9, "no opening in it: net is gross");
        assert_eq!(got.openings, 0);
        let standing = by_status(&m, ObjectStatus::Existing);
        assert_eq!(standing.walls.len(), 4, "the outer walls stand");
        assert!(by_status(&m, ObjectStatus::New).walls.is_empty());
    }

    #[test]
    fn an_opening_without_a_mark_counts_with_its_wall() {
        let mut m = house();
        m.push_opening(Opening { host: INNER, ..Opening::default() });
        m.push_opening(Opening { host: ArchId(0), ..Opening::default() });
        m.set_status("wall", INNER, Some(ObjectStatus::Demolish));
        assert_eq!(by_status(&m, ObjectStatus::Demolish).openings, 1);
        assert_eq!(by_status(&m, ObjectStatus::Existing).openings, 1);
    }

    #[test]
    fn cabinets_and_fixtures_count_by_their_own_mark() {
        let mut m = house();
        m.push_cabinet(Cabinet::default());
        m.push_fixture(Fixture::default());
        m.set_status("cabinet", ArchId(0), Some(ObjectStatus::New));
        m.set_status("fixture", ArchId(0), Some(ObjectStatus::Demolish));
        let new = by_status(&m, ObjectStatus::New);
        assert_eq!((new.cabinets, new.fixtures), (1, 0));
        let demolished = by_status(&m, ObjectStatus::Demolish);
        assert_eq!((demolished.cabinets, demolished.fixtures), (0, 1));
    }

    #[test]
    fn a_thin_wall_between_thick_neighbours_is_as_short_as_the_inner_face() {
        // Centre lines 8 m apart; the 0.1 wall's inner face runs 7.6 m between the
        // 0.4 neighbours' inner faces, its outer face 8.4 m.
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 8.0), 0.4));
        m.push_wall(Wall::new(Vec2::new(8.0, 0.0), Vec2::new(8.0, 8.0), 0.4));
        let thin = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), 0.1));
        m.set_status("wall", thin, Some(ObjectStatus::Demolish));
        let got = by_status(&m, ObjectStatus::Demolish);
        assert_eq!(got.walls.len(), 1);
        assert!((got.walls[0].length - 7.6).abs() < 1e-9, "the shorter face, not 8.0 less 0.1: {}", got.walls[0].length);
    }

    #[test]
    fn a_wall_that_stands_free_keeps_its_centre_line_length() {
        let mut m = ArchModel::default();
        let free = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        m.set_status("wall", free, Some(ObjectStatus::Demolish));
        let got = by_status(&m, ObjectStatus::Demolish);
        assert_eq!(got.walls.len(), 1);
        assert!((got.walls[0].length - 5.0).abs() < 1e-9, "not 5.0 less its thickness: {}", got.walls[0].length);
    }

    #[test]
    fn the_area_is_gross_and_the_net_takes_the_openings_that_go_with_the_wall() {
        let mut m = house();
        m.push_opening(Opening { host: INNER, width: 1.0, height: 2.0, ..Opening::default() });
        m.set_status("wall", INNER, Some(ObjectStatus::Demolish));
        let got = by_status(&m, ObjectStatus::Demolish);
        assert_eq!(got.walls.len(), 1);
        assert!((got.walls[0].area - 7.8 * m.walls[INNER.0 as usize].height).abs() < 1e-9, "gross, the opening still in it");
        assert!((got.walls[0].net_area - (7.8 * m.walls[INNER.0 as usize].height - 2.0)).abs() < 1e-9, "net, the opening taken out");
    }

    #[test]
    fn a_curved_wall_is_measured_along_its_inner_face() {
        use cadcraft_doc::arch::curve::OvalArc;
        let mut m = ArchModel::default();
        let mut bow = Wall::new(Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0), 0.2);
        assert!(bow.set_arc(&OvalArc::through(Vec2::new(4.0, 3.0), Vec2::new(2.0, 5.0), Vec2::new(0.0, 3.0)).unwrap()));
        let id = m.push_wall(bow);
        m.set_status("wall", id, Some(ObjectStatus::Demolish));
        let got = by_status(&m, ObjectStatus::Demolish);
        assert_eq!(got.walls.len(), 1);
        // Inner face radius 1.9 along a half turn: pi * 1.9, not the centre line less 0.2.
        let want = std::f64::consts::PI * 1.9;
        assert!((got.walls[0].length - want).abs() < 0.02, "the inner face along the curve: {} vs {want}", got.walls[0].length);
    }

    #[test]
    fn an_unmarked_drawing_reads_as_all_existing() {
        let m = house();
        assert_eq!(by_status(&m, ObjectStatus::Existing).walls.len(), 5);
        assert!(by_status(&m, ObjectStatus::Demolish).walls.is_empty());
    }
}
