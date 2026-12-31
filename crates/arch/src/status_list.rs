//! What reads as one remodel status, for a list of what is to be demolished (phase 39).
//!
//! [`by_status`] is pure: it reads the drawing as stored and counts every kind that carries a
//! status, by the status the object *reads* as, so an opening without a mark of its own counts
//! with its wall. The demolition list (`arch.demolition`) uses it for `demolish`; phase 37's
//! materials list can call it for `new` when it lands. Nothing here is stored: a wall's length
//! is its centre-line length less the two half thicknesses, and its face area that length
//! times its height.

use cadcraft_doc::arch::{ArchId, ArchModel, ObjectStatus, RoomType};

/// One wall that reads as a status, with its length and face area in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusWall {
    pub id: ArchId,
    /// Centre-line length less the two half thicknesses.
    pub length: f64,
    /// `length` times the wall's height.
    pub area: f64,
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

/// The walls with length and face area, and the counts of the other kinds, of every object
/// that reads as `status`, in id order.
pub fn by_status(model: &ArchModel, status: ObjectStatus) -> StatusSummary {
    let mut out = StatusSummary::default();
    for wall in &model.walls {
        if !reads_as(model, "wall", wall.id, &status) {
            continue;
        }
        let centre = wall.path().map(|p| p.length()).unwrap_or_else(|| wall.start.dist(wall.end));
        if !centre.is_finite() || !wall.thickness.is_finite() || !wall.height.is_finite() || wall.thickness < 0.0 || wall.height < 0.0 {
            continue;
        }
        let length = (centre - wall.thickness).max(0.0);
        out.walls.push(StatusWall { id: wall.id, length, area: length * wall.height });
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

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(6.0, 0.0), Vec2::new(6.0, 8.0), 0.2));
        m
    }

    #[test]
    fn a_demolished_wall_counts_at_eight_less_its_thickness() {
        let mut m = house();
        m.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
        let got = by_status(&m, ObjectStatus::Demolish);
        assert_eq!(got.walls.len(), 1);
        assert!((got.walls[0].length - 7.8).abs() < 1e-9, "{}", got.walls[0].length);
        assert!((got.walls[0].area - 7.8 * m.walls[1].height).abs() < 1e-9);
        assert_eq!(got.openings, 0);
        let standing = by_status(&m, ObjectStatus::Existing);
        assert_eq!(standing.walls.len(), 1, "the other wall stands");
        assert!(by_status(&m, ObjectStatus::New).walls.is_empty());
    }

    #[test]
    fn an_opening_without_a_mark_counts_with_its_wall() {
        let mut m = house();
        m.push_opening(Opening { host: ArchId(1), ..Opening::default() });
        m.push_opening(Opening { host: ArchId(0), ..Opening::default() });
        m.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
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
    fn an_unmarked_drawing_reads_as_all_existing() {
        let m = house();
        assert_eq!(by_status(&m, ObjectStatus::Existing).walls.len(), 2);
        assert!(by_status(&m, ObjectStatus::Demolish).walls.is_empty());
    }
}
